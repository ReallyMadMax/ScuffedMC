//! Vanilla `VillagerCalmDown`.

use super::super::VillagerEntity;
use crate::entity::Entity as _;
use crate::entity::ai::brain::behavior::{
    BehaviorBuilder, BehaviorContext, BehaviorControl, registered,
};
use crate::entity::ai::brain::memory;

/// Vanilla `SAFE_DISTANCE_FROM_DANGER`: an attacker this many squared blocks away or
/// closer keeps the villager scared.
const SAFE_DISTANCE_FROM_DANGER: f64 = 36.0;

/// Forgets the attacker and returns to the schedule once nothing is frightening any more
/// (vanilla `VillagerCalmDown`).
///
/// Vanilla types this on any living entity; only villagers run it.
pub struct VillagerCalmDown;

impl VillagerCalmDown {
    /// The behavior.
    #[must_use]
    pub fn create() -> impl BehaviorControl<VillagerEntity> {
        BehaviorBuilder::create(
            (
                registered(&memory::HURT_BY),
                registered(&memory::HURT_BY_ENTITY),
                registered(&memory::NEAREST_HOSTILE),
            ),
            |ctx: &BehaviorContext<'_, VillagerEntity>,
             (hurt_by, hurt_by_entity, nearest_hostile)| {
                let position = ctx.body.position();
                let feel_scared = hurt_by.try_get().is_some()
                    || nearest_hostile.try_get().is_some()
                    || hurt_by_entity.try_get().is_some_and(|entity| {
                        entity.distance_to_sqr(position) <= SAFE_DISTANCE_FROM_DANGER
                    });
                if !feel_scared {
                    let brain = ctx.brain();
                    hurt_by.erase(brain);
                    hurt_by_entity.erase(brain);
                    brain.update_activity_from_schedule(ctx.world, ctx.world.game_time());
                }
                true
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_fixture::{Fixture, on_floor};
    use super::VillagerCalmDown;
    use crate::entity::ai::brain::Activity;
    use crate::entity::ai::brain::memory;

    /// Past vanilla `Brain.updateActivityFromSchedule`'s once-a-second limit.
    const SCHEDULE_DELAY: i64 = 21;

    #[test]
    fn an_attacker_within_six_blocks_keeps_the_villager_scared() {
        let fixture = Fixture::new("villager_calm_down_scared");
        let villager = fixture.spawn_villager(on_floor(2.5, 2.5));
        let attacker = fixture.spawn_villager(on_floor(8.5, 2.5));
        villager
            .brain()
            .set_active_activity_if_possible(Activity::PANIC);
        villager
            .brain()
            .set_memory(&memory::HURT_BY_ENTITY, attacker.handle());
        fixture.advance(SCHEDULE_DELAY);

        assert!(fixture.try_start(&villager, &mut VillagerCalmDown::create()));

        assert!(villager.brain().has_memory_value(&memory::HURT_BY_ENTITY));
        assert!(villager.brain().is_active(Activity::PANIC));
    }

    #[test]
    fn a_hostile_in_sight_keeps_the_villager_scared() {
        let fixture = Fixture::new("villager_calm_down_hostile");
        let villager = fixture.spawn_villager(on_floor(2.5, 2.5));
        let attacker = fixture.spawn_villager(on_floor(12.5, 2.5));
        let hostile = fixture.spawn_villager(on_floor(12.5, 12.5));
        villager
            .brain()
            .set_active_activity_if_possible(Activity::PANIC);
        villager
            .brain()
            .set_memory(&memory::HURT_BY_ENTITY, attacker.handle());
        villager
            .brain()
            .set_memory(&memory::NEAREST_HOSTILE, hostile.handle());
        fixture.advance(SCHEDULE_DELAY);

        assert!(fixture.try_start(&villager, &mut VillagerCalmDown::create()));

        assert!(villager.brain().has_memory_value(&memory::HURT_BY_ENTITY));
        assert!(villager.brain().is_active(Activity::PANIC));
    }

    #[test]
    fn once_safe_the_villager_forgets_its_attacker_and_follows_its_schedule_again() {
        let fixture = Fixture::new("villager_calm_down_safe");
        let villager = fixture.spawn_villager(on_floor(2.5, 2.5));
        let attacker = fixture.spawn_villager(on_floor(8.6, 2.5));
        villager
            .brain()
            .set_active_activity_if_possible(Activity::PANIC);
        villager
            .brain()
            .set_memory(&memory::HURT_BY_ENTITY, attacker.handle());
        fixture.advance(SCHEDULE_DELAY);

        assert!(fixture.try_start(&villager, &mut VillagerCalmDown::create()));

        assert!(!villager.brain().has_memory_value(&memory::HURT_BY_ENTITY));
        assert!(!villager.brain().is_active(Activity::PANIC));
    }
}
