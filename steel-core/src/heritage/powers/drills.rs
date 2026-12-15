//! Timed Fighter techniques. Equipping and casting arms a window. Steel handles
//! the subsequent block, kill, crit or movement event on the world thread.
use super::{
    Arc, Cast, DVec3, Entity, Fighter, LivingEntity, Player, PowerBook, SECOND, World, allies,
    effect, nearby, push, shared::report,
};
use crate::{behavior::blocks::BellBlock, entity::mob_item_use};
use steel_registry::{vanilla_block_entity_types, vanilla_items};
use steel_utils::{BlockPos, ChunkPos};

const DISARM_TICKS: u64 = 4 * SECOND;
const RAID_STUN: u64 = 3 * SECOND;
const RATTLE_RADIUS: f64 = 12.;
const RALLY_RADIUS: f64 = 14.;
const RALLY_WINDOW: u64 = 5 * SECOND;
const CHARGE_TICKS: u64 = 14;
const CHARGE_SPEED: f64 = 0.9;
const MAX_RIDERS: usize = 2;
const PULL_RANGE: f64 = 12.;
const SIDE_STEP: f64 = 1.45;
const VAULT_RANGE: f64 = 2.6;
const GUARD_REACH: f64 = 8.;

#[derive(Default)]
pub(super) struct Drill {
    marked: Option<i32>,
    until: u64,
    direction: DVec3,
    active: bool,
    raised: bool,
}
fn flat(look: DVec3) -> DVec3 {
    (look * DVec3::new(1., 0., 1.)).normalize_or_zero()
}
fn owned(c: &Cast, p: &Player) -> bool {
    c.class == Fighter
        && c.owner.upgrade().is_some_and(|a| a.id() == p.id())
        && c.level
            .upgrade()
            .is_some_and(|w| Arc::ptr_eq(&w, &p.get_world()))
}
impl PowerBook {
    pub(crate) fn braced(&self, p: &Player) -> bool {
        p.is_crouching() && self.running.lock().iter().any(|c| c.id == 2 && owned(c, p))
    }
    pub(super) fn missed(&self, p: &Player) {
        if let Some(c) = self
            .running
            .lock()
            .iter_mut()
            .find(|c| c.id == 3 && owned(c, p))
        {
            c.drill.active = true;
        }
    }
    pub(crate) fn victory(&self, p: &Player) {
        if let Some(c) = self
            .running
            .lock()
            .iter_mut()
            .find(|c| c.id == 6 && owned(c, p))
        {
            c.drill.raised = p.is_blocking();
            c.drill.until = c.age + RALLY_WINDOW;
            report(p, "Rally · raise your shield within 5s");
        }
    }
    pub(super) fn riposte(&self, p: &Player, attacker: &dyn Entity) {
        if attacker.as_abstract_skeleton().is_none() {
            return;
        }
        if let Some(c) = self
            .running
            .lock()
            .iter_mut()
            .find(|c| c.id == 4 && owned(c, p))
        {
            c.drill.marked = Some(attacker.id());
            c.drill.until = c.age + DISARM_TICKS;
            c.duration = c.drill.until;
            report(p, "Riposte · skeleton disarmed for 4s");
        }
    }
    pub(crate) fn broken_guard(&self, p: &Player, at: DVec3) {
        if let Some(c) = self
            .running
            .lock()
            .iter_mut()
            .find(|c| c.id == 5 && owned(c, p))
        {
            c.end = at;
            c.drill.direction = flat(at - p.position());
            c.drill.active = true;
        }
    }
    pub(super) fn melee_drills(&self, p: &Player, target: &dyn Entity, critical: bool) {
        let mut running = self.running.lock();
        for c in running
            .iter_mut()
            .filter(|c| matches!(c.id, 1 | 9) && owned(c, p))
        {
            match c.id {
                1 if target.as_living_entity().is_some_and(|l| {
                    l.living_base()
                        .active_item_use()
                        .is_some_and(|u| *u.item() == *vanilla_items::BOW)
                }) =>
                {
                    c.drill.marked = Some(target.id());
                }
                9 if critical && !c.drill.active => {
                    c.end = target.position();
                    c.drill.active = true;
                }
                _ => {}
            }
        }
    }
}

