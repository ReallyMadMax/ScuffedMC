//! Each binding stores its own recovery. Only the server advances bolts.
mod affinity;
mod escort;
mod impact;
mod mana;
mod recipe;
mod spirits;
mod terrain;
mod weave;
use super::{
    Arc, ClipBlockShape, ClipFluid, DVec3, Entity, FxHashMap, Player, SECOND, SyncMutex, Uuid,
    Weak, World, allies, barrage, message, nearby, shared,
};
use recipe::{Element, Rune, Spell, Wood};
pub(crate) use recipe::{craft, gem_seed, inventory_slots, is_staff, is_wand, seed_gem, unpack};
use steel_utils::{BlockPos, Direction};

const SPARK_RANGE: f64 = 5.;
const SEEK_RADIUS: f64 = 8.;
// Standard lifetime. Upgraded long-range casts can need more flight time.
const MAX_AGE: u64 = 16 * SECOND;
const ECHO_DELAY: u64 = 12;
const WALL_GAP: f64 = 0.04;
const FAN_ANGLE: f64 = 0.21;
// Cover the longest upgraded Reach + Focus casts and their impact footprint.
const FX_RADIUS: f64 = 256.;

#[derive(Default)]
pub(crate) struct Wands {
    effects: weave::Effects,
    escorts: escort::Escorts,
    clock: mana::Clock,
    familiar_ready: SyncMutex<FxHashMap<Uuid, u64>>,
    flight: SyncMutex<Vec<Bolt>>,
    channels: SyncMutex<FxHashMap<Uuid, (u64, Arc<Channel>)>>,
}

#[derive(Clone, Copy)]
struct ImpactDirection {
    self_cast: bool,
    travel: DVec3,
    face: Option<Direction>,
    // Segment origin and remaining path length before this beam contact.
    beam: Option<(DVec3, f64)>,
}

impl From<DVec3> for ImpactDirection {
    fn from(travel: DVec3) -> Self {
        Self {
            self_cast: false,
            travel,
            face: None,
            beam: None,
        }
    }
}

#[derive(Clone, Copy)]
enum Stage {
    Primary,
    Spark,
    Aftershock(u64, Option<Direction>),
}

// A fresh press always starts a different channel, even for identical wands.
// Only primary pulses from the same hold can reuse a spent mirror.
struct Channel {
    spell: Arc<Spell>,
    mirrors: SyncMutex<FxHashMap<Uuid, (f64, f32)>>,
}

enum Flight {
    Outbound,
    Returning(Weak<Player>),
    Returned,
}

struct Bolt {
    channel: Option<Arc<Channel>>,
    reflection: Flight,
    transmission: f32,
    stage: Stage,
    inherited: Option<Weak<dyn Entity>>,
    visited: Vec<i32>,
    pierces: u32,
    relay: bool,
    caster: Weak<Player>,
    world: Weak<World>,
    spell: Arc<Spell>,
    pos: DVec3,
    dir: DVec3,
    left: f64,
    bounces: u32,
    born: u64,
}

// Client sends one pulse every four ticks. Allow two ticks of network jitter.
const CHANNEL_GAP: u64 = SECOND / 5 + 2;

impl Wands {
    pub(super) fn sync(&self, p: &Player, now: u64) {
        self.clock.send(p, now);
    }
    pub(super) fn reset(&self, id: Uuid) {
        self.channels.lock().remove(&id);
        self.effects.reset(id);
        self.escorts.clear(id);
        self.flight
            .lock()
            .retain(|b| b.caster.upgrade().is_some_and(|p| p.uuid() != id));
    }
    fn pay(
        &self,
        id: Uuid,
        item: &mut steel_registry::item_stack::ItemStack,
        spell: &Spell,
        now: u64,
    ) -> Result<(), String> {
        let recovery = spell.recovery();
        let mut charge = || self.clock.charge(item, now, spell.mana(), recovery);
        if !spell.has(Rune::Familiar) {
            return charge();
        }
        // Changing wands or re-binding ingredients cannot skip summon recovery.
        let mut ready = self.familiar_ready.lock();
        if let Some(&until) = ready.get(&id).filter(|&&tick| tick > now) {
            return Err(format!(
                "Familiar · {:.1}s",
                (until - now) as f64 / SECOND as f64
            ));
        }
        charge()?;
        ready.insert(id, now + recovery);
        Ok(())
    }

