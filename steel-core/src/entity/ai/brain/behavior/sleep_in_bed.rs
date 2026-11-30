//! Vanilla `SleepInBed`.

use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::BlockStateProperties;
use steel_registry::vanilla_block_tags::BlockTag;

use super::{Behavior, BehaviorContext, BehaviorHooks, InteractWithDoor};
use crate::entity::LivingEntity;
use crate::entity::ai::brain::Activity;
use crate::entity::ai::brain::memory::{self, MemoryStatus};

/// Vanilla `SleepInBed.COOLDOWN_AFTER_BEING_WOKEN`: ticks after waking before the body
/// lies down again.
const COOLDOWN_AFTER_BEING_WOKEN: i64 = 100;
/// Vanilla `SleepInBed.stop` keeps the body out of bed this many ticks after it got up.
const RESTART_DELAY: i64 = 40;
/// The body lies down from closer than this to its bed's center, in blocks.
const MAX_LIE_DOWN_DISTANCE: f64 = 2.0;
/// A sleeping body stays above its bed's block by more than this, in blocks.
const MIN_SLEEPING_HEIGHT_ABOVE_BED: f64 = 0.4;
/// A sleeping body stays closer than this to its bed's center, in blocks.
const MAX_SLEEPING_DISTANCE: f64 = 1.14;

/// Sleeps in the home bed while resting (vanilla `SleepInBed`).
pub struct SleepInBed {
    /// Vanilla `nextOkStartTime`: the body lies down only after this time.
    next_ok_start_time: i64,
}

impl SleepInBed {
    /// The behavior, which runs without a time limit.
    #[must_use]
    pub fn new() -> Behavior<Self> {
        Behavior::new(
            vec![
                (memory::HOME.key(), MemoryStatus::ValuePresent),
                (memory::LAST_WOKEN.key(), MemoryStatus::Registered),
                (memory::LAST_SLEPT.key(), MemoryStatus::Registered),
                (memory::WALK_TARGET.key(), MemoryStatus::Registered),
                (
                    memory::CANT_REACH_WALK_TARGET_SINCE.key(),
                    MemoryStatus::Registered,
                ),
            ],
            Self {
                next_ok_start_time: 0,
            },
        )
    }
}

impl<E: LivingEntity> BehaviorHooks<E> for SleepInBed {
    fn check_extra_start_conditions(&mut self, ctx: &BehaviorContext<'_, E>) -> bool {
        let body = ctx.body;
        if body.is_passenger() {
            return false;
        }

        let brain = ctx.brain();
        let Some(target) = brain.get_memory(&memory::HOME) else {
            return false;
        };
        if ctx.world.key != target.dimension {
            return false;
        }

        if let Some(last_woken) = brain.get_memory(&memory::LAST_WOKEN) {
            let time_since_last_woken = ctx.world.game_time() - last_woken;
            if time_since_last_woken > 0 && time_since_last_woken < COOLDOWN_AFTER_BEING_WOKEN {
                return false;
            }
        }

        let block_state = ctx.world.get_block_state(target.pos);
        target
            .pos
            .closer_to_center_than(body.position(), MAX_LIE_DOWN_DISTANCE)
            && block_state
                .get_block()
                .has_tag(&BlockTag::VILLAGERS_CAN_SLEEP_ON_BED)
            && block_state.try_get_value(&BlockStateProperties::OCCUPIED) == Some(false)
    }

    fn can_still_use(&mut self, ctx: &BehaviorContext<'_, E>) -> bool {
        let brain = ctx.brain();
        let Some(home) = brain.get_memory(&memory::HOME) else {
            return false;
        };

        let bed_pos = home.pos;
        let position = ctx.body.position();
        brain.is_active(Activity::REST)
            && position.y > f64::from(bed_pos.y()) + MIN_SLEEPING_HEIGHT_ABOVE_BED
            && bed_pos.closer_to_center_than(position, MAX_SLEEPING_DISTANCE)
    }

    fn start(&mut self, ctx: &BehaviorContext<'_, E>) {
        if ctx.game_time <= self.next_ok_start_time {
            return;
        }

        let brain = ctx.brain();
        if let Some(mut doors) = brain.get_memory(&memory::DOORS_TO_CLOSE) {
            let nearest_entities = brain.get_memory(&memory::NEAREST_LIVING_ENTITIES);
            InteractWithDoor::close_doors_that_i_have_opened_or_passed_through(
                ctx.world,
                ctx.body,
                None,
                None,
                &mut doors,
                nearest_entities.as_deref(),
            );
            brain.set_memory(&memory::DOORS_TO_CLOSE, doors);
        }

        if let Some(home) = brain.get_memory(&memory::HOME)
            && ctx.body.start_sleeping(home.pos).is_ok()
        {
            brain.set_memory(&memory::LAST_SLEPT, ctx.game_time);
        }

        brain.erase_memory(&memory::WALK_TARGET);
        brain.erase_memory(&memory::CANT_REACH_WALK_TARGET_SINCE);
    }

