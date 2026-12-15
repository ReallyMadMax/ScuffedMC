//! A paid familiar carries one finite guard. Position is checked at the hit,
//! independently of which threat the familiar is trying to reach.
use super::super::{LivingEntity, hit};
use super::{
    Arc, DVec3, Entity, FxHashMap, Player, Rune::*, SECOND, Spell, SyncMutex, Uuid, Wands, Weak,
    World, barrage, nearby, opponents, visible,
};
use crate::entity::{RemovalReason, damage::DamageSource};
use steel_registry::{vanilla_damage_type_tags, vanilla_damage_types};

const POST: f64 = 2.8;
const HALF_WIDTH: f64 = 1.45;
const WATCH: f64 = 22.;
const REACTION: u64 = 2 * SECOND;
const MAX_ARRIVAL: f64 = 24.;
const AIM_TOLERANCE: f64 = 1.7;

impl Spell {
    pub(super) fn escort(&self) -> bool {
        self.has(Familiar)
            && [
                Barrier,
                Reflection,
                Fortification,
                Interception,
                Wall,
                Dome,
                Thorns,
                SecondWind,
            ]
            .iter()
            .any(|&r| self.has(r))
    }
    pub(super) fn support(&self) -> bool {
        self.has(Familiar)
            && [
                Mercy,
                Ward,
                Mend,
                Cleanse,
                Harvest,
                Sanctuary,
                Purification,
                Totem,
            ]
            .iter()
            .any(|&r| self.has(r))
    }
}

#[derive(Default)]
pub(super) struct Escorts(SyncMutex<FxHashMap<Uuid, Vec<Weak<Post>>>>);

pub(super) struct Post {
    body: Weak<dyn Entity>,
    spell: Arc<Spell>,
    pool: SyncMutex<Pool>,
}
struct Pool {
    barrier: f32,
    charges: u32,
    wind: bool,
    mirror: bool,
    warning: Option<(DVec3, u64)>,
}

pub(super) fn forward(p: &Player) -> DVec3 {
    let yaw = f64::from(p.rotation().0).to_radians();
    DVec3::new(-yaw.sin(), 0., yaw.cos())
}

fn lane(owner: DVec3, body: &dyn Entity, direction: DVec3) -> bool {
    let offset = body.bounding_box().center() - owner;
    let along = offset.dot(direction);
    let yaw = f64::from(body.rotation().0).to_radians();
    let facing = DVec3::new(-yaw.sin(), 0., yaw.cos());
    (1.65..=3.95).contains(&along)
        && (offset - direction * along).length_squared() <= HALF_WIDTH * HALF_WIDTH
        && facing.dot(direction) > 0.72
}

fn approaching(origin: DVec3, velocity: DVec3, center: DVec3) -> Option<f64> {
    let delta = center - origin;
    let time = delta.dot(velocity) / velocity.length_squared();
    ((0.0..=MAX_ARRIVAL).contains(&time)
        && (delta - velocity * time).length_squared() < AIM_TOLERANCE * AIM_TOLERANCE)
        .then_some(time)
}

impl Escorts {
    pub(super) fn register(&self, p: &Player, body: Weak<dyn Entity>, s: &Arc<Spell>) -> Arc<Post> {
        let post = Arc::new(Post {
            body,
            spell: Arc::clone(s),
            pool: SyncMutex::new(Pool {
                barrier: s.stat(Barrier) as f32,
                charges: s.stat(Interception).round() as u32,
                wind: s.has(SecondWind),
                mirror: s.has(Reflection),
                warning: None,
            }),
        });
        self.0
            .lock()
            .entry(p.uuid())
            .or_default()
            .push(Arc::downgrade(&post));
        post
    }
    pub(super) fn clear(&self, id: Uuid) {
        self.0.lock().remove(&id);
    }
    pub(super) fn prune(&self) {
        self.0.lock().retain(|_, posts| {
            posts.retain(|post| post.strong_count() > 0);
            !posts.is_empty()
        });
    }
    fn for_owner(&self, owner: &Player) -> Vec<Arc<Post>> {
        self.0
            .lock()
            .get(&owner.uuid())
            .into_iter()
            .flatten()
            .filter_map(Weak::upgrade)
            .collect()
    }
}