    pub(super) fn cast(&self, p: &Arc<Player>, now: u64) {
        self.cast_input(p, now, false);
    }

    pub(super) fn cast_input(&self, p: &Arc<Player>, now: u64, held: bool) {
        use crate::inventory::container::Container;
        if !held {
            self.channels.lock().remove(&p.uuid());
        }
        let (spell, result) = {
            let mut inventory = p.inventory.lock();
            let item = inventory.get_selected_item_mut();
            let Some(spell) = Spell::read(item) else {
                if held {
                    return;
                }
                drop(inventory);
                shared::report(p, "Hold a crafted wand or staff in your main hand");
                return;
            };
            if spell.elements.is_empty() {
                drop(inventory);
                if !held {
                    shared::report(p, "Add an element at the wand bench to cast");
                }
                return;
            }
            if held && (!spell.channels() || p.is_crouching()) {
                return;
            }
            if let Some(error) = spell.binding_error() {
                if held {
                    return;
                }
                drop(inventory);
                shared::report(p, error);
                return;
            }
            let result = self.pay(p.uuid(), item, &spell, now);
            if result.is_ok() {
                inventory.set_changed();
            }
            (spell, result)
        };
        if held && result.is_err() {
            // A pulse arriving a tick early cannot fire, but the same key is
            // still down. A failed payment after recovery ends the sequence.
            let mut channels = self.channels.lock();
            if let Some((last, channel)) = channels.get_mut(&p.uuid())
                && *channel.spell == spell
                && now.saturating_sub(*last) < spell.recovery()
            {
                *last = now;
            } else {
                channels.remove(&p.uuid());
            }
            return;
        }
        self.sync(p, now);
        if let Err(error) = result {
            shared::report(p, &error);
            return;
        }
        let self_cast = p.is_crouching();
        let spell = if spell.channels() && !self_cast {
            let mut channels = self.channels.lock();
            let key = p.uuid();
            if let Some((last, channel)) = channels.get_mut(&key)
                && *channel.spell == spell
                && now.saturating_sub(*last) <= CHANNEL_GAP
            {
                *last = now;
                Arc::clone(&channel.spell)
            } else {
                let spell = Arc::new(spell);
                channels.insert(
                    key,
                    (
                        now,
                        Arc::new(Channel {
                            spell: Arc::clone(&spell),
                            mirrors: SyncMutex::default(),
                        }),
                    ),
                );
                spell
            }
        } else {
            Arc::new(spell)
        };
        self.begin(p, spell, now, self_cast, 0);
    }
    fn launch(&self, p: &Arc<Player>, spell: Arc<Spell>, now: u64, self_cast: bool) {
        let w = p.get_world();
        let eye = p.position() + DVec3::Y * p.get_eye_height();
        let aim = if spell.has(Rune::Reverse) {
            -p.look_angle()
        } else {
            p.look_angle()
        };
        let cast = if self_cast { "selfcast" } else { "cast" };
        spell.fx(&w, cast, eye, aim, 1.);
        if !spell.has(Rune::OnImpact) {
            if spell.personal_guard() && !spell.has(Rune::Familiar) {
                self.arm_guard(p, &spell, now);
            }
            self.movement(p, &spell, aim, now);
        }
        if self_cast {
            self.resolve(
                p,
                &spell,
                p.position() + DVec3::Y * 0.5,
                None,
                ImpactDirection {
                    self_cast: true,
                    ..ImpactDirection::from(DVec3::ZERO)
                },
                now,
            );
            return;
        }
        self.volley(p, &spell, now, eye, aim, None);
    }

