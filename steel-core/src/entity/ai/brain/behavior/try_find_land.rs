use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::vanilla_fluid_tags::FluidTag;
use steel_utils::{BlockPos, Direction};

use super::{BehaviorBuilder, BehaviorContext, BehaviorControl, BlockPosTracker};
use super::{absent, registered};
use crate::behavior::{BLOCK_BEHAVIORS, BlockCollisionContext};
use crate::entity::PathfinderMob;
use crate::entity::ai::brain::memory::{self, WalkTarget};
use crate::world::{LevelReader as _, World};

/// Ticks between land searches.
const COOLDOWN_TICKS: i64 = 60;
const WALK_TARGET_CLOSE_ENOUGH_DIST: i32 = 1;

/// Walks out of water to the nearest spot it can stand on (vanilla `TryFindLand`).
pub struct TryFindLand;

impl TryFindLand {
    /// Searches `range` blocks around the body and walks there at `speed_modifier`.
    pub fn create<E: PathfinderMob>(range: i32, speed_modifier: f32) -> impl BehaviorControl<E> {
        let mut next_ok_start_time = 0_i64;
        BehaviorBuilder::create(
            (
                absent(&memory::ATTACK_TARGET),
                absent(&memory::WALK_TARGET),
                registered(&memory::LOOK_TARGET),
            ),
            move |ctx: &BehaviorContext<'_, E>, (_attack_target, walk_target, look_target)| {
                let body_pos = ctx.body.block_position();
                if !ctx
                    .world
                    .get_block_state(body_pos)
                    .get_fluid_state()
                    .fluid_id
                    .has_tag(&FluidTag::WATER)
                {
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
                    .find(|pos| {
                        let state = ctx.world.get_block_state(*pos);
                        state.get_fluid_state().is_empty()
                            && Self::can_stand_on(ctx.world, *pos, collision)
                    });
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

    fn can_stand_on(world: &World, pos: BlockPos, collision: BlockCollisionContext) -> bool {
        let state = world.get_block_state(pos);
        let below = pos.below();
        BLOCK_BEHAVIORS
            .get_behavior(state.get_block())
            .get_collision_shape(state, world, pos, collision)
            .is_empty()
            && world.is_face_sturdy(world.get_block_state(below), below, Direction::Up)
    }
}