impl Post {
    // Incoming projectiles outrank a recent hit, then mobs targeting the caster.
    pub(super) fn watch(
        &self,
        book: &Wands,
        p: &Player,
        w: &Arc<World>,
        now: u64,
    ) -> Option<DVec3> {
        let center = p.bounding_box().center();
        let mut incoming = None;
        let mut soonest = f64::INFINITY;
        // Team and PvP checks can acquire player locks. Release the queue first.
        let world = Arc::downgrade(w);
        let candidates: Vec<_> = book
            .flight
            .lock()
            .iter()
            .filter_map(|b| {
                if !b.world.ptr_eq(&world)
                    || matches!(b.stage, super::Stage::Aftershock(..))
                    || b.spell.has(Mercy)
                {
                    return None;
                }
                let speed = b.spell.speed();
                let time = approaching(b.pos, b.dir * speed, center)?;
                (time * speed <= b.left).then(|| (time, b.pos, Weak::clone(&b.caster)))
            })
            .collect();
        for (time, pos, caster) in candidates {
            if time < soonest
                && caster.upgrade().is_some_and(|a| opponents(&a, p))
                && visible(w, center, pos)
            {
                soonest = time;
                incoming = Some(pos);
            }
        }
        let mut danger = None;
        let mut closest = None;
        let body = self.body.upgrade()?;
        for entity in nearby(w, center, WATCH) {
            let pos = entity.bounding_box().center();
            if entity.as_projectile().is_some() {
                if let Some(time) = approaching(pos, entity.velocity(), center)
                    && time < soonest
                    && entity.projectile_owner().is_none_or(|a| a.id() != p.id())
                {
                    soonest = time;
                    incoming = Some(pos);
                }
            } else if barrage::hostile(entity.as_ref()) && visible(w, center, pos) {
                if entity
                    .as_mob()
                    .and_then(|m| m.target())
                    .is_some_and(|t| t.id() == p.id())
                {
                    danger.get_or_insert(pos);
                } else if center.distance(pos) < 8. {
                    closest.get_or_insert(pos);
                }
            }
        }
        if let Some(at) = incoming.filter(|&pos| visible(w, center, pos))
            && let Some(dir) = (at - center).try_normalize()
        {
            self.pool.lock().warning = Some((dir, now + REACTION));
        }
        let warning = self
            .pool
            .lock()
            .warning
            .filter(|(_, until)| now < *until)
            .map(|(dir, _)| dir);
        let recent = p
            .last_hurt_by_mob()
            .filter(|a| {
                a.is_alive()
                    && !a.is_removed()
                    && p.tick_count()
                        .saturating_sub(p.last_hurt_by_mob_timestamp())
                        < REACTION as i32
                    && a.id() != p.id()
                    && a.level().is_some_and(|l| Arc::ptr_eq(&l, w))
            })
            .map(|a| a.bounding_box().center());
        let dir = warning.or_else(|| {
            recent
                .or(danger)
                .or(closest)
                .and_then(|pos| (pos - center).try_normalize())
        })?;
        // A conventional projectile must actually pass within reach of the post.
        if self.spell.has(Interception) && lane(center, body.as_ref(), dir) {
            for e in nearby(w, body.bounding_box().center(), HALF_WIDTH) {
                if e.as_projectile().is_some()
                    && e.projectile_owner().is_none_or(|a| a.id() != p.id())
                    && approaching(e.position(), e.velocity(), center).is_some()
                    && visible(w, body.bounding_box().center(), e.position())
                {
                    let mut pool = self.pool.lock();
                    if pool.charges == 0 {
                        break;
                    }
                    pool.charges -= 1;
                    drop(pool);
                    self.spell.fx(w, "bounce", e.position(), dir, 1.);
                    e.set_removed(RemovalReason::Discarded);
                }
            }
        }
        Some(dir)
    }