    fn volley(
        &self,
        p: &Arc<Player>,
        spell: &Arc<Spell>,
        now: u64,
        eye: DVec3,
        aim: DVec3,
        inherited: Option<&Arc<dyn Entity>>,
    ) {
        let w = p.get_world();
        let forks = spell.extra_bolts();
        let spread = FAN_ANGLE * (if spell.has(Rune::Scatter) { 2. } else { 1. })
            / (1. + spell.bonus(Rune::Sight));
        let side = aim.cross(DVec3::Y).try_normalize().unwrap_or(DVec3::X);
        let channel = if spell.channels() {
            self.channels
                .lock()
                .get(&p.uuid())
                .filter(|(_, c)| Arc::ptr_eq(&c.spell, spell))
                .map(|(_, c)| Arc::clone(c))
        } else {
            None
        };
        let mut flight = self.flight.lock();
        for n in 0..=forks {
            // Keep one inherited bolt on the chosen target even in a two-shot fan.
            let middle = if inherited.is_some() {
                f64::from(forks / 2)
            } else {
                f64::from(forks) * 0.5
            };
            let angle = (f64::from(n) - middle) * spread;
            flight.push(Bolt {
                channel: channel.as_ref().map(Arc::clone),
                reflection: Flight::Outbound,
                transmission: 1.,
                stage: Stage::Primary,
                inherited: inherited.map(Arc::downgrade),
                visited: Vec::new(),
                pierces: spell.rank(Rune::Pierce),
                relay: spell.has(Rune::Relay),
                caster: Arc::downgrade(p),
                world: Arc::downgrade(&w),
                spell: Arc::clone(spell),
                pos: eye,
                dir: aim * angle.cos() + side * angle.sin(),
                left: spell.range(),
                bounces: spell.rank(Rune::Bounce) + u32::from(spell.wood == Wood::Bamboo),
                born: now,
            });
        }
    }
    pub(super) fn tick(&self, now: u64) {
        self.channels
            .lock()
            .retain(|_, (last, _)| now.saturating_sub(*last) <= CHANNEL_GAP);
        self.update(now);
        // Effects may trigger another ability. Never hold the queue lock across world calls.
        let mut bolts = std::mem::take(&mut *self.flight.lock());
        if bolts.is_empty() {
            return;
        }
        let mut children = Vec::new();
        bolts.retain_mut(|bolt| {
            if !bolt.is_beam() || bolt.is_sun() {
                return bolt.advance(now, &mut children, self);
            }
            // Each continuation consumes one bounce, pierce or relay. Resolve the
            // entire pulse this tick so a released beam never keeps travelling.
            // A reflected beam also resolves its return leg in this tick.
            for _ in 0..=bolt.bounces + bolt.pierces + u32::from(bolt.relay) + 1 {
                if !bolt.advance(now, &mut children, self) {
                    break;
                }
            }
            false
        });
        bolts.append(&mut children);
        self.flight.lock().append(&mut bolts);
    }
}

fn players_in_sphere(w: &World, at: DVec3, radius: f64) -> Vec<Arc<Player>> {
    let mut players = Vec::new();
    w.players.iter_players(|_, p| {
        if Entity::is_alive(p.as_ref())
            && !p.is_spectator()
            && p.bounding_box().distance_to_sqr(at) <= radius * radius
        {
            players.push(Arc::clone(p));
        }
        true
    });
    players
}

