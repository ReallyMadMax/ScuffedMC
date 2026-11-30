//! Vanilla `JumpOnBed`.

use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::vanilla_block_tags::BlockTag;
use steel_utils::BlockPos;

use super::{Behavior, BehaviorContext, BehaviorHooks};
use crate::entity::Mob;
use crate::entity::ai::brain::memory::{self, MemoryStatus, WalkTarget};
use crate::world::World;

/// Vanilla `JumpOnBed.MAX_TIME_TO_REACH_BED`, in ticks.
const MAX_TIME_TO_REACH_BED: i32 = 100;
/// Vanilla `JumpOnBed.MIN_JUMPS` and `MAX_JUMPS`: the jumps one run makes, inclusive.
const MIN_JUMPS: i32 = 3;
const MAX_JUMPS: i32 = 6;
/// Vanilla `JumpOnBed.COOLDOWN_BETWEEN_JUMPS`, in ticks.
const COOLDOWN_BETWEEN_JUMPS: i32 = 5;
/// The bed is walked onto exactly.
const BED_CLOSE_ENOUGH_DISTANCE: i32 = 0;

/// Lets a baby walk to the nearest bed and bounce on it a few times (vanilla
/// `JumpOnBed`).
pub struct JumpOnBed {
    speed_modifier: f32,
    target_bed: Option<BlockPos>,
    remaining_time_to_reach_bed: i32,
    remaining_jumps: i32,
    remaining_cooldown_until_next_jump: i32,
}

impl JumpOnBed {
    /// Walks to the bed at `speed_modifier`; runs without a time limit.
    #[must_use]
    pub fn new(speed_modifier: f32) -> Behavior<Self> {
        Behavior::new(
            vec![
                (memory::NEAREST_BED.key(), MemoryStatus::ValuePresent),
                (memory::WALK_TARGET.key(), MemoryStatus::ValueAbsent),
            ],
            Self {
                speed_modifier,
                target_bed: None,
                remaining_time_to_reach_bed: 0,
                remaining_jumps: 0,
                remaining_cooldown_until_next_jump: 0,
            },
        )
    }

    fn start_walking_towards_bed(&self, body: &dyn Mob, bed_pos: BlockPos) {
        body.living_base().brain().set_memory(
            &memory::WALK_TARGET,
            WalkTarget::to_block(bed_pos, self.speed_modifier, BED_CLOSE_ENOUGH_DISTANCE),
        );
    }

    fn near_bed(world: &World, body: &dyn Mob) -> bool {
        Self::on_or_over_bed(world, body) || Self::get_nearest_bed(body).is_some()
    }

    fn on_or_over_bed(world: &World, body: &dyn Mob) -> bool {
        let body_pos = body.block_position();
        Self::is_jumpable(world, body_pos) || Self::is_jumpable(world, body_pos.below())
    }

    fn on_bed_surface(world: &World, body: &dyn Mob) -> bool {
        Self::is_jumpable(world, body.block_position())
    }

    fn is_jumpable(world: &World, pos: BlockPos) -> bool {
        world
            .get_block_state(pos)
            .get_block()
            .has_tag(&BlockTag::VILLAGER_BABIES_CAN_JUMP_ON_BED)
    }

    fn get_nearest_bed(body: &dyn Mob) -> Option<BlockPos> {
        body.living_base().brain().get_memory(&memory::NEAREST_BED)
    }

    fn tired_of_walking(&self, world: &World, body: &dyn Mob) -> bool {
        !Self::on_or_over_bed(world, body) && self.remaining_time_to_reach_bed <= 0
    }

    fn tired_of_jumping(&self, world: &World, body: &dyn Mob) -> bool {
        Self::on_or_over_bed(world, body) && self.remaining_jumps <= 0
    }
}

impl<E: Mob> BehaviorHooks<E> for JumpOnBed {
    fn check_extra_start_conditions(&mut self, ctx: &BehaviorContext<'_, E>) -> bool {
        ctx.body.is_baby() && Self::near_bed(ctx.world, ctx.body)
    }

    fn start(&mut self, ctx: &BehaviorContext<'_, E>) {
        let Some(target_bed) = Self::get_nearest_bed(ctx.body) else {
            return;
        };
        self.target_bed = Some(target_bed);
        self.remaining_time_to_reach_bed = MAX_TIME_TO_REACH_BED;
        self.remaining_jumps = rand::random_range(MIN_JUMPS..=MAX_JUMPS);
        self.remaining_cooldown_until_next_jump = 0;
        self.start_walking_towards_bed(ctx.body, target_bed);
    }

    fn stop(&mut self, _ctx: &BehaviorContext<'_, E>) {
        self.target_bed = None;
        self.remaining_time_to_reach_bed = 0;
        self.remaining_jumps = 0;
        self.remaining_cooldown_until_next_jump = 0;
    }

    fn can_still_use(&mut self, ctx: &BehaviorContext<'_, E>) -> bool {
        ctx.body.is_baby()
            && self
                .target_bed
                .is_some_and(|target_bed| Self::is_jumpable(ctx.world, target_bed))
            && !self.tired_of_walking(ctx.world, ctx.body)
            && !self.tired_of_jumping(ctx.world, ctx.body)
    }

