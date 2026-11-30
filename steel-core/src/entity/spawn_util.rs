//! Vanilla `SpawnUtil`: spawning a mob on a random surface near a position.

use std::sync::Arc;

use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::shapes::{VoxelShape, is_face_full};
use steel_registry::entity_type::EntityTypeRef;
use steel_registry::vanilla_block_tags::BlockTag;
use steel_registry::vanilla_blocks;
use steel_utils::random::Random as _;
use steel_utils::random::legacy_random::LegacyRandom;
use steel_utils::{BlockPos, BlockStateId, Direction};

use crate::behavior::{BLOCK_BEHAVIORS, BlockCollisionContext};
use crate::entity::{
    EntitySpawnPlacement, EntitySpawnReason, EntitySpawnRequest, SharedEntity,
    create_spawned_entity,
};
use crate::fluid::get_fluid_state_from_block;
use crate::physics::{WorldCollisionProvider, has_collision};
use crate::world::World;

/// Offset from a block's corner to its center along a horizontal axis.
const BLOCK_CENTER_OFFSET: f64 = 0.5;

/// Vanilla `SpawnUtil.Strategy`: whether a mob may stand on `state` at `pos`, given the
/// `above_state` at `above_pos` it would occupy.
#[derive(Clone, Copy)]
pub(crate) struct SpawnStrategy(fn(&World, BlockPos, BlockStateId, BlockPos, BlockStateId) -> bool);

impl SpawnStrategy {
    /// On a full top face, under a block without collision.
    pub(crate) const ON_TOP_OF_COLLIDER: Self =
        Self(|world, pos, state, above_pos, above_state| {
            Self::collision_shape(world, above_pos, above_state).is_empty()
                && is_face_full(Self::collision_shape(world, pos, state), Direction::Up)
        });

    /// On a full top face that is not leaves, under a block without collision.
    pub(crate) const ON_TOP_OF_COLLIDER_NO_LEAVES: Self =
        Self(|world, pos, state, above_pos, above_state| {
            Self::collision_shape(world, above_pos, above_state).is_empty()
                && !state.get_block().has_tag(&BlockTag::LEAVES)
                && is_face_full(Self::collision_shape(world, pos, state), Direction::Up)
        });

    /// Vanilla `LEGACY_IRON_GOLEM`: a solid block (or powder snow) that is no glass,
    /// leaves or other light or fragile block, under air or liquid.
    ///
    /// Vanilla's `StainedGlassBlock` and `StainedGlassPaneBlock` checks are the
    /// blocks with a beacon beam color (vanilla `BeaconBeamBlock`), and its
    /// `LeavesBlock` check is the `leaves` tag, which lists every leaves block.
    pub(crate) const LEGACY_IRON_GOLEM: Self =
        Self(|_world, _pos, state, _above_pos, above_state| {
            let block = state.get_block();
            let excluded = [
                &vanilla_blocks::COBWEB,
                &vanilla_blocks::CACTUS,
                &vanilla_blocks::GLASS_PANE,
                &vanilla_blocks::CONDUIT,
                &vanilla_blocks::ICE,
                &vanilla_blocks::TNT,
                &vanilla_blocks::GLOWSTONE,
                &vanilla_blocks::BEACON,
                &vanilla_blocks::SEA_LANTERN,
                &vanilla_blocks::FROSTED_ICE,
                &vanilla_blocks::TINTED_GLASS,
                &vanilla_blocks::GLASS,
            ];
            if excluded.into_iter().any(|excluded| block == excluded)
                || BLOCK_BEHAVIORS
                    .get_behavior(block)
                    .beacon_beam_color(state)
                    .is_some()
                || block.has_tag(&BlockTag::LEAVES)
            {
                return false;
            }
            let above_is_open =
                above_state.is_air() || !get_fluid_state_from_block(above_state).is_empty();
            above_is_open && (state.is_solid() || block == &vanilla_blocks::POWDER_SNOW)
        });

    fn can_spawn_on(
        self,
        world: &World,
        pos: BlockPos,
        state: BlockStateId,
        above_pos: BlockPos,
        above_state: BlockStateId,
    ) -> bool {
        (self.0)(world, pos, state, above_pos, above_state)
    }