fn mobs_in_sphere(
    w: &World,
    at: DVec3,
    radius: f64,
    caster: Option<&Player>,
) -> Vec<Arc<dyn Entity>> {
    // The broad phase uses strict box overlap. Include tangencies before the exact sphere test.
    let size = radius * 2.;
    let area = steel_utils::WorldAabb::of_size(at, size, size, size)
        .inflate(f64::EPSILON * at.abs().max_element().max(size));
    let mut targets = w.get_entities_in_aabb_matching(&area, |e| {
        e.as_player().is_none()
            && e.is_alive()
            && (barrage::hostile(e) || caster.is_some_and(|p| e.base().opposing_familiar(p)))
            && e.bounding_box().distance_to_sqr(at) <= radius * radius
    });
    if caster.is_none() {
        nearest_targets(&mut targets, at);
    }
    targets
}

fn spell_targets(w: &World, caster: &Player, at: DVec3, radius: f64) -> Vec<Arc<dyn Entity>> {
    let mut targets = mobs_in_sphere(w, at, radius, Some(caster));
    targets.extend(
        players_in_sphere(w, at, radius)
            .into_iter()
            .filter(|other| opponents(caster, other))
            .map(|other| other as Arc<dyn Entity>),
    );
    nearest_targets(&mut targets, at);
    targets
}

fn nearest_targets(targets: &mut Vec<Arc<dyn Entity>>, at: DVec3) {
    targets.sort_unstable_by(|a, b| {
        a.bounding_box()
            .distance_to_sqr(at)
            .total_cmp(&b.bounding_box().distance_to_sqr(at))
    });
    targets.truncate(super::MAX_TARGETS);
}

// Collision and targeting are independent of health loss. Player::hurt
// still enforces Creative immunity after guards and contact are resolved.
fn opponents(caster: &Player, target: &Player) -> bool {
    caster.uuid() != target.uuid()
        && !target.is_spectator()
        && !caster.is_allied_to(target)
        && caster.can_harm_player(target)
}

fn visible(w: &World, a: DVec3, b: DVec3) -> bool {
    w.clip(a, b, ClipBlockShape::Collider, ClipFluid::None).miss
}

// Check section entries, including diagonal crossings, without loading terrain.
// A long Reach cast may still hit a wall before the first unavailable section.
fn loaded_beam_length(w: &World, start: DVec3, dir: DVec3, range: f64) -> f64 {
    let mut distance = 0.;
    const EPS: f64 = 1e-6;
    while distance < range {
        let point = start + dir * (distance + EPS);
        if !w.is_loaded(BlockPos::from(point)) {
            return (distance - EPS).max(0.);
        }
        let mut next = range;
        for (v, d) in point.to_array().into_iter().zip(dir.to_array()) {
            if d != 0. {
                let edge = (v / 16.).floor() * 16. + if d > 0. { 16. } else { 0. };
                next = next.min(distance + EPS + (edge - v) / d);
            }
        }
        distance = next;
    }
    range
}

impl Bolt {
    fn rebound(
        &mut self,
        owner: &Arc<Player>,
        shooter: &Arc<Player>,
        at: DVec3,
        factor: f32,
        now: u64,
    ) {
        self.reflection = Flight::Returning(Arc::downgrade(shooter));
        self.caster = Arc::downgrade(owner);
        self.pos = at;
        self.born = now;
        self.left = match self.stage {
            Stage::Spark => SPARK_RANGE * self.spell.factor(Rune::Split, Rune::Reach),
            _ => self.spell.range(),
        };
        self.transmission *= factor;
        self.visited.clear();
        self.dir = (shooter.bounding_box().center() - at).normalize_or_zero();
    }

    fn is_beam(&self) -> bool {
        self.spell.channels() && matches!(self.stage, Stage::Primary) && self.inherited.is_none()
    }

    fn is_sun(&self) -> bool {
        self.is_beam() && self.spell.contains(Element::Fire) && self.spell.contains(Element::Light)
    }

