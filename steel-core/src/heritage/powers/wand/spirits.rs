//! Temporary allies use normal tracked entities, never persistent ownership.
//! Possession redirects a live mob's target without changing its save data.
use super::super::{LivingEntity, hit};
use super::{
    Arc, DVec3, Element, Entity, Player, Rune, SECOND, Spell, Weak, World, barrage, nearby, visible,
};
use super::{Wands, escort};
use crate::entity::{
    RemovalReason,
    attribute::{AttributeModifier, AttributeModifierOperation},
    create_entity_instance,
};
use crate::physics::MoverType;
use Rune::*;
use std::sync::atomic::Ordering;
use steel_registry::vanilla_attributes;
use steel_registry::{entity_type::EntityTypeRef, vanilla_entities as mobs};
use steel_utils::BlockPos;
use steel_utils::Identifier;

const RANGE: f64 = 10.;
const SEARCH: f64 = 18.;
const LEASH: f64 = 14.;
const RECALL: f64 = 22.;
const FLY_SPEED: f64 = 0.30;
const WALK_SPEED: f64 = 0.21;
const WALK_STEP_HEIGHT: f64 = 1.;
const FALL_ACCELERATION: f64 = 0.08;
const MAX_FALL_SPEED: f64 = 0.8;
const LINGER: u64 = 2 * SECOND;
const TURN_DEGREES: f32 = 9.;
const RETURN_TURN_DEGREES: f32 = 6.;
const UNIQUE_SCALE: f64 = 5.;
const ATTACK_DISTANCE: f64 = 5.5;
const GUARD_DISTANCE: f64 = 3.;
const SCAN_INTERVAL: u64 = 6;

#[derive(Default)]
struct Motion {
    grounded: bool,
    hold_until: u64,
    speed: f64,
    fall_speed: f64,
}

fn face(e: &dyn Entity, yaw: f32) {
    e.set_rotation((yaw, 0.));
    if let Some(living) = e.as_living_entity() {
        living.set_y_head_rot(yaw);
        living.set_y_body_rot(yaw);
    }
}

fn turn(e: &dyn Entity, yaw: f32, limit: f32) -> f64 {
    let current = e.rotation().0;
    let gap = (yaw - current + 180.).rem_euclid(360.) - 180.;
    let step = (gap * 0.22).clamp(-limit, limit);
    face(e, if gap.abs() < 0.5 { yaw } else { current + step });
    f64::from(gap.abs())
}

fn heading(delta: DVec3) -> f32 {
    (-delta.x).atan2(delta.z).to_degrees() as f32
}

