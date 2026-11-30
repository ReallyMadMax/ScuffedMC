use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_utils::{BlockPos, Identifier};

use super::{BehaviorBuilder, BehaviorContext, BehaviorControl, BlockPosTracker};
use super::{absent, registered};
use crate::behavior::BlockStateBehaviorExt as _;
use crate::entity::PathfinderMob;
use crate::entity::ai::brain::memory::{self, WalkTarget};
use crate::world::World;

/// Ticks between searches.
const COOLDOWN_TICKS: i64 = 40;
/// Vanilla's `20 + 2`: how long a search started during the cooldown pushes it back.
const COOLDOWN_EXTENSION_TICKS: i64 = 22;
/// Fluid this close to the body is only a fallback when none is open to the air.
const TOO_CLOSE_DISTANCE: f64 = 1.5;
const WALK_TARGET_CLOSE_ENOUGH_DIST: i32 = 0;

/// Walks to nearby fluid of a tag, preferring fluid open to the air (vanilla
/// `TryFindLiquid`).
pub struct TryFindLiquid;

impl TryFindLiquid {
    /// Searches `range` blocks around the body for `fluid_tag` and walks there at
    /// `speed_modifier`.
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
                    next_ok_start_time = ctx.game_time + COOLDOWN_EXTENSION_TICKS;
                    return true;
                }

                if let Some(target) = Self::find_liquid(ctx, body_pos, range, &fluid_tag) {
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

    /// The first liquid block in manhattan order with air above it, else the first one not
    /// right beside the body.
    fn find_liquid<E: PathfinderMob>(
        ctx: &BehaviorContext<'_, E>,
        body_pos: BlockPos,
        range: i32,
        fluid_tag: &Identifier,
    ) -> Option<BlockPos> {
        let mut found = None;
        let candidates = body_pos
            .within_manhattan(range, range, range)
            .filter(|pos| pos.x() != body_pos.x() || pos.z() != body_pos.z())
            .filter(|pos| {
                let state = ctx.world.get_block_state(*pos);
                state.is_liquid_block() && Self::is_fluid(ctx.world, *pos, fluid_tag)
            });
        for pos in candidates {
            if ctx.world.get_block_state(pos.above()).is_air() {
                return Some(pos);
            }
            if found.is_none()
                && !pos.closer_to_center_than(ctx.body.position(), TOO_CLOSE_DISTANCE)
            {
                found = Some(pos);
            }
        }
        found
    }

    fn is_fluid(world: &World, pos: BlockPos, fluid_tag: &Identifier) -> bool {
        world
            .get_block_state(pos)
            .get_fluid_state()
            .fluid_id
            .has_tag(fluid_tag)
    }
}