    fn advance(&mut self, now: u64, children: &mut Vec<Bolt>, book: &Wands) -> bool {
        let (Some(p), Some(w)) = (self.caster.upgrade(), self.world.upgrade()) else {
            return false;
        };
        let age = now.saturating_sub(self.born);
        if (age > MAX_AGE && age > (self.spell.range() / self.spell.speed()).ceil() as u64)
            || !p.has_joined_world()
            || !Entity::is_alive(p.as_ref())
            || p.is_spectator()
            || !Arc::ptr_eq(&w, &p.get_world())
        {
            return false;
        }
        let s = &self.spell;
        let mut scale = self.transmission
            * if let Some(source) = &self.inherited {
                if !source
                    .upgrade()
                    .is_some_and(|e| e.is_alive() && !e.is_removed())
                {
                    return false;
                }
                s.stat(Rune::Familiar) as f32 / s.damage().max(1.)
            } else {
                1.
            };
        if let Stage::Aftershock(due, face) = self.stage {
            if now < due {
                return true;
            }
            if w.is_loaded(BlockPos::containing(self.pos.x, self.pos.y, self.pos.z)) {
                s.fx(
                    &w,
                    "echo",
                    self.pos,
                    face.map_or(DVec3::ZERO, |f| f.offset_vec().as_dvec3()),
                    1.,
                );
                s.pulse(
                    &p,
                    &w,
                    self.pos,
                    0.5 * scale * s.bonus(Rune::Echo) as f32,
                    ImpactDirection {
                        self_cast: false,
                        travel: DVec3::ZERO,
                        face,
                        beam: None,
                    },
                );
            }
            return false;
        }
        let seek = s.bonus(Rune::Homing) + s.wood_bonus(Wood::PaleOak);
        // Sweep the whole beam using the same blockers and target checks as bolts.
        let beam = self.is_beam();
        // Solar pulses travel independently after release. Sweep one tick of
        // their flight, keeping the same collision and range budget as Channel.
        let sun = self.is_sun();
        let speed = if sun {
            s.speed() * 0.64
        } else if beam {
            self.left
        } else {
            s.speed()
        };
        let trail = if sun {
            "sun"
        } else if beam {
            "beam"
        } else {
            "trail"
        };
        let start = self.pos;
        // Fast bolts can cross the entire seek radius in a single tick.
        let seek_range = SEEK_RADIUS * s.factor(Rune::Homing, Rune::Reach);
        let mut scan = (speed.min(self.left) + 3.).max(seek_range);
        if self.relay {
            scan = scan.max(speed.min(self.left) + s.relay_range());
        }
        let mut targets = if s.has(Rune::Mercy) {
            let mut friends = players_in_sphere(&w, start, scan);
            friends.retain(|other| other.uuid() != p.uuid());
            friends.sort_by(|a, b| {
                a.position()
                    .distance_squared(start)
                    .total_cmp(&b.position().distance_squared(start))
            });
            friends
                .into_iter()
                .map(|ally| ally as Arc<dyn Entity>)
                .collect::<Vec<_>>()
        } else {
            spell_targets(&w, &p, start, scan)
        };
        targets.retain(|target| !self.visited.contains(&target.id()));
        if let Flight::Returning(original) = &self.reflection {
            if let Some(target) = original.upgrade().filter(|a| {
                a.has_joined_world()
                    && Entity::is_alive(a.as_ref())
                    && Arc::ptr_eq(&a.get_world(), &w)
                    && opponents(&p, a)
            }) {
                self.dir = (target.bounding_box().center() - start)
                    .try_normalize()
                    .unwrap_or(self.dir);
            } else {
                self.reflection = Flight::Returned;
            }
        } else if seek > 0. {
            for target in &targets {
                let center = target.bounding_box().center();
                if center.distance_squared(start) > seek_range * seek_range {
                    continue;
                }
                let toward = (center - start).normalize_or_zero();
                if toward.dot(self.dir) > 0. && visible(&w, start, center) {
                    self.dir = self.dir.lerp(toward, (0.22 * seek).min(1.)).normalize();
                    break;
                }
            }
        }
        let budget = self.left;
        let distance = if beam {
            loaded_beam_length(&w, start, self.dir, speed.min(self.left))
        } else {
            speed.min(self.left)
        };
        let end = start + self.dir * distance;
        if distance <= 0. || (!beam && !w.is_loaded(BlockPos::from(end))) {
            return false;
        }
        // Absorption needs a surface to land on even over deep open water.
        let fluid = if s.has(Rune::Absorption)
            && self.inherited.is_none()
            && !matches!(self.stage, Stage::Spark)
        {
            ClipFluid::Any
        } else {
            ClipFluid::None
        };
        let wall = w.clip(start, end, ClipBlockShape::Collider, fluid);
        // A step ending exactly on a face makes the next clip report its inside probe.
        // The bolt already touched the surface at the start of that step.
        let mut stop = if wall.inside { start } else { wall.location };
        let mut contact = None;
        // Keep the phase of trail markings continuous across turns and reflections.
        let traveled = match self.stage {
            Stage::Spark => SPARK_RANGE * s.factor(Rune::Split, Rune::Reach),
            _ => s.range(),
        } - self.left;
        let hit_radius = if beam {
            0.18 * (s.radius() / 2.5).clamp(0.5, 8.)
        } else {
            0.18
        };
        let mut consider = |target: &dyn Entity| {
            let bounds = target.bounding_box().inflate(hit_radius);
            if let Some(point) = barrage::first_contact(bounds, start, stop)
                && visible(&w, start, bounds.center())
            {
                stop = point;
                contact = Some(target.id());
            }
        };
        for target in &targets {
            consider(target.as_ref());
        }
        // Interception can also catch a near miss outside the target hitbox.
        let spark = matches!(self.stage, Stage::Spark);
        let fraction = if spark {
            0.3 * s.bonus(Rune::Split) as f32
        } else {
            1.
        };
        let mut player_hit = None;
        if !s.has(Rune::Mercy) {
            let mut players = allies(
                &w,
                start,
                speed.min(self.left)
                    + weave::MAX_INTERCEPT_RADIUS.max(Spell::MAX_PANEL_RADIUS)
                    + 2.,
            );
            players.retain(|other| opponents(&p, other));
            let panel = book.panel_hit(&p, &w, start, stop, now);
            let mirror = if matches!(self.reflection, Flight::Outbound) {
                book.mirror_hit(&players, start, stop, now, self.channel.as_deref())
            } else {
                None
            };
            let panel_first = panel.is_some_and(|(_, at)| {
                mirror.is_none_or(|(_, m)| start.distance_squared(at) <= start.distance_squared(m))
            });
            let limit = if panel_first {
                panel.map(|(_, at)| at)
            } else {
                mirror.map(|(_, at)| at)
            };
            if let Some(at) = book.intercept(&w, &players, s, start, limit.unwrap_or(stop), now) {
                s.fx(&w, trail, start, at - start, traveled as f32);
                s.fx(&w, "bounce", at, -self.dir, 1.);
                return false;
            }
            for before in [true, false] {
                if before == panel_first
                    && let Some((id, at)) = panel
                {
                    let through =
                        book.absorb_panel(id, at, Some(s), s.damage() * scale * fraction, now);
                    if through <= 0. {
                        s.fx(&w, trail, start, at - start, traveled as f32);
                        s.fx(&w, "bounce", at, -self.dir, 1.);
                        return false;
                    }
                    self.transmission *= through;
                    scale *= through;
                }
                if before
                    && let Some((owner, at)) = mirror
                    && let Some(factor) = book.reflect_hit(
                        owner,
                        p.as_ref(),
                        at,
                        Some(s),
                        self.channel.as_deref(),
                        now,
                    )
                {
                    s.fx(&w, trail, start, at - start, traveled as f32);
                    self.rebound(owner, &p, at, factor, now);
                    return true;
                }
            }
            player_hit = players
                .into_iter()
                .find(|other| Some(other.id()) == contact);
        }
        self.left -= start.distance(stop);
        self.pos = stop;
        s.fx(&w, trail, start, stop - start, traveled as f32);
        if matches!(self.reflection, Flight::Returning(_)) && (contact.is_some() || !wall.miss) {
            self.reflection = Flight::Returned;
        }
        let impact = ImpactDirection {
            self_cast: false,
            travel: if sun || contact.is_some() || !wall.miss {
                self.dir
            } else {
                DVec3::ZERO
            },
            face: (contact.is_none() && !wall.miss).then_some(wall.direction),
            beam: beam.then_some((start, budget)),
        };
        if contact.is_none() && !wall.miss {
            if !wall.world_border_hit && !s.has(Rune::Mercy) {
                book.effects.terrain.strike(
                    &p,
                    &w,
                    (wall.block_pos, stop),
                    s,
                    scale * fraction,
                    now,
                );
            }
            let normal = wall.direction.offset_vec().as_dvec3();
            if self.bounces > 0 && !wall.world_border_hit && self.left > WALL_GAP {
                if beam {
                    book.resolve_scaled(&p, s, self.pos, None, impact, now, scale);
                    self.left -= WALL_GAP;
                }
                self.pos += normal * WALL_GAP;
                self.bounces -= 1;
                self.dir -= 2. * self.dir.dot(normal) * normal;
                s.fx(&w, "bounce", self.pos, normal, 1.);
                return true;
            }
        } else if sun && contact.is_none() {
            if distance + 1e-7 < speed.min(budget) {
                return false;
            }
            if self.left > 1e-7 {
                return true;
            }
        } else if !beam && contact.is_none() && self.left > WALL_GAP {
            return true;
        }
        if beam && !sun && contact.is_none() && wall.miss {
            return false;
        }
        let hit_dir = impact.travel;
        let mut strength = scale * fraction;
        let victim = player_hit.as_deref().map(|p| p as &dyn Entity).or_else(|| {
            targets
                .iter()
                .find(|e| Some(e.id()) == contact)
                .map(AsRef::as_ref)
        });
        let raw = s.damage() * strength;
        if raw > 0.
            && let Some(victim) = victim
        {
            let (left, returned) =
                book.screen(victim, p.as_ref(), -self.dir, raw, true, Some(self), now);
            if let Some(r) = returned {
                self.rebound(&r.owner, &p, r.at, r.factor, now);
                return true;
            }
            if left <= 0. {
                return false;
            }
            if left != raw {
                strength = left / s.damage();
            }
        }
        let direct = player_hit.map(|target| {
            book.bolt_damage(&p, &target, s, strength, now);
            target.id()
        });
        if spark {
            s.impact(&p, &w, self.pos, strength, impact, direct);
            return false;
        }
        if s.has(Rune::OnImpact) && hit_dir == DVec3::ZERO {
            return false;
        }
        if self.inherited.is_some() {
            // Flight, pierce, relay, split and echo continue normally. Do not re-arm
            // gates, move the owner, edit terrain, or recursively summon a new caster.
            s.impact(&p, &w, self.pos, strength, impact, direct);
        } else {
            book.resolve_scaled(&p, s, self.pos, direct, impact, now, strength);
        }
        if let Some(id) = contact {
            self.visited.push(id);
            if self.left > WALL_GAP {
                if self.relay
                    && let Some(dir) = targets.iter().filter(|e| e.id() != id).find_map(|e| {
                        let at = e.bounding_box().center();
                        if at.distance(self.pos) <= s.relay_range() && visible(&w, self.pos, at) {
                            (at - self.pos).try_normalize()
                        } else {
                            None
                        }
                    })
                {
                    s.fx(&w, "relay", self.pos, dir, 1.);
                    self.relay = false;
                    self.dir = dir;
                    return true;
                }
                if self.pierces > 0 {
                    s.fx(&w, "pierce", self.pos, self.dir, 1.);
                    self.pierces -= 1;
                    return true;
                }
            }
        }
        if s.has(Rune::Split) {
            s.fx(
                &w,
                "split",
                self.pos,
                impact
                    .face
                    .map_or(DVec3::ZERO, |f| f.offset_vec().as_dvec3()),
                1.,
            );
        }
        self.finish(now, children, impact.face);
        false
    }
    // Only primary bolts can spawn children. Fork, Relay and Pierce never
    // multiply a second generation, even when all four slots are filled.
    fn finish(&self, now: u64, children: &mut Vec<Bolt>, face: Option<Direction>) {
        let child = |stage, dir, left| Bolt {
            channel: None,
            reflection: if matches!(self.reflection, Flight::Outbound) {
                Flight::Outbound
            } else {
                Flight::Returned
            },
            transmission: self.transmission,
            stage,
            inherited: self.inherited.as_ref().map(Weak::clone),
            dir,
            left,
            pos: self.pos,
            born: now,
            world: Weak::clone(&self.world),
            caster: Weak::clone(&self.caster),
            spell: Arc::clone(&self.spell),
            bounces: 0,
            relay: false,
            pierces: 0,
            visited: self.visited.to_vec(),
        };
        if self.spell.has(Rune::Echo) {
            children.push(child(
                Stage::Aftershock(now + ECHO_DELAY, face),
                DVec3::ZERO,
                0.,
            ));
        }
        if self.spell.has(Rune::Split) {
            for i in 0..3 {
                let angle = std::f64::consts::TAU * f64::from(i) / 3.;
                children.push(child(
                    Stage::Spark,
                    DVec3::new(angle.sin(), 0., angle.cos()),
                    SPARK_RANGE * self.spell.factor(Rune::Split, Rune::Reach),
                ));
            }
        }
    }
}

