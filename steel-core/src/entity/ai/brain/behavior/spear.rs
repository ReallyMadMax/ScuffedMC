//! Vanilla `SpearApproach`, `SpearAttack` and `SpearRetreat`: the brain version of a
//! spear charge.

use std::sync::Arc;

use steel_registry::data_components::components::KineticWeapon;
use steel_registry::data_components::vanilla_components::KINETIC_WEAPON;
use steel_utils::types::InteractionHand;

use super::{Behavior, BehaviorContext, BehaviorHooks, EntityTracker};
use crate::entity::ai::brain::memory::{self, LivingEntityHandle, MemoryStatus, SpearStatus};
use crate::entity::ai::goal::random_pos::land_random_pos_away_between;
use crate::entity::{Mob, PathfinderMob, mob_item_use};
use crate::inventory::equipment::EquipmentSlot;

/// Vanilla `SpearAttack.MIN_REPOSITION_DISTANCE` and `MAX_REPOSITION_DISTANCE`.
const MIN_REPOSITION_DISTANCE: f64 = 6.0;
const MAX_REPOSITION_DISTANCE: f64 = 7.0;
/// Vanilla `SpearRetreat.MIN_COOLDOWN_DISTANCE` and `MAX_COOLDOWN_DISTANCE`.
const MIN_COOLDOWN_DISTANCE: f64 = 9.0;
const MAX_COOLDOWN_DISTANCE: f64 = 11.0;
/// Vanilla `Math.max(1.0, ...)` keeps a retreat at least a block long.
const MIN_COOLDOWN_RETREAT: f64 = 1.0;
/// Vanilla `SpearRetreat.MAX_FLEEING_TIME`.
const MAX_FLEEING_TIME: i32 = 100;
const AWAY_POS_VERTICAL_DIST: i32 = 7;
/// Riding mobs keep this much more distance, for the mount's size.
const MOUNTED_EXTRA_DISTANCE: f64 = 2.0;

fn target<E: Mob>(body: &E) -> Option<LivingEntityHandle> {
    body.living_base()
        .brain()
        .get_memory(&memory::ATTACK_TARGET)
}

/// Vanilla `ableToAttack`: a target and a kinetic weapon in hand.
fn able_to_attack<E: Mob>(body: &E) -> bool {
    target(body).is_some()
        && body
            .equipment_in_slot(EquipmentSlot::MainHand)
            .get(KINETIC_WEAPON)
            .is_some()
}

fn is_using_item<E: Mob>(body: &E) -> bool {
    body.living_base().active_item_use().is_some()
}

/// The root vehicle's charge speed, or one.
fn mount_speed_modifier<E: Mob>(body: &E) -> f64 {
    f64::from(
        body.root_vehicle()
            .and_then(|root| root.as_mob().map(Mob::charge_speed_modifier))
            .unwrap_or(1.0),
    )
}

fn mount_distance<E: Mob>(body: &E) -> f64 {
    if body.is_passenger() {
        MOUNTED_EXTRA_DISTANCE
    } else {
        0.0
    }
}

fn look_at_target<E: Mob>(body: &E, target: &LivingEntityHandle) {
    body.living_base().brain().set_memory(
        &memory::LOOK_TARGET,
        EntityTracker::new(Arc::clone(target.entity()), true).into(),
    );
}

/// Vanilla `SpearApproach`: walks into charging range.
pub struct SpearApproach {
    speed_modifier_when_repositioning: f64,
    approach_distance_sq: f64,
}

impl SpearApproach {
    /// Closes in at `speed_modifier_when_repositioning` until within `approach_distance`.
    #[must_use]
    pub fn create(
        speed_modifier_when_repositioning: f64,
        approach_distance: f32,
    ) -> Behavior<Self> {
        Behavior::new(
            vec![(memory::SPEAR_STATUS.key(), MemoryStatus::ValueAbsent)],
            Self {
                speed_modifier_when_repositioning,
                approach_distance_sq: f64::from(approach_distance * approach_distance),
            },
        )
    }
}

impl<E: PathfinderMob> BehaviorHooks<E> for SpearApproach {
    fn check_extra_start_conditions(&mut self, ctx: &BehaviorContext<'_, E>) -> bool {
        able_to_attack(ctx.body) && !is_using_item(ctx.body)
    }

    fn start(&mut self, ctx: &BehaviorContext<'_, E>) {
        ctx.body.set_aggressive(true);
        ctx.brain()
            .set_memory(&memory::SPEAR_STATUS, SpearStatus::Approach);
    }

