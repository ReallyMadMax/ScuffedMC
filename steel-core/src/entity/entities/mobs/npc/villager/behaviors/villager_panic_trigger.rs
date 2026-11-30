//! Vanilla `VillagerPanicTrigger`.

use super::super::VillagerEntity;
use crate::entity::LivingEntity;
use crate::entity::ai::brain::Activity;
use crate::entity::ai::brain::behavior::{Behavior, BehaviorContext, BehaviorHooks};
use crate::entity::ai::brain::memory;

/// Vanilla `tick`: a frightened villager calls for a golem once every this many ticks.
const GOLEM_CALL_INTERVAL: i64 = 100;
/// Vanilla `tick`'s `spawnGolemIfNeeded` argument: panicking villagers need fewer to
/// agree than gossiping ones.
const VILLAGERS_NEEDED_TO_AGREE: usize = 3;

/// Switches to the panic activity while hurt or near a hostile, calling for a golem now
/// and then (vanilla `VillagerPanicTrigger`).
pub struct VillagerPanicTrigger;

impl VillagerPanicTrigger {
    /// The behavior, which starts whenever it is stopped.
    #[must_use]
    pub const fn new() -> Behavior<Self> {
        Behavior::new(Vec::new(), Self)
    }

    /// Whether `body` sees a hostile.
    fn has_hostile(body: &dyn LivingEntity) -> bool {
        body.living_base()
            .brain()
            .has_memory_value(&memory::NEAREST_HOSTILE)
    }

    /// Whether `body` was hurt lately.
    fn is_hurt(body: &dyn LivingEntity) -> bool {
        body.living_base()
            .brain()
            .has_memory_value(&memory::HURT_BY)
    }
}

impl BehaviorHooks<VillagerEntity> for VillagerPanicTrigger {
    fn can_still_use(&mut self, ctx: &BehaviorContext<'_, VillagerEntity>) -> bool {
        Self::is_hurt(ctx.body) || Self::has_hostile(ctx.body)
    }

    fn start(&mut self, ctx: &BehaviorContext<'_, VillagerEntity>) {
        if !Self::is_hurt(ctx.body) && !Self::has_hostile(ctx.body) {
            return;
        }
        let brain = ctx.brain();
        if !brain.is_active(Activity::PANIC) {
            brain.erase_memory(&memory::PATH);
            brain.erase_memory(&memory::WALK_TARGET);
            brain.erase_memory(&memory::LOOK_TARGET);
            brain.erase_memory(&memory::BREED_TARGET);
            brain.erase_memory(&memory::INTERACTION_TARGET);
        }
        brain.set_active_activity_if_possible(Activity::PANIC);
    }

    fn tick(&mut self, ctx: &BehaviorContext<'_, VillagerEntity>) {
        if ctx.game_time % GOLEM_CALL_INTERVAL == 0 {
            ctx.body
                .spawn_golem_if_needed(ctx.world, ctx.game_time, VILLAGERS_NEEDED_TO_AGREE);
        }
    }
}

#[cfg(test)]
mod tests {
    use steel_registry::vanilla_entities;
    use steel_utils::BlockPos;

    use super::super::test_fixture::{FLOOR_Y, Fixture, TestVillager, on_floor};
    use super::VillagerPanicTrigger;
    use crate::entity::ai::brain::Activity;
    use crate::entity::ai::brain::behavior::{
        BehaviorControl as _, BehaviorStatus, BlockPosTracker,
    };
    use crate::entity::ai::brain::memory::{self, WalkTarget};

    const SOMEWHERE: BlockPos = BlockPos::new(2, FLOOR_Y + 1, 2);

    fn make_plans(villager: &TestVillager, partner: &TestVillager) {
        let brain = villager.brain();
        brain.set_memory(
            &memory::WALK_TARGET,
            WalkTarget::to_block(SOMEWHERE, 0.5, 1),
        );
        brain.set_memory(&memory::LOOK_TARGET, BlockPosTracker::new(SOMEWHERE).into());
        brain.set_memory(&memory::BREED_TARGET, partner.handle());
        brain.set_memory(&memory::INTERACTION_TARGET, partner.handle());
    }