pub(super) struct Spirit {
    body: Weak<dyn Entity>,
    kind: Rune,
    phase: f64,
    paired: bool,
    focus: Option<Weak<dyn Entity>>,
    motion: Motion,
    post: Option<Arc<escort::Post>>,
    threat: Option<DVec3>,
    deployed: bool,
}
impl Drop for Spirit {
    fn drop(&mut self) {
        if let Some(e) = self.body.upgrade()
            && !e.is_removed()
        {
            if self.kind == Possession {
                if let Some(m) = e.as_mob() {
                    m.set_target(None);
                }
            } else {
                e.set_removed(RemovalReason::Discarded);
            }
        }
    }
}
fn form(s: &Spell) -> EntityTypeRef {
    match s.elements[s.left_target()] {
        Element::Fire => &mobs::PARROT,
        Element::Ice => &mobs::SNOW_GOLEM,
        Element::Earth => &mobs::IRON_GOLEM,
        Element::Lightning => &mobs::BEE,
        Element::Cosmic => &mobs::ALLAY,
        Element::Light | Element::Divine => &mobs::ALLAY,
        Element::Venom => &mobs::FROG,
        Element::Nature => &mobs::FOX,
        Element::Water => &mobs::AXOLOTL,
        Element::Dark | Element::Void => &mobs::BAT,
        Element::Air => &mobs::PARROT,
    }
}
impl Spirit {
    pub(super) fn new(
        p: &Arc<Player>,
        w: &Arc<World>,
        s: &Spell,
        r: Rune,
        at: DVec3,
        phase: f64,
        fallen: Option<EntityTypeRef>,
    ) -> Option<Self> {
        let model = if r == Familiar {
            s.familiar_model()
        } else {
            None
        };
        let body = if r == Possession {
            if s.has(Mercy) {
                return None;
            }
            nearby(w, at, s.base_radius()).into_iter().find(|e| {
                barrage::hostile(e.as_ref())
                    && e.as_mob().is_some()
                    && visible(w, at, e.bounding_box().center())
            })?
        } else {
            let kind = match r {
                Resurrection => fallen?,
                Sentinel => &mobs::IRON_GOLEM,
                Decoy => &mobs::VILLAGER,
                Swarm => &mobs::BEE,
                Familiar if model.is_some() => &mobs::BEE,
                _ => form(s),
            };
            let grounded = r == Familiar
                && (model == Some("Earth")
                    || (model.is_none()
                        && [&mobs::IRON_GOLEM, &mobs::SNOW_GOLEM, &mobs::FOX].contains(&kind)));
            let offset = DVec3::new(phase.cos(), 0., phase.sin());
            let center = match r {
                Familiar if grounded => p.position() + offset * GUARD_DISTANCE,
                Familiar => p.position() + DVec3::Y + offset * GUARD_DISTANCE,
                Swarm => at + offset * 1.6 + DVec3::Y * 0.6,
                _ => at,
            };
            let mut spawn = None;
            for pos in [
                center,
                center + DVec3::Y,
                center + offset * 2. + DVec3::Y,
                center + DVec3::Y * 2.,
            ] {
                if !w.is_loaded(BlockPos::from(pos)) {
                    continue;
                }
                let Ok(e) = create_entity_instance(w, kind, pos) else {
                    continue;
                };
                if let Some(name) = model {
                    // A synced scale modifier identifies the rig to tracking clients
                    // and sizes the actual collision box before placement checks.
                    let living = e.as_living_entity()?;
                    living.attributes().lock().set_modifier(
                        vanilla_attributes::SCALE,
                        AttributeModifier {
                            id: Identifier::new(
                                "steel",
                                format!("ancestry_familiar/{}", name.to_ascii_lowercase()),
                            ),
                            amount: UNIQUE_SCALE - 1.,
                            operation: AttributeModifierOperation::AddValue,
                        },
                        false,
                    );
                    living.refresh_dirty_attributes();
                    e.set_silent(true);
                }
                if !e.is_free(DVec3::ZERO)
                    || !w.world_border_snapshot().is_within_bounds(e.bounding_box())
                {
                    continue;
                }
                if r == Familiar {
                    let living = e.as_living_entity()?;
                    let delta = s.familiar_health() - f64::from(living.get_max_health());
                    // This synced modifier also identifies normal-size companions to the HUD.
                    living.attributes().lock().set_modifier(
                        vanilla_attributes::MAX_HEALTH,
                        AttributeModifier {
                            id: Identifier::new_static("steel", "ancestry_familiar_health"),
                            amount: delta,
                            operation: AttributeModifierOperation::AddValue,
                        },
                        false,
                    );
                    living.refresh_dirty_attributes();
                    living.set_health(living.get_max_health());
                    e.base().familiar_owner.set(Arc::downgrade(p)).ok()?;
                }
                if grounded {
                    let living = e.as_living_entity()?;
                    living
                        .attributes()
                        .lock()
                        .set_base_value(vanilla_attributes::STEP_HEIGHT, WALK_STEP_HEIGHT);
                    living.refresh_dirty_attributes();
                }
                if matches!(r, Familiar | Swarm | Resurrection) {
                    face(e.as_ref(), p.rotation().0);
                }
                e.as_mob()?.set_no_ai(true);
                e.set_no_gravity(true);
                e.base().temporary_summon.store(true, Ordering::Relaxed);
                e.base().set_invulnerable(!matches!(r, Decoy | Familiar));
                e.set_glowing_tag(model.is_none());
                let weak = Arc::downgrade(&e);
                if let Err(err) = w.try_add_entity(e) {
                    log::debug!("Spirit spawn rejected: {err}");
                    return None;
                }
                spawn = Some(weak);
                break;
            }
            return Some(Self {
                body: spawn?,
                kind: r,
                phase,
                paired: r == Familiar && s.familiar_count() == 2,
                focus: None,
                post: None,
                threat: None,
                deployed: false,
                motion: Motion {
                    grounded,
                    ..Motion::default()
                },
            });
        };
        Some(Self {
            body: Arc::downgrade(&body),
            kind: r,
            phase,
            paired: false,
            focus: None,
            motion: Motion::default(),
            post: None,
            threat: None,
            deployed: false,
        })
    }
    pub(super) fn attach(&mut self, escorts: &escort::Escorts, p: &Player, s: &Arc<Spell>) {
        self.post = Some(escorts.register(p, Weak::clone(&self.body), s));
    }