    fn can_still_use(&mut self, ctx: &BehaviorContext<'_, E>) -> bool {
        able_to_attack(ctx.body)
            && target(ctx.body).is_some_and(|target| {
                target
                    .entity()
                    .position()
                    .distance_squared(ctx.body.position())
                    > self.approach_distance_sq
            })
    }

    fn tick(&mut self, ctx: &BehaviorContext<'_, E>) {
        let Some(target) = target(ctx.body) else {
            return;
        };
        look_at_target(ctx.body, &target);
        ctx.body.move_to_pos(
            target.entity().position(),
            mount_speed_modifier(ctx.body) * self.speed_modifier_when_repositioning,
        );
    }

    fn stop(&mut self, ctx: &BehaviorContext<'_, E>) {
        ctx.body.mob_base().navigation().lock().stop();
        ctx.brain()
            .set_memory(&memory::SPEAR_STATUS, SpearStatus::Charging);
    }

    fn timed_out(&self, _end_timestamp: i64, _timestamp: i64) -> bool {
        false
    }
}

/// Vanilla `SpearAttack`: charges with the spear raised, repositioning between passes.
pub struct SpearAttack {
    speed_modifier_when_charging: f64,
    speed_modifier_when_repositioning: f64,
    target_in_range_radius_sq: f64,
}

impl SpearAttack {
    /// Charges at `speed_modifier_when_charging` until within `target_in_range_radius`.
    #[must_use]
    pub fn create(
        speed_modifier_when_charging: f64,
        speed_modifier_when_repositioning: f64,
        target_in_range_radius: f32,
    ) -> Behavior<Self> {
        Behavior::new(
            vec![(memory::SPEAR_STATUS.key(), MemoryStatus::ValuePresent)],
            Self {
                speed_modifier_when_charging,
                speed_modifier_when_repositioning,
                target_in_range_radius_sq: f64::from(
                    target_in_range_radius * target_in_range_radius,
                ),
            },
        )
    }

    fn kinetic_weapon_use_duration<E: Mob>(body: &E) -> i32 {
        body.equipment_in_slot(EquipmentSlot::MainHand)
            .get(KINETIC_WEAPON)
            .map_or(0, KineticWeapon::compute_damage_use_duration)
    }
}

impl<E: PathfinderMob> BehaviorHooks<E> for SpearAttack {
    fn check_extra_start_conditions(&mut self, ctx: &BehaviorContext<'_, E>) -> bool {
        ctx.brain()
            .get_memory(&memory::SPEAR_STATUS)
            .unwrap_or(SpearStatus::Approach)
            == SpearStatus::Charging
            && able_to_attack(ctx.body)
            && !is_using_item(ctx.body)
    }

    fn start(&mut self, ctx: &BehaviorContext<'_, E>) {
        let brain = ctx.brain();
        ctx.body.set_aggressive(true);
        brain.set_memory(
            &memory::SPEAR_ENGAGE_TIME,
            Self::kinetic_weapon_use_duration(ctx.body),
        );
        brain.erase_memory(&memory::SPEAR_CHARGE_POSITION);
        mob_item_use::start_using_item(ctx.body, InteractionHand::MainHand);
    }

    fn can_still_use(&mut self, ctx: &BehaviorContext<'_, E>) -> bool {
        ctx.brain()
            .get_memory(&memory::SPEAR_ENGAGE_TIME)
            .unwrap_or(0)
            > 0
            && able_to_attack(ctx.body)
    }

    fn tick(&mut self, ctx: &BehaviorContext<'_, E>) {
        let body = ctx.body;
        let Some(target) = target(body) else {
            return;
        };
        let brain = ctx.brain();
        let target_position = target.entity().position();
        let target_dist_sqr = target_position.distance_squared(body.position());
        let speed_modifier = mount_speed_modifier(body);
        let mount_distance = mount_distance(body);
        look_at_target(body, &target);
        let engage_time = brain.get_memory(&memory::SPEAR_ENGAGE_TIME).unwrap_or(0);
        brain.set_memory(&memory::SPEAR_ENGAGE_TIME, engage_time - 1);
        if let Some(away) = brain.get_memory(&memory::SPEAR_CHARGE_POSITION) {
            body.move_to_pos(
                away,
                speed_modifier * self.speed_modifier_when_repositioning,
            );
            if body.mob_base().navigation().lock().is_done() {
                brain.erase_memory(&memory::SPEAR_CHARGE_POSITION);
            }
        } else {
            body.move_to_pos(
                target_position,
                speed_modifier * self.speed_modifier_when_charging,
            );
            if target_dist_sqr < self.target_in_range_radius_sq
                || body.mob_base().navigation().lock().is_done()
            {
                let distance = target_dist_sqr.sqrt();
                let away = land_random_pos_away_between(
                    body,
                    MIN_REPOSITION_DISTANCE + mount_distance - distance,
                    MAX_REPOSITION_DISTANCE + mount_distance - distance,
                    AWAY_POS_VERTICAL_DIST,
                    target_position,
                );
                brain.set_memory_or_erase(&memory::SPEAR_CHARGE_POSITION, away);
            }
        }
    }