    fn has_plans(villager: &TestVillager) -> [bool; 4] {
        let brain = villager.brain();
        [
            brain.has_memory_value(&memory::WALK_TARGET),
            brain.has_memory_value(&memory::LOOK_TARGET),
            brain.has_memory_value(&memory::BREED_TARGET),
            brain.has_memory_value(&memory::INTERACTION_TARGET),
        ]
    }

    #[test]
    fn a_hostile_in_sight_starts_a_panic_that_drops_every_plan() {
        let fixture = Fixture::new("villager_panic_trigger_hostile");
        let villager = fixture.spawn_villager(on_floor(4.5, 4.5));
        let hostile = fixture.spawn_villager(on_floor(9.5, 4.5));
        make_plans(&villager, &hostile);
        let mut behavior = VillagerPanicTrigger::new();

        assert!(fixture.try_start(&villager, &mut behavior));
        assert!(
            !villager.brain().is_active(Activity::PANIC),
            "nothing to fear yet"
        );
        assert_eq!(has_plans(&villager), [true; 4]);
        fixture.tick(&villager, &mut behavior);
        assert_eq!(
            behavior.status(),
            BehaviorStatus::Stopped,
            "calm villagers stop at once"
        );

        villager
            .brain()
            .set_memory(&memory::NEAREST_HOSTILE, hostile.handle());
        assert!(fixture.try_start(&villager, &mut behavior));
        assert!(villager.brain().is_active(Activity::PANIC));
        assert_eq!(has_plans(&villager), [false; 4]);
        fixture.tick(&villager, &mut behavior);
        assert_eq!(behavior.status(), BehaviorStatus::Running, "still afraid");
    }

    #[test]
    fn a_villager_already_panicking_keeps_its_plans() {
        let fixture = Fixture::new("villager_panic_trigger_already");
        let villager = fixture.spawn_villager(on_floor(4.5, 4.5));
        let hostile = fixture.spawn_villager(on_floor(9.5, 4.5));
        villager
            .brain()
            .set_active_activity_if_possible(Activity::PANIC);
        make_plans(&villager, &hostile);
        villager
            .brain()
            .set_memory(&memory::NEAREST_HOSTILE, hostile.handle());

        assert!(fixture.try_start(&villager, &mut VillagerPanicTrigger::new()));

        assert!(villager.brain().is_active(Activity::PANIC));
        assert_eq!(has_plans(&villager), [true; 4]);
    }

    #[test]
    fn every_hundredth_tick_of_panic_three_villagers_who_want_one_summon_a_golem() {
        let fixture = Fixture::new("villager_panic_trigger_golem");
        let villagers: Vec<TestVillager> = [4.5, 8.5, 12.5]
            .into_iter()
            .map(|x| fixture.spawn_villager(on_floor(x, 8.5)))
            .collect();
        let hostile = fixture.spawn_villager(on_floor(8.5, 13.5));
        let slept_at = fixture.game_time();
        for villager in &villagers {
            villager.brain().set_memory(&memory::LAST_SLEPT, slept_at);
        }
        let panicking = &villagers[0];
        panicking
            .brain()
            .set_memory(&memory::NEAREST_HOSTILE, hostile.handle());
        let mut behavior = VillagerPanicTrigger::new();

        fixture.advance((97 - fixture.game_time()).rem_euclid(100));
        assert!(fixture.try_start(panicking, &mut behavior));
        fixture.tick(panicking, &mut behavior);
        assert_eq!(fixture.game_time() % 100, 99);
        assert!(
            fixture
                .entities_of(&vanilla_entities::IRON_GOLEM)
                .is_empty(),
            "only every hundredth tick"
        );

        fixture.tick(panicking, &mut behavior);

        assert_eq!(fixture.entities_of(&vanilla_entities::IRON_GOLEM).len(), 1);
        for villager in &villagers {
            assert!(
                villager
                    .brain()
                    .has_memory_value(&memory::GOLEM_DETECTED_RECENTLY)
            );
        }
    }
}