fn ring_bells(p: &Player, w: &Arc<World>, at: DVec3) -> usize {
    let center = BlockPos::from(at);
    let mut count = 0;
    for x in (center.x() >> 4) - 1..=(center.x() >> 4) + 1 {
        for z in (center.z() >> 4) - 1..=(center.z() >> 4) + 1 {
            let Some(entities) = w.block_entities_in_chunk(ChunkPos::new(x, z)) else {
                continue;
            };
            for bell in entities {
                if bell.get_type() != &vanilla_block_entity_types::BELL {
                    continue;
                }
                let pos = bell.get_block_pos();
                if pos.get_center().distance_squared(at) <= RATTLE_RADIUS * RATTLE_RADIUS {
                    BellBlock::ring(Some(p), w, pos, p.direction_yaw());
                    count += 1;
                }
            }
        }
    }
    count
}

impl Cast {
    pub(super) fn drill(&mut self, p: &Arc<Player>, w: &Arc<World>, book: &PowerBook) {
        if self.age == 0 && self.id == 17 {
            if let Some(juggernaut) = book
                .running
                .lock()
                .iter_mut()
                .find(|c| c.id == 14 && owned(c, p))
            {
                self.motion.momentum = std::mem::take(&mut juggernaut.motion.momentum);
            }
        }
        if self.age == 0 {
            report(
                p,
                match self.id {
                    1 => "Pommel · strike a mob as it draws a bow",
                    2 => "Brace · crouch to resist knockback",
                    3 => "Footwork · miss a swing to dodge sideways",
                    4 => "Riposte · time a shield block against a skeleton",
                    5 => "Shatter · disable a shield with an axe",
                    6 => "Rally · kill a hostile mob, then raise a shield",
                    7 => "Vault · jump toward a nearby enemy",
                    9 => "Rattle · land a critical hit near bells or raiders",
                    10 => "Iron Grip · face a blocking opponent",
                    17 if self.motion.momentum > 0 => {
                        "Stampede · momentum ready · sprint to carry two enemies"
                    }
                    _ => "Stampede · land a charged hit, then sprint to carry two enemies",
                },
            );
        }
        let at = p.position();
        let dir = flat(p.look_angle());
        match self.id {
            1 | 4 => {
                if let Some(id) = self.drill.marked
                    && let Some(mob) = w.get_entity_by_id(id)
                    && let Some(l) = mob.as_living_entity()
                    && l.living_base()
                        .active_item_use()
                        .is_some_and(|u| *u.item() == *vanilla_items::BOW)
                {
                    mob_item_use::stop_using_item(l);
                    if self.id == 1 {
                        report(p, "Pommel · bow draw interrupted");
                        self.duration = self.age;
                    }
                }
            }
            3 if self.drill.active => {
                let side = DVec3::Y.cross(dir);
                let sign = if p.last_client_input().left_intent() < 0.0 {
                    -1.
                } else {
                    1.
                };
                push(p.as_ref(), side * sign * SIDE_STEP + DVec3::Y * 0.18);
                self.duration = self.age;
            }
            5 if self.drill.active => {
                let mut count = 0;
                for e in nearby(w, self.end, GUARD_REACH) {
                    let delta = e.position() - self.end;
                    if delta.dot(self.drill.direction) > 0.
                        && let Some(l) = e.as_living_entity()
                    {
                        effect(l, effect::GLOWING, 6 * SECOND as i32, 0);
                        effect(l, effect::WEAKNESS, 6 * SECOND as i32, 3);
                        count += 1;
                    }
                }
                report(p, &format!("Shatter · {count} exposed"));
                self.duration = self.age;
            }
            6 if self.drill.until > self.age => {
                let raised = p.is_blocking();
                if raised && !self.drill.raised {
                    for ally in allies(w, at, RALLY_RADIUS) {
                        effect(ally.as_ref(), effect::ABSORPTION, 10 * SECOND as i32, 1);
                        report(&ally, "Rally · four absorption hearts");
                    }
                    self.duration = self.age;
                }
                self.drill.raised = raised;
            }
            7 if p.last_client_input().jump() && !p.is_passenger() => {
                if let Some(enemy) = nearby(w, at, VAULT_RANGE).into_iter().find(|e| {
                    e.as_living_entity().is_some() && dir.dot(flat(e.position() - at)) > 0.65
                }) {
                    let direction = flat(enemy.position() - at);
                    push(p.as_ref(), direction * 0.7 + DVec3::Y * 0.9);
                    p.reset_fall_distance();
                    report(p, "Vault · over the enemy");
                    self.duration = self.age;
                }
            }
            9 if self.drill.active => {
                if self.drill.until == 0 {
                    let count = ring_bells(p, w, self.end);
                    self.seen = nearby(w, self.end, RATTLE_RADIUS)
                        .iter()
                        .filter(|e| e.as_raider().is_some())
                        .map(|e| e.id())
                        .collect();
                    self.duration = self.age + RAID_STUN;
                    self.drill.until = self.duration;
                    report(
                        p,
                        &format!(
                            "Rattle · {count} bells · {} raiders stunned",
                            self.seen.len()
                        ),
                    );
                }
                if self.age < self.duration {
                    w.entity_manager()
                        .stasis
                        .write()
                        .extend(self.seen.iter().copied());
                }
            }
            10 if self.age.is_multiple_of(2) => {
                let aligned = |pos: DVec3| dir.dot(flat(pos - at)) > 0.88;
                let pull = |target: &dyn Entity| {
                    push(target, flat(at - target.position()) * 1.4 + DVec3::Y * 0.25)
                };
                for e in nearby(w, at, PULL_RANGE) {
                    if aligned(e.position())
                        && e.as_living_entity().is_some_and(|l| l.is_blocking())
                    {
                        pull(e.as_ref());
                        self.duration = self.age;
                        return;
                    }
                }
                for other in allies(w, at, PULL_RANGE) {
                    if other.id() != p.id()
                        && aligned(other.position())
                        && other.is_blocking()
                        && !other.abilities.lock().invulnerable
                        && p.can_harm_player(&other)
                    {
                        pull(other.as_ref());
                        self.duration = self.age;
                        return;
                    }
                }
            }
            17 => self.stampede(p, w, at, dir),
            _ => {}
        }
    }
    fn stampede(&mut self, p: &Arc<Player>, w: &World, at: DVec3, dir: DVec3) {
        if !self.drill.active {
            if !p.is_sprinting()
                || !p.last_client_input().forward()
                || p.is_passenger()
                || dir == DVec3::ZERO
            {
                return;
            }
            self.drill.direction = dir;
            self.drill.active = true;
            self.duration = self.age + CHARGE_TICKS;
        }
        let dir = self.drill.direction;
        let step = dir * CHARGE_SPEED;
        let capacity = if self.motion.momentum == 0 {
            1
        } else {
            MAX_RIDERS
        };
        let finish = self.age >= self.duration || !p.is_free(step);
        if !finish {
            push(p.as_ref(), step);
            if self.seen.len() < capacity {
                for e in nearby(w, at + dir * 1.5, 1.9) {
                    if e.as_living_entity().is_some()
                        && !e.is_passenger()
                        && !e.is_vehicle()
                        && !self.seen.contains(&e.id())
                        && (e.position() - at).dot(dir) > 0.
                    {
                        self.seen.push(e.id());
                        if self.seen.len() == capacity {
                            break;
                        }
                    }
                }
            }
        }
        for (index, id) in self.seen.iter().enumerate() {
            if let Some(e) = w.get_entity_by_id(*id)
                && e.position().distance_squared(at) < 36.
            {
                let side = if index == 0 { -0.65 } else { 0.65 };
                let dest = at + dir * 1.65 + dir.cross(DVec3::Y) * side;
                let velocity = if finish {
                    dir * 1.6 + DVec3::Y * 0.65
                } else {
                    let alignment = dest - e.position();
                    if alignment.length_squared() < 4.
                        && e.is_free(alignment)
                        && e.try_set_position(dest).is_ok()
                    {
                        step
                    } else {
                        step + alignment.clamp_length_max(0.75) + DVec3::Y * 0.1
                    }
                };
                push(e.as_ref(), velocity);
            }
        }
        if finish {
            report(p, &format!("Stampede · {} carried", self.seen.len()));
            self.duration = self.age;
        }
    }
}