    fn focus_target(&mut self, p: &Player, w: &World, e: &dyn Entity) -> Option<Arc<dyn Entity>> {
        let start = e.bounding_box().center();
        let eligible = |t: &dyn Entity| {
            barrage::hostile(t)
                && !t.is_removed()
                && t.position().distance(p.position()) <= SEARCH
                && t.level()
                    .is_some_and(|level| std::ptr::eq(level.as_ref(), w))
                && visible(w, start, t.bounding_box().center())
        };
        if let Some(target) = self.focus.as_ref().and_then(Weak::upgrade)
            && eligible(target.as_ref())
        {
            return Some(target);
        }
        let next = nearby(w, p.position(), SEARCH)
            .into_iter()
            .find(|t| eligible(t.as_ref()));
        self.focus = next.as_ref().map(Arc::downgrade);
        next
    }

    fn steer(
        &mut self,
        e: &Arc<dyn Entity>,
        p: &Player,
        w: &World,
        target: Option<&dyn Entity>,
        support: bool,
        now: u64,
    ) -> bool {
        let owner = p.position();
        let side = DVec3::new(self.phase.cos(), 0., self.phase.sin());
        let flank = if self.paired { self.phase.cos() } else { 1. };
        let motion = &mut self.motion;
        let lift = if motion.grounded {
            DVec3::ZERO
        } else {
            DVec3::Y
        };
        let home = owner + side * GUARD_DISTANCE + lift;
        let here = e.position();
        let open = |pos: DVec3| {
            w.is_loaded(BlockPos::from(pos))
                && w.world_border_snapshot()
                    .is_within_bounds(e.bounding_box().translate(pos - here))
                && e.is_free(pos - here)
        };
        if here.distance(owner) > RECALL {
            motion.hold_until = 0;
            motion.speed = 0.;
            motion.fall_speed = 0.;
            return [home, home + DVec3::Y, owner - side * GUARD_DISTANCE + lift]
                .into_iter()
                .find(|&pos| {
                    open(pos)
                        && (!motion.grounded
                            || !e.is_free(pos - here - DVec3::Y * WALK_STEP_HEIGHT))
                })
                .is_some_and(|pos| e.try_set_position(pos).is_ok());
        }
        let mut turn_gap = 0.;
        let goal = if let Some(post) = &self.post {
            let direction = self.threat.unwrap_or_else(|| escort::forward(p));
            let mut station = post.station(p, e.as_ref(), direction, motion.grounded);
            if self.paired {
                const PAIR_OFFSET: f64 = 1.38;
                station += direction.cross(DVec3::Y).normalize_or_zero() * flank * PAIR_OFFSET;
            }
            let travel = station - here;
            // Do not run straight through the caster when a threat changes sides.
            let flat = |v: DVec3| DVec3::new(v.x, 0., v.z);
            let radial = flat(here - owner);
            let path = flat(travel);
            let clearance = e.bounding_box().width() * 0.5 + 0.5;
            let progress = (-radial.dot(path) / path.length_squared().max(0.001)).clamp(0., 1.);
            let destination = if progress > 0. && (radial + path * progress).length() < clearance {
                let tangent = radial.cross(DVec3::Y).try_normalize().unwrap_or(DVec3::X);
                let sign = if path.dot(tangent) < 0. { -1. } else { 1. };
                here + tangent * sign + radial.normalize_or_zero() * 0.25
            } else {
                station
            };
            let look = if flat(destination - here).length() > 0.85 {
                destination - here
            } else {
                direction
            };
            turn_gap = turn(e.as_ref(), heading(look), TURN_DEGREES);
            destination
        } else if support {
            let facing = escort::forward(p);
            let rear = owner - facing * 2.4 + facing.cross(DVec3::Y) * (1.5 * flank) + lift;
            let toward = if (rear - here).length() > 0.8 {
                rear - here
            } else {
                facing
            };
            turn_gap = turn(e.as_ref(), heading(toward), TURN_DEGREES);
            rear
        } else if let Some(t) = target {
            let center = t.bounding_box().center();
            let mut axis = here - t.position();
            axis.y = 0.;
            if axis.length_squared() > 0.001 {
                turn_gap = turn(e.as_ref(), heading(-axis), TURN_DEGREES);
            }
            if (ATTACK_DISTANCE - 1. ..=ATTACK_DISTANCE + 1.).contains(&axis.length())
                && e.bounding_box().center().distance(center) <= RANGE
                && here.distance(owner) <= LEASH
            {
                here
            } else {
                let direction = axis.try_normalize().unwrap_or(side);
                let spread = if self.kind == Swarm || self.paired {
                    side
                } else {
                    DVec3::ZERO
                };
                let stand = t.position() + direction * ATTACK_DISTANCE + spread + lift;
                owner + (stand - owner).clamp_length_max(LEASH)
            }
        } else if now < motion.hold_until && here.distance(owner) <= LEASH {
            here
        } else {
            let travel = home - here;
            if travel.x.hypot(travel.z) > 0.6 {
                turn_gap = turn(e.as_ref(), heading(travel), RETURN_TURN_DEGREES);
            } else {
                turn(e.as_ref(), p.rotation().0, RETURN_TURN_DEGREES);
            }
            home
        };
        let mut delta = goal - here;
        if motion.grounded {
            delta.y = 0.;
        }
        let limit = if motion.grounded {
            WALK_SPEED
        } else {
            FLY_SPEED
        };
        // Ease off as we approach the destination, and finish turning before setting off.
        let speed = if delta.length() < 0.12 {
            0.
        } else {
            limit.min(delta.length() * 0.24) * (1. - turn_gap / 90.).clamp(0., 1.)
        };
        motion.speed = speed.min(motion.speed + limit / 7.);
        let step = delta.clamp_length_max(motion.speed);
        if motion.grounded {
            // No-AI bodies need an explicit downwards request even at rest. Steel's
            // movement solver sweeps the entire box and handles steps and headroom.
            motion.fall_speed = (motion.fall_speed + FALL_ACCELERATION).min(MAX_FALL_SPEED);
            let movement = step - DVec3::Y * motion.fall_speed;
            if !w.is_loaded(BlockPos::from(here + movement)) {
                return true;
            }
            if let Some(result) = Arc::clone(e).move_entity(MoverType::SelfMovement, movement)
                && result.on_ground
            {
                motion.fall_speed = 0.;
            }
            return true;
        }
        if step == DVec3::ZERO {
            return true;
        }
        let lateral = step.cross(DVec3::Y);
        for shift in [step, DVec3::Y * motion.speed, lateral, -lateral] {
            if shift != DVec3::ZERO && open(here + shift) {
                return e.try_set_position(here + shift).is_ok();
            }
        }
        true
    }