    pub(super) fn ready(&self, p: &Player, body: &dyn Entity, dir: DVec3) -> bool {
        lane(p.bounding_box().center(), body, dir)
    }
    pub(super) fn station(&self, p: &Player, body: &dyn Entity, dir: DVec3, ground: bool) -> DVec3 {
        let flat = DVec3::new(dir.x, 0., dir.z)
            .try_normalize()
            .unwrap_or_else(|| forward(p));
        let mut at = p.position() + flat * POST;
        if !ground {
            let height = body.bounding_box().center().y - body.position().y;
            at.y = (p.bounding_box().center().y + dir.y * POST - height + 0.32).max(at.y + 0.1);
        }
        at
    }
}

pub(super) struct Rebound {
    pub owner: Arc<Player>,
    pub at: DVec3,
    pub factor: f32,
}

impl Wands {
    pub(crate) fn screen_physical(
        &self,
        victim: &dyn Entity,
        source: &DamageSource,
        damage: f32,
        now: u64,
    ) -> f32 {
        if source.bypasses_invulnerability()
            || source.damage_type == &vanilla_damage_types::THORNS
            || std::ptr::eq(source.damage_type, &vanilla_damage_types::MAGIC)
        {
            return damage;
        }
        let Some(attacker) = source.causing_entity() else {
            return damage;
        };
        let ranged = source.is(&vanilla_damage_type_tags::DamageTypeTag::IS_PROJECTILE);
        let ray = if ranged {
            source
                .direct_entity()
                .and_then(|e| (-e.velocity()).try_normalize())
        } else {
            None
        };
        let dir = ray.unwrap_or_else(|| {
            (attacker.bounding_box().center() - victim.bounding_box().center()).normalize_or_zero()
        });
        let (left, _) = self.screen(victim, attacker.as_ref(), dir, damage, ranged, None, now);
        if left > 0.
            && let Some(player) = victim.as_player()
        {
            let left = self.screen_panel(player, attacker.as_ref(), dir, left, now);
            if left > 0.
                && ranged
                && let Some(owner) = player.get_world().players.get_by_entity_id(player.id())
            {
                let end = player.bounding_box().center();
                let start = end + dir * attacker.bounding_box().center().distance(end);
                if let Some((_, at)) =
                    self.mirror_hit(std::slice::from_ref(&owner), start, end, now, None)
                    && let Some(factor) =
                        self.reflect_hit(&owner, attacker.as_ref(), at, None, None, now)
                {
                    hit(
                        &owner,
                        &player.get_world(),
                        attacker.as_ref(),
                        left * factor,
                    );
                    return 0.;
                }
            }
            return left;
        }
        left
    }