impl Spell {
    fn visual_cue(
        &self,
        phase: &str,
        at: DVec3,
        delta: DVec3,
        strength_or_distance: f32,
    ) -> String {
        let palette = self
            .elements
            .iter()
            .map(|e| format!("{e:?}"))
            .collect::<Vec<_>>()
            .join(",");
        let mut text = format!(
            "wand {phase} {palette} {:.2} {:.2} {:.2} {:.2} {:.2} {:.2} {:.2}",
            at.x,
            at.y,
            at.z,
            delta.x,
            delta.y,
            delta.z,
            if matches!(phase, "panel" | "aura" | "mirror") {
                self.barrier_radius()
            } else {
                self.radius()
            }
        );
        if phase == "trail" {
            let mut marks = String::new();
            for (rune, tag) in [
                (Rune::Reach, 'R'),
                (Rune::Homing, 'H'),
                (Rune::Swift, 'S'),
                (Rune::Sight, 'T'),
                (Rune::Focus, 'F'),
            ] {
                if self.has(rune) {
                    marks.push(tag);
                }
            }
            if !marks.is_empty() {
                text.push_str(&format!(" {strength_or_distance:.3} {marks}"));
            }
        } else if phase == "beam" && strength_or_distance > 0. {
            text.push_str(" 0 continuation");
        } else if matches!(phase, "cast" | "selfcast" | "utility" | "burst" | "bounce") {
            let runes = if self.runes.is_empty() {
                String::from("-")
            } else {
                self.runes
                    .iter()
                    .map(|r| format!("{r:?}"))
                    .collect::<Vec<_>>()
                    .join(",")
            };
            text.push_str(&format!(
                " {:.3} {:.3} {} {strength_or_distance:.3} {runes}",
                self.power(),
                self.speed(),
                self.duration(SECOND as i32)
            ));
        }
        text
    }

    fn fx(&self, w: &World, phase: &str, at: DVec3, delta: DVec3, strength_or_distance: f32) {
        let text = self.visual_cue(phase, at, delta, strength_or_distance);
        for viewer in allies(w, at, FX_RADIUS) {
            viewer.send_packet(message(&text));
        }
    }
}

#[cfg(test)]
mod tests;