    fn stop(&mut self, ctx: &BehaviorContext<'_, E>) {
        if ctx.body.is_sleeping() {
            ctx.body.stop_sleeping();
            self.next_ok_start_time = ctx.game_time + RESTART_DELAY;
        }
    }

    fn timed_out(&self, _end_timestamp: i64, _timestamp: i64) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use glam::DVec3;
    use steel_registry::blocks::block_state_ext::BlockStateExt as _;
    use steel_registry::blocks::properties::{BedPart, BlockStateProperties};
    use steel_registry::{init_vanilla_registry, vanilla_blocks, vanilla_entities};
    use steel_utils::types::UpdateFlags;
    use steel_utils::{BlockPos, ChunkPos, GlobalPos};

    use super::{COOLDOWN_AFTER_BEING_WOKEN, SleepInBed};
    use crate::behavior::init_behaviors;
    use crate::entity::ai::brain::behavior::{Behavior, BehaviorContext, BehaviorControl};
    use crate::entity::ai::brain::memory::{self, WalkTarget};
    use crate::entity::ai::brain::{Activity, ActivityData, BrainProvider};
    use crate::entity::entities::CowEntity;
    use crate::entity::{Entity as _, LivingEntity as _, SharedEntity, next_entity_id};
    use crate::test_support::{
        TestWorld, advance_test_game_time_to, fresh_test_world, insert_ready_full_chunk,
    };
    use crate::world::World;

    /// The bed's head, facing north, with its foot one block south.
    const BED: BlockPos = BlockPos::new(8, 64, 8);
    /// Longer than the wait after leaving a bed.
    const PAST_RESTART_DELAY: i64 = 41;

    fn activities() -> Vec<ActivityData<CowEntity>> {
        vec![
            ActivityData::create(Activity::IDLE, 0, Vec::new()),
            ActivityData::create(Activity::REST, 0, vec![Box::new(SleepInBed::new())]),
        ]
    }

    static PROVIDER: BrainProvider<CowEntity> = BrainProvider::new(&[], activities);

    struct Bedroom {
        fixture: TestWorld,
        body: Arc<CowEntity>,
        entity: SharedEntity,
    }

    impl Bedroom {
        /// A free bed at [`BED`], the body's home, with the body resting beside it.
        fn new(key: &'static str) -> Self {
            init_vanilla_registry();
            init_behaviors();
            let fixture = fresh_test_world(key);
            let world = &fixture.world;
            insert_ready_full_chunk(world, ChunkPos::new(0, 0));
            let head = vanilla_blocks::WHITE_BED
                .default_state()
                .set_value(&BlockStateProperties::BED_PART, BedPart::Head);
            let foot = head.set_value(&BlockStateProperties::BED_PART, BedPart::Foot);
            assert!(world.set_block(BED.south(), foot, UpdateFlags::UPDATE_NONE));
            assert!(world.set_block(BED, head, UpdateFlags::UPDATE_NONE));
            let body = Arc::new(CowEntity::new(
                &vanilla_entities::VILLAGER,
                next_entity_id(),
                BED.get_bottom_center(),
                Arc::downgrade(world),
            ));
            PROVIDER.make_brain(body.living_base().brain());
            let brain = body.living_base().brain();
            brain.set_memory(&memory::HOME, GlobalPos::new(world.key.clone(), BED));
            brain.set_active_activity_if_possible(Activity::REST);
            assert!(brain.is_active(Activity::REST));
            let entity: SharedEntity = Arc::<CowEntity>::clone(&body);
            Self {
                fixture,
                body,
                entity,
            }
        }

        fn world(&self) -> &Arc<World> {
            &self.fixture.world
        }

        fn ctx(&self) -> BehaviorContext<'_, CowEntity> {
            BehaviorContext {
                world: self.world(),
                body: &self.body,
                entity: &self.entity,
                game_time: self.world().game_time(),
            }
        }

        fn bed_occupied(&self) -> bool {
            self.world()
                .get_block_state(BED)
                .get_value(&BlockStateProperties::OCCUPIED)
        }

