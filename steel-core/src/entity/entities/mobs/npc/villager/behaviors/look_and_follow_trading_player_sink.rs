//! Vanilla `LookAndFollowTradingPlayerSink`.

use std::sync::Arc;

use super::super::VillagerEntity;
use crate::entity::ai::brain::behavior::{Behavior, BehaviorContext, BehaviorHooks, EntityTracker};
use crate::entity::ai::brain::memory::{self, MemoryStatus, WalkTarget};
use crate::entity::entities::mobs::npc::AbstractVillager as _;
use crate::entity::{Entity as _, LivingEntity, SharedEntity};

/// Vanilla `checkExtraStartConditions`: the customer must stay within this squared
/// distance, in blocks.
const MAX_DISTANCE_SQR: f64 = 16.0;
/// Vanilla `followPlayer`: the villager stops this many blocks from its customer.
const CLOSE_ENOUGH_DISTANCE: i32 = 2;

/// Looks at and follows the player it trades with (vanilla
/// `LookAndFollowTradingPlayerSink`).
pub struct LookAndFollowTradingPlayerSink {
    speed_modifier: f32,
}

impl LookAndFollowTradingPlayerSink {
    /// Follows at `speed_modifier`, for as long as the trade lasts.
    ///
    /// Vanilla passes `Integer.MAX_VALUE` as the duration, which Steel's [`Behavior`]
    /// cannot widen by one; the duration is moot since the behavior never times out.
    #[must_use]
    pub fn new(speed_modifier: f32) -> Behavior<Self> {
        Behavior::new(
            vec![
                (memory::WALK_TARGET.key(), MemoryStatus::Registered),
                (memory::LOOK_TARGET.key(), MemoryStatus::Registered),
            ],
            Self { speed_modifier },
        )
    }

    fn follow_player(&self, body: &VillagerEntity) {
        let Some(trading_player) = body.villager_trading_player() else {
            return;
        };
        let trading_player: SharedEntity = trading_player;
        let brain = body.living_base().brain();
        brain.set_memory(
            &memory::WALK_TARGET,
            WalkTarget::new(
                EntityTracker::new(Arc::clone(&trading_player), false).into(),
                self.speed_modifier,
                CLOSE_ENOUGH_DISTANCE,
            ),
        );
        brain.set_memory(
            &memory::LOOK_TARGET,
            EntityTracker::new(trading_player, true).into(),
        );
    }

    /// Vanilla `LivingEntity.wasHurtRecently`.
    fn was_hurt_recently(body: &VillagerEntity) -> bool {
        body.hurt_time() > 0
    }
}

impl BehaviorHooks<VillagerEntity> for LookAndFollowTradingPlayerSink {
    fn check_extra_start_conditions(&mut self, ctx: &BehaviorContext<'_, VillagerEntity>) -> bool {
        let body = ctx.body;
        let Some(trading_player) = body.villager_trading_player() else {
            return false;
        };
        LivingEntity::is_alive(body)
            && !body.is_in_water()
            && !Self::was_hurt_recently(body)
            && body.distance_to_sqr(trading_player.position()) <= MAX_DISTANCE_SQR
    }

    fn can_still_use(&mut self, ctx: &BehaviorContext<'_, VillagerEntity>) -> bool {
        self.check_extra_start_conditions(ctx)
    }

    fn start(&mut self, ctx: &BehaviorContext<'_, VillagerEntity>) {
        self.follow_player(ctx.body);
    }

    fn tick(&mut self, ctx: &BehaviorContext<'_, VillagerEntity>) {
        self.follow_player(ctx.body);
    }

    fn stop(&mut self, ctx: &BehaviorContext<'_, VillagerEntity>) {
        let brain = ctx.brain();
        brain.erase_memory(&memory::WALK_TARGET);
        brain.erase_memory(&memory::LOOK_TARGET);
    }

    fn timed_out(&self, _end_timestamp: i64, _timestamp: i64) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use steel_registry::vanilla_damage_types;

    use super::super::test_fixture::{Fixture, on_floor};
    use super::LookAndFollowTradingPlayerSink;
    use crate::entity::Entity as _;
    use crate::entity::ai::brain::behavior::{
        BehaviorControl as _, BehaviorStatus, PositionTracker,
    };
    use crate::entity::ai::brain::memory;
    use crate::entity::damage::DamageSource;
    use crate::trading::Merchant as _;

    const SPEED_MODIFIER: f32 = 0.5;
    /// Longer than vanilla `Behavior.DEFAULT_DURATION`.
    const LONG_TRADE_TICKS: usize = 200;

    #[test]
    fn a_trading_villager_follows_its_customer_until_they_walk_off() {
        let fixture = Fixture::new("look_and_follow_trading_player");
        let villager = fixture.spawn_villager(on_floor(4.5, 8.5));
        let player = fixture.spawn_player(on_floor(7.5, 8.5));
        let mut behavior = LookAndFollowTradingPlayerSink::new(SPEED_MODIFIER);
        assert!(
            !fixture.try_start(&villager, &mut behavior),
            "not trading yet"
        );

        villager.villager.set_trading_player(Some(&player));
        assert!(fixture.try_start(&villager, &mut behavior));
        let walk_target = villager
            .brain()
            .get_memory(&memory::WALK_TARGET)
            .expect("the villager walks to its customer");
        assert!(matches!(
            walk_target.target(),
            PositionTracker::Entity(tracker) if tracker.entity().id() == player.id()
        ));
        assert_eq!(walk_target.close_enough_dist(), 2);
        assert!((walk_target.speed_modifier() - SPEED_MODIFIER).abs() < f32::EPSILON);
        assert!(villager.brain().has_memory_value(&memory::LOOK_TARGET));
        for _ in 0..LONG_TRADE_TICKS {
            fixture.tick(&villager, &mut behavior);
        }
        assert_eq!(
            behavior.status(),
            BehaviorStatus::Running,
            "it never times out"
        );

        assert!(player.try_set_position(on_floor(8.6, 8.5)).is_ok());
        fixture.tick(&villager, &mut behavior);

        assert_eq!(
            behavior.status(),
            BehaviorStatus::Stopped,
            "over four blocks away"
        );
        assert!(!villager.brain().has_memory_value(&memory::WALK_TARGET));
        assert!(!villager.brain().has_memory_value(&memory::LOOK_TARGET));
    }

    #[test]
    fn a_villager_hurt_moments_ago_does_not_follow() {
        let fixture = Fixture::new("look_and_follow_hurt");
        let villager = fixture.spawn_villager(on_floor(4.5, 8.5));
        let player = fixture.spawn_player(on_floor(6.5, 8.5));
        villager.villager.set_trading_player(Some(&player));
        assert!(villager.villager.hurt(
            fixture.world(),
            &DamageSource::environment(&vanilla_damage_types::CACTUS),
            1.0,
        ));

        assert!(!fixture.try_start(
            &villager,
            &mut LookAndFollowTradingPlayerSink::new(SPEED_MODIFIER)
        ));
    }
}