    pub(super) fn tick(
        &mut self,
        p: &Arc<Player>,
        w: &Arc<World>,
        s: &Arc<Spell>,
        now: u64,
        book: &Wands,
    ) -> bool {
        let Some(e) = self.body.upgrade() else {
            return false;
        };
        if !e.is_alive() || e.is_removed() || !e.level().is_some_and(|l| Arc::ptr_eq(&l, w)) {
            return false;
        }
        let mobile = matches!(self.kind, Familiar | Swarm | Resurrection);
        let clock = now + u64::from(e.id().unsigned_abs());
        let attack = clock.is_multiple_of(SECOND);
        if mobile {
            let engaged = self.focus.is_some();
            let target = if s.has(Mercy) {
                None
            } else if attack || clock.is_multiple_of(SCAN_INTERVAL) {
                self.focus_target(p, w, e.as_ref())
            } else {
                self.focus.as_ref().and_then(Weak::upgrade)
            };
            if engaged && self.focus.is_none() {
                self.motion.hold_until = now + LINGER;
            }
            if let Some(post) = &self.post
                && clock.is_multiple_of(2)
            {
                self.threat = post.watch(book, p, w, now);
            }
            let support = self.kind == Familiar && s.support();
            if !self.steer(&e, p, w, target.as_deref(), support, now) {
                return false;
            }
            if let Some(post) = &self.post
                && let Some(dir) = self.threat
                && post.ready(p, e.as_ref(), dir)
                && visible(w, p.bounding_box().center(), e.bounding_box().center())
            {
                if !self.deployed && (s.has(Wall) || s.has(Dome)) {
                    book.effects.terrain.deploy(p, w, s, dir, now);
                    self.deployed = true;
                }
                if attack {
                    s.fx(w, "trail", e.bounding_box().center(), dir, 0.);
                }
            }
        }
        if !attack {
            return true;
        }
        let start = e.bounding_box().center();
        s.fx(w, "trail", start, DVec3::Y * 0.25, 0.);
        let targets = || {
            nearby(w, start, RANGE).into_iter().filter(|t| {
                t.id() != e.id()
                    && barrage::hostile(t.as_ref())
                    && visible(w, start, t.bounding_box().center())
            })
        };
        if self.kind == Decoy {
            for t in targets() {
                if let Some(m) = t.as_mob() {
                    m.set_target(Some(&e));
                }
            }
            return true;
        }
        if s.has(Mercy) || self.kind == Familiar && s.support() {
            if !mobile
                || (start.distance(p.bounding_box().center()) <= RANGE
                    && visible(w, start, p.bounding_box().center()))
            {
                s.bless(p, 0.25, 0.);
                if self.kind == Familiar {
                    if s.has(Sanctuary) {
                        p.heal(2. * s.power());
                    }
                    if s.has(Purification)
                        && let Some(effect) = p.active_mob_effects().into_iter().find(|effect| {
                            matches!(
                                effect.effect().category,
                                super::super::MobEffectCategory::Harmful
                            )
                        })
                    {
                        super::super::dispel(p.as_ref(), effect.effect());
                    }
                    s.fx(w, "arc", start, p.bounding_box().center() - start, 0.25);
                }
            }
            if s.has(Mercy) {
                return true;
            }
        }
        if let (Some(post), Some(dir)) = (&self.post, self.threat)
            && !post.ready(p, e.as_ref(), dir)
        {
            return true;
        }
        let target = if mobile {
            self.focus.as_ref().and_then(Weak::upgrade).filter(|t| {
                let end = t.bounding_box().center();
                start.distance(end) <= RANGE && visible(w, start, end)
            })
        } else {
            targets().next()
        };
        if self.kind == Possession
            && let Some(m) = e.as_mob()
        {
            m.set_target(target.as_ref());
        }
        let Some(t) = target else {
            return true;
        };
        let end = t.bounding_box().center();
        if self.kind == Familiar && s.has(Inheritance) {
            if let Some(aim) = (end - start).try_normalize() {
                s.fx(w, "cast", start, aim, 1.);
                book.volley(p, s, now, start, aim, Some(&e));
            }
            return true;
        }
        s.fx(w, "arc", start, end - start, 0.5);
        let strength = match self.kind {
            Swarm => 1.,
            Possession => 2.,
            _ => s.stat(self.kind) as f32,
        };
        if s.has(Inheritance) {
            s.impact(
                p,
                w,
                end,
                strength / s.damage().max(1.),
                (end - start).normalize_or_zero().into(),
                None,
            );
        } else {
            hit(p, w, t.as_ref(), strength);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        behavior::init_behaviors,
        entity::{LivingEntity, entities::ZombieEntity, init_entities, next_entity_id},
        player::ResetReason,
        test_support::{TestPlayerBuilder, fresh_test_world, insert_ready_full_chunk},
    };
    use steel_utils::ChunkPos;

    #[test]
    fn unique_guard_tracks_then_returns_and_releases_body() {
        steel_registry::init_vanilla_registry();
        init_behaviors();
        init_entities();
        let fixture = fresh_test_world("wand_guard");
        let w = &fixture.world;
        insert_ready_full_chunk(w, ChunkPos::new(0, 0));
        let p = TestPlayerBuilder::new(Arc::clone(w), "Caller", next_entity_id()).build();
        assert!(w.add_player(Arc::clone(&p), ResetReason::InitialJoin));
        let _ = p.mark_joined_world();
        p.teleport_to(DVec3::new(1., 64., 8.)).unwrap();
        let spell:Spell=serde_json::from_str(r#"{"wood":"Birch","elements":["Ice","Fire"],"element_tiers":["Common","Unique","Common"],"runes":["Familiar"],"exponential":true}"#).unwrap();
        assert_eq!(spell.familiar_model(), Some("Fire"));
        let spell = Arc::new(spell);
        let book = Wands::default();
        let mut spirit = Spirit::new(&p, w, &spell, Familiar, p.position(), 0., None).unwrap();
        let body = spirit.body.upgrade().unwrap();
        assert!(body.bounding_box().width() > 2.);
        let home = body.position();
        for tick in 0..40 {
            assert!(spirit.tick(&p, w, &spell, tick, &book));
        }
        assert_eq!(home, body.position());
        let z = Arc::new(ZombieEntity::new(
            &mobs::ZOMBIE,
            next_entity_id(),
            DVec3::new(15., 64., 8.),
            Arc::downgrade(w),
        ));
        w.try_add_entity(Arc::<ZombieEntity>::clone(&z)).unwrap();
        let health = z.get_health();
        for tick in 40..80 {
            assert!(spirit.tick(&p, w, &spell, tick, &book));
        }
        assert!(body.position().distance(z.position()) < RANGE);
        assert!(body.position().distance(home) > 3.);
        assert!(z.get_health() < health);
        let perch = body.position();
        z.set_removed(RemovalReason::Discarded);
        for tick in 80..120 {
            assert!(spirit.tick(&p, w, &spell, tick, &book));
            assert_eq!(body.position(), perch);
        }
        for tick in 120..200 {
            let yaw = body.rotation().0;
            assert!(spirit.tick(&p, w, &spell, tick, &book));
            let change = (body.rotation().0 - yaw + 180.).rem_euclid(360.) - 180.;
            assert!(change.abs() <= RETURN_TURN_DEGREES + 0.01);
        }
        p.set_rotation((135., 0.));
        for tick in 200..240 {
            assert!(spirit.tick(&p, w, &spell, tick, &book));
        }
        assert!(home.distance(body.position()) < 0.4);
        assert!((body.rotation().0 - 135.).abs() < 1.);
        drop(spirit);
        assert!(body.is_removed());
    }

    #[test]
    fn golems_climb_a_slab_and_block_but_stop_at_a_wall() {
        use steel_registry::vanilla_blocks as b;
        use steel_utils::types::UpdateFlags;
        steel_registry::init_vanilla_registry();
        init_behaviors();
        init_entities();
        let fixture = fresh_test_world("wand_footing");
        let w = &fixture.world;
        insert_ready_full_chunk(w, ChunkPos::new(0, 0));
        let p = TestPlayerBuilder::new(Arc::clone(w), "Walker", next_entity_id()).build();
        assert!(w.add_player(Arc::clone(&p), ResetReason::InitialJoin));
        let _ = p.mark_joined_world();
        for x in 0..16 {
            for z in 6..11 {
                let top = match x {
                    0..=8 => 63,
                    9..=11 => 64,
                    _ => 66,
                };
                for y in 63..=top {
                    w.set_block(
                        BlockPos::new(x, y, z),
                        b::STONE.default_state(),
                        UpdateFlags::UPDATE_ALL,
                    );
                }
                if (6..8).contains(&x) {
                    w.set_block(
                        BlockPos::new(x, 64, z),
                        b::STONE_SLAB.default_state(),
                        UpdateFlags::UPDATE_ALL,
                    );
                }
            }
        }
        for tier in ["Common", "Unique"] {
            p.teleport_to(DVec3::new(1., 64., 8.)).unwrap();
            let spell: Spell=serde_json::from_value(serde_json::json!({
                "wood":"Birch","elements":["Earth"],"element_tiers":[tier,"Common","Common"],"runes":["Familiar"]
            })).unwrap();
            let spell = Arc::new(spell);
            let book = Wands::default();
            let mut spirit = Spirit::new(&p, w, &spell, Familiar, p.position(), 0., None).unwrap();
            let body = spirit.body.upgrade().unwrap();
            p.teleport_to(DVec3::new(11., 65., 8.)).unwrap();
            let mut slab = false;
            for tick in 0..100 {
                assert!(spirit.tick(&p, w, &spell, tick, &book));
                slab |= (body.position().y - 64.5).abs() < 0.001;
            }
            assert!(slab, "{tier} missed slab {:?}", body.position());
            assert!(
                (body.position().y - 65.).abs() < 0.001 && (10.0..13.).contains(&body.position().x),
                "{tier} wall {:?}",
                body.position()
            );
            p.teleport_to(DVec3::new(1., 64., 8.)).unwrap();
            for tick in 100..200 {
                assert!(spirit.tick(&p, w, &spell, tick, &book));
            }
            assert!(
                body.position().distance(DVec3::new(4., 64., 8.)) < 0.2,
                "{tier} return {:?}",
                body.position()
            );
        }
    }

    #[test]
    fn familiar_hp_follows_rarity_and_death_interrupts_casting() {
        use steel_registry::vanilla_game_rules::PVP;
        steel_registry::init_vanilla_registry();
        init_behaviors();
        init_entities();
        let fixture = fresh_test_world("wand_familiar_hp");
        let w = &fixture.world;
        insert_ready_full_chunk(w, ChunkPos::new(0, 0));
        let join = |name, x| {
            let p = TestPlayerBuilder::new(Arc::clone(w), name, next_entity_id()).build();
            assert!(w.add_player(Arc::clone(&p), ResetReason::InitialJoin));
            let _ = p.mark_joined_world();
            p.teleport_to(DVec3::new(x, 64., 8.)).unwrap();
            p.set_client_loaded(true);
            p
        };
        let owner = join("Keeper", 4.);
        let opponent = join("Rival", 12.);
        let spell = |element, modifier| {
            serde_json::from_value::<Spell>(serde_json::json!({
                "wood":"Birch","elements":["Fire"],"element_tiers":[element,"Common","Common"],
                "runes":["Familiar"], "tiers":[modifier,"Common","Common","Common"]
            }))
            .unwrap()
        };
        let mut last = 0.;
        for rank in [
            "Common",
            "Uncommon",
            "Rare",
            "Epic",
            "Legendary",
            "Mythic",
            "Divine",
            "Unique",
        ] {
            let hp = spell(rank, "Common").familiar_health();
            assert!(hp > last);
            assert_eq!(hp, spell("Common", rank).familiar_health());
            assert_eq!(hp, spell(rank, rank).familiar_health());
            last = hp;
        }
        for (tier, hp) in [("Common", 24.), ("Unique", 720.)] {
            let s = spell(tier, "Common");
            let mut spirit =
                Spirit::new(&owner, w, &s, Familiar, owner.position(), 0., None).unwrap();
            let body = spirit.body.upgrade().unwrap();
            let living = body.as_living_entity().unwrap();
            assert_eq!((living.get_health(), living.get_max_health()), (hp, hp));
            assert!(!hit(&owner, w, body.as_ref(), 10.));
            assert!(w.set_game_rule(&PVP, false));
            assert!(!hit(&opponent, w, body.as_ref(), 10.));
            assert!(w.set_game_rule(&PVP, true));
            assert!(hit(&opponent, w, body.as_ref(), 10.));
            assert_eq!(living.get_health(), hp - 10.);
            assert!(hit(&opponent, w, body.as_ref(), hp + 10.));
            assert!(!spirit.tick(&owner, w, &Arc::new(s), SECOND, &Wands::default()));
            drop(spirit);
            assert!(body.is_removed());
        }
    }
}