    fn timed_out(&self, _end_timestamp: i64, _timestamp: i64) -> bool {
        false
    }

    fn tick(&mut self, ctx: &BehaviorContext<'_, E>) {
        if !Self::on_or_over_bed(ctx.world, ctx.body) {
            self.remaining_time_to_reach_bed -= 1;
        } else if self.remaining_cooldown_until_next_jump > 0 {
            self.remaining_cooldown_until_next_jump -= 1;
        } else if Self::on_bed_surface(ctx.world, ctx.body) {
            ctx.body.jump_control_jump();
            self.remaining_jumps -= 1;
            self.remaining_cooldown_until_next_jump = COOLDOWN_BETWEEN_JUMPS;
        }
    }
}

#[cfg(test)]
mod tests {
    use steel_registry::vanilla_blocks;
    use steel_utils::BlockPos;

    use super::super::poi_walk_test_fixture::{
        FLOOR_Y, Fixture, TICK_LIMIT, memories_only, on_floor,
    };
    use super::{COOLDOWN_BETWEEN_JUMPS, JumpOnBed, MAX_JUMPS, MIN_JUMPS};
    use crate::entity::ai::brain::BrainProvider;
    use crate::entity::ai::brain::behavior::{BehaviorControl, BehaviorStatus};
    use crate::entity::ai::brain::memory::{self, MemoryKey};
    use crate::entity::entities::GoatEntity;
    use crate::entity::{Entity as _, Mob as _};
    use crate::test_support::advance_test_game_time_to;

    static MEMORIES: [MemoryKey; 2] = [memory::NEAREST_BED.key(), memory::WALK_TARGET.key()];
    static PROVIDER: BrainProvider<GoatEntity> = memories_only(&MEMORIES);
    const SPEED: f32 = 1.0;
    /// A bed some blocks away from the body.
    const FAR_BED: BlockPos = BlockPos::new(8, FLOOR_Y + 1, 8);

    /// A body, a baby when `baby`, remembering a bed at `bed` (its own block when `None`).
    fn near_bed(key: &'static str, baby: bool, bed: Option<BlockPos>) -> (Fixture, BlockPos) {
        let fixture = Fixture::new(key, &PROVIDER, 0..=0, on_floor(2.5, 8.5));
        fixture.goat.set_baby(baby);
        let bed = bed.unwrap_or_else(|| fixture.goat.block_position());
        fixture.set_block(bed, vanilla_blocks::WHITE_BED.default_state());
        fixture.brain().set_memory(&memory::NEAREST_BED, bed);
        (fixture, bed)
    }

    fn status(behavior: &impl BehaviorControl<GoatEntity>) -> BehaviorStatus {
        behavior.status()
    }

    /// Whether the body asked to jump since the last call.
    fn jumped(fixture: &Fixture) -> bool {
        fixture
            .goat
            .mob_base()
            .controls()
            .lock()
            .jump_control
            .tick()
    }

    #[test]
    fn adults_leave_beds_alone() {
        let (fixture, _) = near_bed("jump_on_bed_adult", false, None);

        assert!(!fixture.try_start(&mut JumpOnBed::new(SPEED)));
    }

    #[test]
    fn a_baby_walks_onto_the_nearest_bed() {
        let (fixture, bed) = near_bed("jump_on_bed_walks", true, Some(FAR_BED));

        assert!(fixture.try_start(&mut JumpOnBed::new(SPEED)));

        let target = fixture
            .brain()
            .get_memory(&memory::WALK_TARGET)
            .expect("the baby walks to the bed");
        assert_eq!(target.target().current_block_position(), bed);
        assert_eq!(target.close_enough_dist(), 0);
        assert!(!jumped(&fixture), "no bouncing before reaching the bed");
    }

    #[test]
    fn a_baby_on_a_bed_bounces_a_few_times_then_tires() {
        let (fixture, _) = near_bed("jump_on_bed_bounces", true, None);
        let mut behavior = JumpOnBed::new(SPEED);
        assert!(fixture.try_start(&mut behavior));
        let mut jump_times = Vec::new();
        if jumped(&fixture) {
            jump_times.push(fixture.game_time());
        }

        for _ in 0..TICK_LIMIT {
            if status(&behavior) != BehaviorStatus::Running {
                break;
            }
            advance_test_game_time_to(fixture.world(), fixture.game_time() + 1);
            BehaviorControl::<GoatEntity>::tick_or_stop(&mut behavior, &fixture.ctx());
            if jumped(&fixture) {
                jump_times.push(fixture.game_time());
            }
        }

        assert_eq!(status(&behavior), BehaviorStatus::Stopped);
        let jumps = i32::try_from(jump_times.len()).expect("few jumps");
        assert!((MIN_JUMPS..=MAX_JUMPS).contains(&jumps), "{jumps} jumps");
        for pair in jump_times.windows(2) {
            assert_eq!(pair[1] - pair[0], i64::from(COOLDOWN_BETWEEN_JUMPS) + 1);
        }
    }
}