    /// The block's collision shape under an empty collision context.
    fn collision_shape(world: &World, pos: BlockPos, state: BlockStateId) -> VoxelShape {
        BLOCK_BEHAVIORS
            .get_behavior(state.get_block())
            .get_collision_shape(state, world, pos, BlockCollisionContext::empty())
    }
}

/// Vanilla `SpawnUtil`.
pub(crate) struct SpawnUtil;

impl SpawnUtil {
    /// Tries `spawn_attempts` random columns within `spawn_range_xz` of `start`, each scanned
    /// `spawn_range_y` blocks up and down for a surface `strategy` accepts, and spawns the first
    /// mob whose spawn rules and obstruction checks pass.
    #[expect(
        clippy::too_many_arguments,
        reason = "mirrors vanilla SpawnUtil.trySpawnMob"
    )]
    pub(crate) fn try_spawn_mob(
        entity_type: EntityTypeRef,
        spawn_reason: EntitySpawnReason,
        world: &Arc<World>,
        start: BlockPos,
        spawn_attempts: i32,
        spawn_range_xz: i32,
        spawn_range_y: i32,
        strategy: SpawnStrategy,
        check_collisions: bool,
    ) -> Option<SharedEntity> {
        let mut random = LegacyRandom::from_seed(rand::random());
        for _ in 0..spawn_attempts {
            let dx = random.next_i32_between(-spawn_range_xz, spawn_range_xz);
            let dz = random.next_i32_between(-spawn_range_xz, spawn_range_xz);
            let search_pos = start.offset(dx, spawn_range_y, dz);
            if !world.is_block_within_world_border(search_pos) {
                continue;
            }
            let Some(spawn_pos) =
                Self::move_to_possible_spawn_position(world, spawn_range_y, search_pos, strategy)
            else {
                continue;
            };
            if check_collisions
                && has_collision(
                    &WorldCollisionProvider::new(world),
                    entity_type.spawn_aabb(
                        f64::from(spawn_pos.x()) + BLOCK_CENTER_OFFSET,
                        f64::from(spawn_pos.y()),
                        f64::from(spawn_pos.z()) + BLOCK_CENTER_OFFSET,
                    ),
                )
            {
                continue;
            }

            let request = EntitySpawnRequest {
                entity_type,
                placement: EntitySpawnPlacement::Block {
                    pos: spawn_pos,
                    try_move_down: false,
                    moved_up: false,
                },
                reason: spawn_reason,
                finalize_spawn: true,
                play_ambient_sound: true,
                item_stack: None,
                user_is_operator: false,
            };
            let Ok(entity) = create_spawned_entity(world, request) else {
                continue;
            };
            let Some(mob) = entity.as_mob() else {
                continue;
            };
            if !mob.check_spawn_rules(world, spawn_reason) || !mob.check_spawn_obstruction(world) {
                continue;
            }
            // Vanilla's insertion cannot fail here because it loads the chunk it scanned;
            // Steel's can for an unloaded chunk, which counts as a failed attempt.
            if world
                .try_add_fresh_entity_with_passengers(Arc::clone(&entity))
                .is_err()
            {
                continue;
            }
            mob.play_ambient_sound();
            return Some(entity);
        }
        None
    }

    /// Scans down from `search_pos` through `2 * spawn_range_y + 1` blocks for a surface
    /// `strategy` accepts, returning the position above it.
    fn move_to_possible_spawn_position(
        world: &World,
        spawn_range_y: i32,
        mut search_pos: BlockPos,
        strategy: SpawnStrategy,
    ) -> Option<BlockPos> {
        let mut above_state = world.get_block_state(search_pos);
        for _ in -spawn_range_y..=spawn_range_y {
            search_pos = search_pos.below();
            let above_pos = search_pos.above();
            let current_state = world.get_block_state(search_pos);
            if strategy.can_spawn_on(world, search_pos, current_state, above_pos, above_state) {
                return Some(above_pos);
            }
            above_state = current_state;
        }
        None
    }
}