        fn advance(&self, ticks: i64) {
            advance_test_game_time_to(self.world(), self.world().game_time() + ticks);
        }

        fn return_to_bed(&self) {
            self.body
                .try_set_position(BED.get_bottom_center())
                .expect("the bed is in a loaded chunk");
        }
    }

    fn sleep_in_bed() -> Behavior<SleepInBed> {
        SleepInBed::new()
    }

    #[test]
    fn a_body_beside_its_free_bed_lies_down_and_remembers_when() {
        let bedroom = Bedroom::new("sleep_in_bed_lies_down");
        bedroom.advance(1);
        let brain = bedroom.body.living_base().brain();
        brain.set_memory(&memory::WALK_TARGET, WalkTarget::to_block(BED, 1.0, 1));
        brain.set_memory(&memory::CANT_REACH_WALK_TARGET_SINCE, 0);
        let mut behavior = sleep_in_bed();

        assert!(behavior.try_start(&bedroom.ctx()));

        assert!(bedroom.body.is_sleeping());
        assert!(bedroom.bed_occupied());
        assert_eq!(
            brain.get_memory(&memory::LAST_SLEPT),
            Some(bedroom.world().game_time())
        );
        assert!(!brain.has_memory_value(&memory::WALK_TARGET));
        assert!(!brain.has_memory_value(&memory::CANT_REACH_WALK_TARGET_SINCE));

        bedroom.advance(1);
        behavior.tick_or_stop(&bedroom.ctx());
        assert!(
            bedroom.body.is_sleeping(),
            "a sleeping body keeps sleeping while resting, with no time limit"
        );
    }

    #[test]
    fn an_occupied_or_distant_bed_or_a_recent_wake_up_keeps_the_body_up() {
        let bedroom = Bedroom::new("sleep_in_bed_refuses");
        bedroom.advance(COOLDOWN_AFTER_BEING_WOKEN);
        let world = bedroom.world();
        let brain = bedroom.body.living_base().brain();
        let mut behavior = sleep_in_bed();

        let head = world.get_block_state(BED);
        assert!(world.set_block(
            BED,
            head.set_value(&BlockStateProperties::OCCUPIED, true),
            UpdateFlags::UPDATE_NONE
        ));
        assert!(!behavior.try_start(&bedroom.ctx()), "someone sleeps there");
        assert!(world.set_block(BED, head, UpdateFlags::UPDATE_NONE));

        bedroom
            .body
            .try_set_position(BED.get_bottom_center() + DVec3::new(2.0, 0.0, 0.0))
            .expect("the bed is in a loaded chunk");
        assert!(!behavior.try_start(&bedroom.ctx()), "the bed is too far");
        bedroom.return_to_bed();

        let now = world.game_time();
        brain.set_memory(&memory::LAST_WOKEN, now - COOLDOWN_AFTER_BEING_WOKEN + 1);
        assert!(!behavior.try_start(&bedroom.ctx()), "it just woke up");
        brain.set_memory(&memory::LAST_WOKEN, now);
        assert!(
            behavior.try_start(&bedroom.ctx()),
            "waking up this very tick does not count"
        );
        behavior.do_stop(&bedroom.ctx());
        bedroom.return_to_bed();

        let mut behavior = sleep_in_bed();
        brain.set_memory(&memory::LAST_WOKEN, now - COOLDOWN_AFTER_BEING_WOKEN);
        assert!(behavior.try_start(&bedroom.ctx()));
        assert!(bedroom.body.is_sleeping());
    }

    #[test]
    fn leaving_rest_wakes_the_body_which_then_waits_before_lying_down_again() {
        let bedroom = Bedroom::new("sleep_in_bed_restart_delay");
        bedroom.advance(1);
        let brain = bedroom.body.living_base().brain();
        let mut behavior = sleep_in_bed();
        assert!(behavior.try_start(&bedroom.ctx()));
        assert!(bedroom.body.is_sleeping());

        brain.use_default_activity();
        behavior.tick_or_stop(&bedroom.ctx());
        assert!(!bedroom.body.is_sleeping());
        assert!(!bedroom.bed_occupied());

        brain.set_active_activity_if_possible(Activity::REST);
        bedroom.return_to_bed();
        assert!(behavior.try_start(&bedroom.ctx()));
        assert!(
            !bedroom.body.is_sleeping(),
            "the body only just got up from this bed"
        );
        behavior.tick_or_stop(&bedroom.ctx());

        bedroom.advance(PAST_RESTART_DELAY);
        assert!(behavior.try_start(&bedroom.ctx()));
        assert!(bedroom.body.is_sleeping());
    }
}
