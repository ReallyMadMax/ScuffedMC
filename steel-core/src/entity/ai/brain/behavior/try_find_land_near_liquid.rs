use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_utils::{BlockPos, Direction, Identifier};

use super::{BehaviorBuilder, BehaviorContext, BehaviorControl, BlockPosTracker};
use super::{absent, registered};
use crate::behavior::{BLOCK_BEHAVIORS, BlockCollisionContext};
use crate::entity::PathfinderMob;
use crate::entity::ai::brain::memory::{self, WalkTarget};
use crate::world::World;

/// Ticks between searches.
const COOLDOWN_TICKS: i64 = 40;
const WALK_TARGET_CLOSE_ENOUGH_DIST: i32 = 0;
const HORIZONTAL_DIRECTIONS: [Direction; 4] = [
    Direction::North,
    Direction::East,
    Direction::South,
    Direction::West,
];

/// Walks to a spot on land beside a fluid of a tag (vanilla `TryFindLandNearLiquid`).
pub struct TryFindLandNearLiquid;

impl TryFindLandNearLiquid {
    /// Searches `range` blocks around the body for land next to `fluid_tag` and walks there
    /// at `speed_modifier`.
    pub fn create<E: PathfinderMob>(
        range: i32,
        speed_modifier: f32,
        fluid_tag: Identifier,
    ) -> impl BehaviorControl<E> {
        let mut next_ok_start_time = 0_i64;
        BehaviorBuilder::create(
            (
                absent(&memory::ATTACK_TARGET),
                absent(&memory::WALK_TARGET),
                registered(&memory::LOOK_TARGET),
            ),
            move |ctx: &BehaviorContext<'_, E>, (_attack_target, walk_target, look_target)| {
                let body_pos = ctx.body.block_position();
                if Self::is_fluid(ctx.world, body_pos, &fluid_tag) {
                    return false;
                }
                if ctx.game_time < next_ok_start_time {
                    next_ok_start_time = ctx.game_time + COOLDOWN_TICKS;
                    return true;
                }

                let collision =
                    BlockCollisionContext::entity(ctx.body.position().y, ctx.body.is_descending());
                let land = body_pos
                    .within_manhattan(range, range, range)
                    .filter(|pos| pos.x() != body_pos.x() || pos.z() != body_pos.z())
                    .find(|pos| Self::is_land_near_fluid(ctx.world, *pos, collision, &fluid_tag));
                if let Some(target) = land {
                    let brain = ctx.brain();
                    look_target.set(brain, BlockPosTracker::new(target).into());
                    walk_target.set(
                        brain,
                        WalkTarget::to_block(target, speed_modifier, WALK_TARGET_CLOSE_ENOUGH_DIST),
                    );
                }
                next_ok_start_time = ctx.game_time + COOLDOWN_TICKS;
                true
            },
        )
    }

    fn is_fluid(world: &World, pos: BlockPos, fluid_tag: &Identifier) -> bool {
        world
            .get_block_state(pos)
            .get_fluid_state()
            .fluid_id
            .has_tag(fluid_tag)
    }

    fn is_land_near_fluid(
        world: &World,
        pos: BlockPos,
        collision: BlockCollisionContext,
        fluid_tag: &Identifier,
    ) -> bool {
        let collision_shape = |at: BlockPos| {
            let state = world.get_block_state(at);
            BLOCK_BEHAVIORS
                .get_behavior(state.get_block())
                .get_collision_shape(state, world, pos, collision)
        };
        if !collision_shape(pos).is_empty() || collision_shape(pos.below()).is_empty() {
            return false;
        }

        HORIZONTAL_DIRECTIONS.into_iter().any(|direction| {
            let side = pos.relative(direction);
            world.get_block_state(side).is_air() && Self::is_fluid(world, side.below(), fluid_tag)
        })
    }
}
