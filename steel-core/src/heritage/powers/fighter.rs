//! Fighter impacts are tied to movement and damage observed on the server.
use super::{
    Arc, Cast, DVec3, Entity, Player, PowerBook, SECOND, Weak, World, allies, hit, message, nearby,
    push, shared::report,
};
use std::{mem, sync::atomic::Ordering};
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_utils::{BlockPos, WorldAabb};

const MAX_SLAMS: u8 = 5;
const WAVE_SPEED: u64 = 4;
const TITAN_RECOVERY: u64 = 2 * SECOND;

#[derive(Default)]
pub(super) struct Motion {
    airborne: bool,
    slams: u8,
    last_launch: u64,
    peak: f64,
    was_crouching: bool,
    rings: u64,
    landing_tick: u64,
    drop_distance: Option<f64>,
    pub(super) momentum: u8,
    launched: Option<(i32, u64, DVec3)>,
    next_stomp: u64,
    crossing: Option<super::titan::Crossing>,
}

impl Motion {
    fn landed(&mut self, grounded: bool, height: f64) -> bool {
        if !grounded {
            self.airborne = true;
            self.peak = self.peak.max(height);
            return false;
        }
        mem::take(&mut self.airborne)
    }
    const fn chain(&mut self, held: bool) -> bool {
        self.slams += 1;
        held && self.slams < MAX_SLAMS
    }
}

/// A shield burst outlives its protection. An entity can be hit only once,
/// even if it moves along with the leading edge.
pub(super) struct Wave {
    owner: Weak<Player>,
    world: Weak<World>,
    at: DVec3,
    radius: u64,
    maximum: u64,
    force: f32,
    seen: Vec<i32>,
}
fn radius_at(ticks: u64, maximum: u64) -> u64 {
    (ticks * WAVE_SPEED).min(maximum)
}
fn impact(p: &Player, w: &World, at: DVec3, skill: u8, radius: u64, stage: u8) {
    let msg = format!(
        "impact {} {skill} {:.2} {:.2} {:.2} {radius} {stage}",
        p.id(),
        at.x,
        at.y,
        at.z
    );
    for viewer in allies(w, at, 128.) {
        viewer.send_packet(message(&msg));
    }
}
impl PowerBook {
    pub(super) fn advance_waves(&self) {
        let mut waves = mem::take(&mut *self.waves.lock());
        waves.retain_mut(|wave| {
            let (Some(owner), Some(world)) = (wave.owner.upgrade(), wave.world.upgrade()) else {
                return false;
            };
            if !owner.has_joined_world()
                || !Arc::ptr_eq(&owner.get_world(), &world)
                || !Entity::is_alive(owner.as_ref())
                || owner.is_spectator()
            {
                return false;
            }
            let previous = wave.radius;
            wave.radius = radius_at(previous / WAVE_SPEED + 1, wave.maximum);
            let current = wave.radius as f64;
            let size = current * 2.;
            let box_area = WorldAabb::of_size(wave.at, size, size, size);
            let targets = world.get_entities_in_aabb_matching(&box_area, |entity| {
                let distance = entity.position().distance(wave.at);
                (entity.is_enemy() || entity.is_monster())
                    && entity.is_alive()
                    && !entity.base().temporary_summon.load(Ordering::Relaxed)
                    && distance <= current
                    && (previous == 0 || distance > previous as f64)
            });
            for target in targets {
                if wave.seen.contains(&target.id()) {
                    continue;
                }
                wave.seen.push(target.id());
                hit(&owner, &world, target.as_ref(), wave.force);
                push(
                    target.as_ref(),
                    (target.position() - wave.at).normalize_or_zero() * 2. + DVec3::Y,
                );
            }
            wave.radius < wave.maximum
        });
        if !waves.is_empty() {
            self.waves.lock().extend(waves);
        }
    }
}