    pub(super) fn screen(
        &self,
        victim: &dyn Entity,
        attacker: &dyn Entity,
        dir: DVec3,
        damage: f32,
        ranged: bool,
        attack: Option<&super::Bolt>,
        now: u64,
    ) -> (f32, Option<Rebound>) {
        let owner = victim.base().familiar_owner.get().and_then(Weak::upgrade);
        let Some(p) = owner.as_deref().or_else(|| victim.as_player()) else {
            return (damage, None);
        };
        if p.id() == attacker.id() || damage <= 0. {
            return (damage, None);
        }
        let world = p.get_world();
        let center = p.bounding_box().center();
        for post in self.escorts.for_owner(p) {
            let Some(body) = post.body.upgrade() else {
                continue;
            };
            if !body.is_alive()
                || body.is_removed()
                || (owner.is_some() && victim.id() != body.id())
                || !body.level().is_some_and(|l| Arc::ptr_eq(&l, &world))
            {
                continue;
            }
            let pos = body.bounding_box().center();
            post.pool.lock().warning = Some((dir, now + REACTION));
            if !lane(center, body.as_ref(), dir)
                || !visible(&world, center, pos)
                || (owner.is_none()
                    && (attacker.bounding_box().center() - center).dot(dir)
                        < (pos - center).dot(dir))
            {
                continue;
            }
            let s = &post.spell;
            let hostile =
                barrage::hostile(attacker) || attacker.as_player().is_some_and(|a| opponents(p, a));
            let mut pool = post.pool.lock();
            if ranged && pool.charges > 0 {
                pool.charges -= 1;
                drop(pool);
                s.fx(&world, "bounce", pos, dir, 1.);
                return (0., None);
            }
            let edge = attack.map_or(0., |a| a.spell.edge(&s.elements)) as f32;
            let reduction = (s.stat(Fortification) as f32 / 100.).min(0.9);
            let channel = attack.and_then(|b| b.channel.as_deref());
            let continuation =
                channel.and_then(|c| c.mirrors.lock().get(&body.uuid()).map(|v| v.1));
            let eligible = ranged
                && hostile
                && attack.is_none_or(|b| matches!(b.reflection, super::Flight::Outbound));
            let reflection =
                if eligible && (continuation.is_some() || std::mem::take(&mut pool.mirror)) {
                    s.stat(Reflection) as f32 / 100.
                } else {
                    0.
                };
            if reflection > 0.
                && attack.is_some()
                && let Some(owner) = body.base().familiar_owner.get().and_then(Weak::upgrade)
            {
                drop(pool);
                let factor = continuation.unwrap_or(reflection * (1. - edge));
                if continuation.is_none() {
                    if let Some(c) = channel {
                        c.mirrors
                            .lock()
                            .insert(body.uuid(), (s.barrier_radius(), factor));
                    }
                    let cue = format!(
                        "{} {} {}",
                        s.visual_cue("mirror", pos, attacker.bounding_box().center() - pos, 1.),
                        body.id(),
                        s.guard_tier(Reflection)
                    );
                    for viewer in super::allies(&world, pos, super::FX_RADIUS) {
                        viewer.send_packet(super::message(&cue));
                    }
                }
                return (
                    0.,
                    Some(Rebound {
                        owner,
                        at: pos,
                        factor,
                    }),
                );
            }
            let counter = reflection + s.stat(Thorns) as f32 / 100.;
            let mut left = if reflection > 0. { 0. } else { damage };
            if pool.barrier > 0. || reduction > 0. {
                left *= (1. + edge) * (1. - reduction);
            }
            let used = pool.barrier.min(left);
            left -= used;
            pool.barrier -= used;
            let remaining = if used > 0. {
                pool.barrier / s.stat(Barrier) as f32
            } else {
                -1.
            };
            if owner.is_none() && pool.wind && p.get_health() - left <= p.get_max_health() * 0.25 {
                pool.wind = false;
                left = (left - p.get_max_health() * (s.stat(SecondWind) as f32 / 100.).min(1.))
                    .max(0.);
            }
            drop(pool);
            if used > 0. || reduction > 0. {
                let cue = format!(
                    "{} {} {} {} {remaining:.4} {reduction:.3} {:.3}",
                    s.visual_cue("guard", pos, dir, 1.),
                    body.id(),
                    s.guard_tier(Barrier),
                    s.guard_tier(Fortification),
                    used / damage
                );
                for viewer in super::allies(&world, pos, super::FX_RADIUS) {
                    viewer.send_packet(super::message(&cue));
                }
            }
            if counter > 0. && hostile {
                let cue = format!(
                    "{} {} {}",
                    s.visual_cue("reflect", pos, attacker.bounding_box().center() - pos, 1.),
                    body.id(),
                    s.guard_tier(Reflection)
                );
                for viewer in super::allies(&world, pos, super::FX_RADIUS) {
                    viewer.send_packet(super::message(&cue));
                }
                if let Some(caster) = body.base().familiar_owner.get().and_then(Weak::upgrade) {
                    hit(&caster, &world, attacker, damage * counter * (1. - edge));
                }
            }
            return (left, None);
        }
        (damage, None)
    }
}