    fn stop(&mut self, ctx: &BehaviorContext<'_, E>) {
        let brain = ctx.brain();
        ctx.body.mob_base().navigation().lock().stop();
        mob_item_use::stop_using_item(ctx.body);
        brain.erase_memory(&memory::SPEAR_CHARGE_POSITION);
        brain.erase_memory(&memory::SPEAR_ENGAGE_TIME);
        brain.set_memory(&memory::SPEAR_STATUS, SpearStatus::Retreat);
    }

    fn timed_out(&self, _end_timestamp: i64, _timestamp: i64) -> bool {
        false
    }
}

/// Vanilla `SpearRetreat`: backs off after a charge.
pub struct SpearRetreat {
    speed_modifier_when_repositioning: f64,
}

impl SpearRetreat {
    /// Backs off at `speed_modifier_when_repositioning`.
    #[must_use]
    pub fn create(speed_modifier_when_repositioning: f64) -> Behavior<Self> {
        Behavior::with_duration(
            vec![(memory::SPEAR_STATUS.key(), MemoryStatus::ValuePresent)],
            MAX_FLEEING_TIME,
            Self {
                speed_modifier_when_repositioning,
            },
        )
    }
}

impl<E: PathfinderMob> BehaviorHooks<E> for SpearRetreat {
    fn check_extra_start_conditions(&mut self, ctx: &BehaviorContext<'_, E>) -> bool {
        let body = ctx.body;
        if !able_to_attack(body) || is_using_item(body) {
            return false;
        }
        let brain = ctx.brain();
        if brain
            .get_memory(&memory::SPEAR_STATUS)
            .unwrap_or(SpearStatus::Approach)
            != SpearStatus::Retreat
        {
            return false;
        }
        let Some(target) = target(body) else {
            return false;
        };
        let target_position = target.entity().position();
        let distance = target_position.distance(body.position());
        let mount_distance = mount_distance(body);
        let Some(away) = land_random_pos_away_between(
            body,
            (MIN_COOLDOWN_DISTANCE + mount_distance - distance).max(0.0),
            (MAX_COOLDOWN_DISTANCE + mount_distance - distance).max(MIN_COOLDOWN_RETREAT),
            AWAY_POS_VERTICAL_DIST,
            target_position,
        ) else {
            return false;
        };
        brain.set_memory(&memory::SPEAR_FLEEING_POSITION, away);
        true
    }

    fn start(&mut self, ctx: &BehaviorContext<'_, E>) {
        ctx.body.set_aggressive(true);
        ctx.brain().set_memory(&memory::SPEAR_FLEEING_TIME, 0);
    }

    fn can_still_use(&mut self, ctx: &BehaviorContext<'_, E>) -> bool {
        let brain = ctx.brain();
        brain
            .get_memory(&memory::SPEAR_FLEEING_TIME)
            .unwrap_or(MAX_FLEEING_TIME)
            < MAX_FLEEING_TIME
            && brain.has_memory_value(&memory::SPEAR_FLEEING_POSITION)
            && !ctx.body.mob_base().navigation().lock().is_done()
            && able_to_attack(ctx.body)
    }

    fn tick(&mut self, ctx: &BehaviorContext<'_, E>) {
        let body = ctx.body;
        let Some(target) = target(body) else {
            return;
        };
        let brain = ctx.brain();
        look_at_target(body, &target);
        let fleeing_time = brain.get_memory(&memory::SPEAR_FLEEING_TIME).unwrap_or(0);
        brain.set_memory(&memory::SPEAR_FLEEING_TIME, fleeing_time + 1);
        if let Some(flee) = brain.get_memory(&memory::SPEAR_FLEEING_POSITION) {
            body.move_to_pos(
                flee,
                mount_speed_modifier(body) * self.speed_modifier_when_repositioning,
            );
        }
    }

    fn stop(&mut self, ctx: &BehaviorContext<'_, E>) {
        let brain = ctx.brain();
        ctx.body.mob_base().navigation().lock().stop();
        ctx.body.set_aggressive(false);
        mob_item_use::stop_using_item(ctx.body);
        brain.erase_memory(&memory::SPEAR_FLEEING_TIME);
        brain.erase_memory(&memory::SPEAR_FLEEING_POSITION);
        brain.erase_memory(&memory::SPEAR_STATUS);
    }
}