impl Cast {
    pub(super) fn fighter_final(
        &mut self,
        p: &Arc<Player>,
        w: &Arc<World>,
        book: &PowerBook,
        now: u64,
    ) {
        let at = p.position();
        let crouched = p.is_crouching();
        let pressed = crouched && !self.motion.was_crouching;
        self.motion.was_crouching = crouched;
        match self.id {
            23 | 25 => {
                let crown = self.id == 25;
                if self.age >= self.duration || (crown && pressed && self.age > 0) {
                    let maximum = if crown { 100 } else { 24 };
                    let stored = *self.power.lock();
                    impact(p, w, at, self.id, maximum, 1);
                    book.waves.lock().push(Wave {
                        owner: Weak::clone(&self.owner),
                        world: Weak::clone(&self.level),
                        at,
                        radius: 0,
                        maximum,
                        force: stored + 8.,
                        seen: Vec::new(),
                    });
                    report(
                        p,
                        &format!("Shockwave · {:.1} damage · {maximum} blocks", stored + 8.),
                    );
                    self.duration = self.age;
                    return;
                }
                if self.age.is_multiple_of(5) {
                    for ally in allies(w, at, 24.) {
                        book.ward(&ally, self, now + 6);
                    }
                    {
                        let amount = *self.power.lock();
                        let hint = if crown {
                            "Crouch to release"
                        } else {
                            "Walking Fortress"
                        };
                        report(p, &format!("{hint} · {amount:.1} damage stored"));
                    }
                }
            }
            24 => {
                p.reset_fall_distance();
                if self.age == 0 {
                    self.motion.peak = at.y;
                    // At normal gravity and air drag this peaks 32 blocks above takeoff.
                    push(p.as_ref(), DVec3::Y * 2.635);
                    report(p, "Hold crouch on landing to chain up to five slams.");
                    return;
                }
                if self.motion.landed(p.on_ground(), at.y) {
                    let again = self.motion.chain(crouched);
                    let n = self.motion.slams;
                    impact(p, w, at, 24, 20, n);
                    Self::launch(p, w, 20., 12. + 2. * f32::from(n), 1.6);
                    report(
                        p,
                        &format!(
                            "Slam {n}/{MAX_SLAMS} · {:.1} blocks fallen",
                            (self.motion.peak - at.y).max(0.)
                        ),
                    );
                    if again {
                        self.motion.last_launch = self.age;
                        self.motion.peak = at.y;
                        push(p.as_ref(), DVec3::Y * 1.2);
                    } else {
                        self.duration = self.age;
                    }
                } else if self.motion.airborne {
                    let elapsed = self.age - self.motion.last_launch;
                    if elapsed == if self.motion.slams == 0 { 27 } else { 15 } {
                        push(p.as_ref(), -DVec3::Y * 2.4);
                    }
                }
            }
            26 => {
                if self.motion.crossing.is_none()
                    && self.age.is_multiple_of(4)
                    && p.last_client_input().forward()
                    && self.age < self.duration
                {
                    self.motion.crossing = super::titan::Crossing::start(p, w);
                }
                if let Some(route) = &mut self.motion.crossing {
                    if !route.advance(p, w) {
                        self.motion.crossing = None;
                        impact(p, w, p.position(), 26, 6, 0);
                    }
                    return;
                }
                if pressed && self.age >= self.motion.next_stomp && p.on_ground() {
                    self.motion.next_stomp = self.age + TITAN_RECOVERY;
                    impact(p, w, at, 26, 48, 1);
                    Self::launch(p, w, 48., 18., 2.6);
                    p.send_packet(message(&format!("stomp {TITAN_RECOVERY}")));
                }
            }
            _ => {}
        }
    }
    fn launch(p: &Arc<Player>, w: &World, radius: f64, damage: f32, up: f64) {
        // An impact is a single wave. Include every living hostile in range,
        // even in crowds larger than the per-tick targeting limit.
        let center = p.position();
        let width = radius * 2.;
        for target in
            w.get_entities_in_aabb_matching(&WorldAabb::of_size(center, width, width, width), |e| {
                (e.is_enemy() || e.is_monster())
                    && e.as_living_entity().is_some()
                    && e.is_alive()
                    && !e.base().temporary_summon.load(Ordering::Relaxed)
                    && e.position().distance_squared(center) <= radius * radius
            })
        {
            let radial = (target.position() - p.position()) * DVec3::new(1., 0., 1.);
            hit(p, w, target.as_ref(), damage);
            push(target.as_ref(), radial.normalize_or_zero() + DVec3::Y * up);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn landing_is_an_edge_and_chain_stops_at_five() {
        let mut motion = Motion::default();
        for index in 1..=5 {
            assert!(!motion.landed(true, 91.));
            assert!(!motion.landed(false, 92.));
            assert!(!motion.landed(false, 100.));
            assert!(motion.landed(true, 91.));
            assert_eq!(motion.chain(true), index < 5);
        }
        assert!(!Motion::default().chain(false));
    }
    #[test]
    fn worldshield_reaches_one_hundred_on_tick_twenty_five() {
        assert_eq!(radius_at(1, 100), 4);
        assert_eq!(radius_at(24, 100), 96);
        assert_eq!(radius_at(25, 100), 100);
        assert_eq!(radius_at(26, 100), 100);
        assert_eq!(radius_at(6, 24), 24);
    }
}

const MAX_RINGS: u64 = 32;
const CRATER_RANGE: f64 = 24.;
const MAX_CLIFF: i32 = 16;
const HIT_TOLERANCE: f64 = 1.5;

fn rings(drop: f64) -> u64 {
    // Steel accumulates individual movement deltas at f32 precision.
    // Round the sum to that precision before discarding partial blocks.
    ((drop as f32).floor() as u64).min(MAX_RINGS)
}

// A descending ray follows stairs and cliff faces, stopping at any uphill
// obstruction or unloaded column. No terrain changes or forced chunk loads.
fn downhill(w: &World, from: DVec3, to: DVec3) -> bool {
    let delta = (to - from) * DVec3::new(1., 0., 1.);
    let length = delta.length().ceil().max(1.) as i32;
    let mut y = from.y;
    for i in 1..=length {
        let next = from + delta * (f64::from(i) / f64::from(length));
        let top = BlockPos::containing(next.x, y, next.z);
        if !w.is_loaded(top) || !w.get_block_state(top).is_air() {
            return false;
        }
        let Some(floor) = (1..=MAX_CLIFF + 1)
            .map(|d| top.below_n(d))
            .find(|pos| !w.get_block_state(*pos).is_air())
        else {
            return false;
        };
        y = f64::from(floor.y() + 1);
    }
    (to.y - y).abs() <= HIT_TOLERANCE
}
impl PowerBook {
    pub(crate) fn slam_landing(&self, p: &Player, distance: f64) -> bool {
        if !distance.is_finite() || rings(distance) == 0 {
            return false;
        }
        let mut absorbed = false;
        for cast in self.running.lock().iter_mut() {
            if cast.class == super::Fighter
                && matches!(cast.id, 18 | 21 | 22)
                && cast.motion.rings == 0
                && cast.motion.drop_distance.is_none()
                && cast
                    .owner
                    .upgrade()
                    .is_some_and(|owner| owner.id() == p.id())
                && cast
                    .level
                    .upgrade()
                    .is_some_and(|world| Arc::ptr_eq(&world, &p.get_world()))
            {
                cast.motion.drop_distance = Some(distance);
                absorbed = true;
            }
        }
        absorbed
    }
}
impl Cast {
    pub(super) fn landing_slam(&mut self, p: &Arc<Player>, w: &World) {
        let at = p.position();
        if self.motion.rings == 0 {
            if self.age == 0 {
                self.motion.peak = at.y + p.fall_distance();
                report(p, "Slam armed · land after falling at least one block");
            }
            // Creative flight and some landing blocks skip the damage callback.
            // Keep an observed peak for these drops only.
            let measured = self.motion.drop_distance.take();
            if measured.is_none() && !self.motion.landed(p.on_ground(), at.y) {
                self.motion.peak = self.motion.peak.max(at.y + p.fall_distance());
                return;
            }
            let count = rings(measured.unwrap_or(self.motion.peak - at.y));
            self.motion.peak = at.y;
            if count == 0 {
                return;
            }
            self.motion.rings = count;
            self.motion.landing_tick = self.age;
            self.duration = self.age + count;
            self.end = at;
            impact(p, w, at, self.id, count, 1);
            report(p, &format!("Landing · {count} spike rings"));
            if self.id == 22 {
                for e in nearby(w, at, CRATER_RANGE) {
                    if e.as_living_entity().is_some() {
                        push(
                            e.as_ref(),
                            (at - e.position()).clamp_length_max(2.) + DVec3::Y * 0.28,
                        );
                    }
                }
            }
        }
        let radius = (self.age - self.motion.landing_tick + 1).min(self.motion.rings) as f64;
        let scan = if self.id == 21 {
            radius.hypot(f64::from(MAX_CLIFF))
        } else {
            radius + HIT_TOLERANCE
        };
        for e in nearby(w, self.end, scan) {
            if e.as_living_entity().is_none() || self.seen.contains(&e.id()) {
                continue;
            }
            let offset = e.position() - self.end;
            let horizontal = offset * DVec3::new(1., 0., 1.);
            if horizontal.length() > radius
                || if self.id == 21 {
                    !downhill(w, self.end, e.position())
                } else {
                    offset.y.abs() > HIT_TOLERANCE
                }
            {
                continue;
            }
            self.seen.push(e.id());
            hit(p, w, e.as_ref(), 6. + self.motion.rings as f32);
            let impulse = if self.id == 22 { -0.45 } else { 1. };
            push(
                e.as_ref(),
                horizontal.normalize_or_zero() * impulse + DVec3::Y * 0.9,
            );
        }
    }
}
#[cfg(test)]
#[test]
fn slam_counts_only_whole_blocks_and_bounds_long_drops() {
    assert_eq!(rings(-2.), 0);
    assert_eq!(rings(0.99), 0);
    assert_eq!(rings(12.5), 12);
    assert_eq!(rings(16.999_999_9), 17);
    assert_eq!(rings(320.), MAX_RINGS);
}

const MOMENTUM_HITS: u8 = 3;
const BOWLING_TICKS: u64 = 12;
const BOWLING_SPEED: f64 = 1.55;
type Counter = (Arc<super::SyncMutex<f32>>, f32);

impl PowerBook {
    pub(crate) fn counterbeat(
        &self,
        p: &Player,
        blocked: f32,
        elapsed: i32,
        attacker: Option<&dyn Entity>,
    ) {
        if blocked.is_finite()
            && blocked > 0.
            && let Some(enemy) = attacker
        {
            self.shield_impact(p, enemy);
        }
        const PARRY_WINDOW_TICKS: i32 = 8;
        if !(0..PARRY_WINDOW_TICKS).contains(&elapsed) || !blocked.is_finite() || blocked <= 0. {
            return;
        }
        if let Some(e) = attacker {
            self.riposte(p, e);
        }
        let running = self.running.lock();
        if let Some(cast) = running.iter().find(|c| {
            c.class == super::Fighter
                && c.id == 0
                && c.owner.upgrade().is_some_and(|owner| owner.id() == p.id())
                && c.level
                    .upgrade()
                    .is_some_and(|w| Arc::ptr_eq(&w, &p.get_world()))
        }) {
            let mut amount = cast.power.lock();
            if *amount == 0. {
                *amount = blocked;
                drop(amount);
                report(p, &format!("Counterbeat · {blocked:.1} damage banked"));
            }
        }
    }

    pub(crate) fn melee_counter(&self, p: &Player) -> Option<Counter> {
        self.running
            .lock()
            .iter()
            .filter(|cast| {
                cast.class == super::Fighter
                    && matches!(cast.id, 0 | 13 | 19)
                    && cast
                        .owner
                        .upgrade()
                        .is_some_and(|owner| owner.id() == p.id())
                    && cast
                        .level
                        .upgrade()
                        .is_some_and(|w| Arc::ptr_eq(&w, &p.get_world()))
            })
            .find_map(|cast| {
                let amount = *cast.power.lock();
                (amount > 0.).then(|| (Arc::clone(&cast.power), amount))
            })
    }
    pub(crate) fn fighter_strike(
        &self,
        p: &Player,
        target: &dyn Entity,
        charged: bool,
        critical: bool,
        counter: Option<Counter>,
    ) {
        if let Some((power, amount)) = counter {
            let mut stored = power.lock();
            *stored = (*stored - amount).max(0.);
            drop(stored);
            report(p, &format!("Counter · +{amount:.0} damage"));
        }
        self.melee_drills(p, target, critical);
        if !charged {
            return;
        }
        let mut running = self.running.lock();
        if let Some(charge) = running.iter_mut().find(|c| {
            c.class == super::Fighter
                && c.id == 17
                && c.owner.upgrade().is_some_and(|a| a.id() == p.id())
                && c.level
                    .upgrade()
                    .is_some_and(|w| Arc::ptr_eq(&w, &p.get_world()))
        }) {
            charge.motion.momentum = (charge.motion.momentum + 1).min(MOMENTUM_HITS);
            report(p, "Momentum · sprint to carry two enemies");
        }
        let Some(cast) = running.iter_mut().find(|c| {
            c.class == super::Fighter
                && c.id == 14
                && c.owner.upgrade().is_some_and(|owner| owner.id() == p.id())
                && c.level
                    .upgrade()
                    .is_some_and(|w| Arc::ptr_eq(&w, &p.get_world()))
        }) else {
            return;
        };
        if cast.motion.launched.is_some() {
            return;
        }
        cast.motion.momentum = (cast.motion.momentum + 1).min(MOMENTUM_HITS);
        if cast.motion.momentum < MOMENTUM_HITS || !target.is_alive() {
            report(
                p,
                &format!("Momentum · {}/{MOMENTUM_HITS}", cast.motion.momentum),
            );
            return;
        }
        let direction =
            ((target.position() - p.position()) * DVec3::new(1., 0., 1.)).normalize_or_zero();
        cast.motion.launched = Some((target.id(), cast.age, direction));
        cast.motion.momentum = 0;
        cast.seen.clear();
        report(p, "Juggernaut · crowd charge");
    }
}
impl Cast {
    pub(super) fn juggernaut(&mut self, p: &Arc<Player>, w: &World) {
        if self.age == 0 {
            report(p, "Juggernaut · land three fully charged hits");
        }
        let Some((id, start, dir)) = self.motion.launched else {
            return;
        };
        let Some(mob) = w.get_entity_by_id(id).filter(|e| e.is_alive()) else {
            self.motion.launched = None;
            return;
        };
        if self.age > start + BOWLING_TICKS || mob.horizontal_collision() {
            self.motion.launched = None;
            return;
        }
        let at = mob.position();
        if self.age == start + 1 {
            w.play_block_sound(
                &steel_registry::sound_events::BLOCK_ANVIL_LAND,
                BlockPos::from(at),
                1.,
                1.4,
                None,
            );
        }
        push(
            mob.as_ref(),
            dir * BOWLING_SPEED + DVec3::Y * if self.age == start + 1 { 0.3 } else { 0.03 },
        );
        for other in nearby(w, at + dir * (BOWLING_SPEED * 0.5), 1.75) {
            if other.id() == id
                || other.as_living_entity().is_none()
                || self.seen.contains(&other.id())
            {
                continue;
            }
            self.seen.push(other.id());
            let offset = other.position() - at;
            let side = dir.cross(DVec3::Y);
            hit(p, w, other.as_ref(), 10.);
            push(
                other.as_ref(),
                dir * 0.8 + side * offset.dot(side).signum() + DVec3::Y * 0.8,
            );
        }
    }
}
