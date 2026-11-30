//! Vanilla `SetRaidStatus`, `ResetRaidStatus` and `CelebrateVillagersSurvivedRaid`: how
//! villagers learn of a raid, go back to normal after it, and cheer a won one.

use std::sync::Arc;

use steel_registry::data_components::components::{
    FireworkExplosion, FireworkExplosionShape, Fireworks,
};
use steel_registry::data_components::vanilla_components::FIREWORKS;
use steel_registry::item_stack::ItemStack;
use steel_registry::{DyeColor, sound_events, vanilla_entities, vanilla_items};

use crate::entity::ai::brain::Activity;
use crate::entity::ai::brain::behavior::{
    Behavior, BehaviorBuilder, BehaviorContext, BehaviorControl, BehaviorHooks, MoveToSkySeeingSpot,
};
use crate::entity::entities::{FireworkRocketEntity, VillagerEntity};
use crate::entity::{
    Entity as _, LivingEntity, Projectile as _, Raid, SharedEntity, apply_on_projectile_spawned,
    next_entity_id,
};

/// Vanilla `level.getRandom().nextInt(20) != 0`: the raid status is checked one tick in
/// twenty.
const RAID_STATUS_CHECK_CHANCE: i32 = 20;
/// Vanilla `CelebrateVillagersSurvivedRaid.tick`: a cheer one tick in 100, a rocket one
/// in 200 of up to two flight levels.
const CELEBRATE_SOUND_CHANCE: i32 = 100;
const FIREWORK_CHANCE: i32 = 200;
const FIREWORK_FLIGHT_SPREAD: i32 = 3;

/// Vanilla `SetRaidStatus`: a villager in a raid switches to the raid activity once the
/// fighting starts, and to the pre-raid one until then.
pub struct SetRaidStatus;

impl SetRaidStatus {
    pub fn create<E: LivingEntity>() -> impl BehaviorControl<E> {
        BehaviorBuilder::create((), |ctx: &BehaviorContext<'_, E>, ()| {
            if rand::random_range(0..RAID_STATUS_CHECK_CHANCE) != 0 {
                return false;
            }
            if let Some(raid) = ctx.world.raids.raid_at(ctx.body.block_position()) {
                let activity = if raid.has_first_wave_spawned() && !raid.is_between_waves() {
                    Activity::RAID
                } else {
                    Activity::PRE_RAID
                };
                let brain = ctx.brain();
                brain.set_default_activity(activity);
                brain.set_active_activity_if_possible(activity);
            }
            true
        })
    }
}

/// Vanilla `ResetRaidStatus`: once no raid goes on (or it was lost), the villager follows
/// its schedule again.
pub struct ResetRaidStatus;

impl ResetRaidStatus {
    pub fn create<E: LivingEntity>() -> impl BehaviorControl<E> {
        BehaviorBuilder::create((), |ctx: &BehaviorContext<'_, E>, ()| {
            if rand::random_range(0..RAID_STATUS_CHECK_CHANCE) != 0 {
                return false;
            }
            let raid = ctx.world.raids.raid_at(ctx.body.block_position());
            if raid.is_none_or(|raid| raid.is_stopped() || raid.is_loss()) {
                let brain = ctx.brain();
                brain.set_default_activity(Activity::IDLE);
                brain.update_activity_from_schedule(ctx.world, ctx.world.game_time());
            }
            true
        })
    }
}

/// Vanilla `VillagerGoalPackages.raidExistsAndActive`.
pub fn raid_exists_and_active(villager: &VillagerEntity) -> bool {
    villager
        .level()
        .and_then(|world| world.raids.raid_at(villager.block_position()))
        .is_some_and(|raid| raid.is_active() && !raid.is_victory() && !raid.is_loss())
}

/// Vanilla `VillagerGoalPackages.raidExistsAndNotVictory`.
pub fn raid_exists_and_not_victory(villager: &VillagerEntity) -> bool {
    villager
        .level()
        .and_then(|world| world.raids.raid_at(villager.block_position()))
        .is_some_and(|raid| !raid.is_victory())
}

/// Vanilla `CelebrateVillagersSurvivedRaid`: under the open sky after a won raid,
/// villagers cheer and set off fireworks.
pub struct CelebrateVillagersSurvivedRaid {
    current_raid: Option<Arc<Raid>>,
}

impl CelebrateVillagersSurvivedRaid {
    pub const fn create(min_duration: i32, max_duration: i32) -> Behavior<Self> {
        Behavior::with_duration_range(
            Vec::new(),
            min_duration,
            max_duration,
            Self { current_raid: None },
        )
    }

    /// Vanilla `getFirework`: a burst of one color.
    fn firework(color: DyeColor, flight_duration: i32) -> ItemStack {
        let mut rocket = ItemStack::new(&vanilla_items::FIREWORK_ROCKET);
        let explosion = FireworkExplosion::new(
            FireworkExplosionShape::Burst,
            vec![color.firework_color()],
            Vec::new(),
            false,
            false,
        );
        if let Ok(fireworks) = Fireworks::new(flight_duration, vec![explosion]) {
            rocket.set(FIREWORKS, fireworks);
        }
        rocket
    }
}

impl BehaviorHooks<VillagerEntity> for CelebrateVillagersSurvivedRaid {
    fn check_extra_start_conditions(&mut self, ctx: &BehaviorContext<'_, VillagerEntity>) -> bool {
        let pos = ctx.body.block_position();
        self.current_raid = ctx.world.raids.raid_at(pos);
        self.current_raid
            .as_ref()
            .is_some_and(|raid| raid.is_victory())
            && MoveToSkySeeingSpot::has_no_blocks_above(ctx.world, ctx.body, pos)
    }

    fn can_still_use(&mut self, _ctx: &BehaviorContext<'_, VillagerEntity>) -> bool {
        self.current_raid
            .as_ref()
            .is_some_and(|raid| !raid.is_stopped())
    }

    fn stop(&mut self, ctx: &BehaviorContext<'_, VillagerEntity>) {
        self.current_raid = None;
        ctx.brain()
            .update_activity_from_schedule(ctx.world, ctx.world.game_time());
    }

    fn tick(&mut self, ctx: &BehaviorContext<'_, VillagerEntity>) {
        let body = ctx.body;
        if rand::random_range(0..CELEBRATE_SOUND_CHANCE) == 0 {
            // Vanilla `Villager.playCelebrateSound`.
            body.make_sound(Some(&sound_events::ENTITY_VILLAGER_CELEBRATE));
        }
        if rand::random_range(0..FIREWORK_CHANCE) != 0
            || !MoveToSkySeeingSpot::has_no_blocks_above(ctx.world, body, body.block_position())
        {
            return;
        }
        let color = DyeColor::VALUES[rand::random_range(0..DyeColor::VALUES.len())];
        let flight_duration = rand::random_range(0..FIREWORK_FLIGHT_SPREAD);
        let firework = Self::firework(color, flight_duration);
        let position = body.position();
        let rocket = FireworkRocketEntity::launched(
            &vanilla_entities::FIREWORK_ROCKET,
            next_entity_id(),
            glam::DVec3::new(position.x, body.get_eye_y(), position.z),
            Arc::downgrade(ctx.world),
            firework.clone(),
        );
        rocket.set_owner_entity(Some(ctx.entity));
        let rocket: SharedEntity = Arc::new(rocket);
        // Vanilla `Projectile.spawnProjectile`.
        if ctx.world.try_add_entity(Arc::clone(&rocket)).is_ok() {
            apply_on_projectile_spawned(ctx.world, &rocket, &firework, Some(ctx.entity));
        }
    }
}
