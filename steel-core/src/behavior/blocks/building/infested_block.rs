//! Vanilla `InfestedBlock` and `InfestedRotatedPillarBlock`: disguised host blocks
//! that release a silverfish when broken.
//!
//! Vanilla `InfestedRotatedPillarBlock.rotate` is not ported because Steel's block
//! behavior has no structure-rotation hook yet (the same gap as `RotatedPillarBlock`).

use std::sync::{Arc, LazyLock};

use rustc_hash::FxHashMap;
use steel_macros::block_behavior;
use steel_registry::blocks::BlockRef;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::item_stack::ItemStack;
use steel_registry::vanilla_enchantment_tags::EnchantmentTag;
use steel_registry::vanilla_entities;
use steel_registry::vanilla_game_rules::BLOCK_DROPS;
use steel_utils::locks::SyncRwLock;
use steel_utils::{BlockPos, BlockStateId, Identifier};

use super::RotatedPillarBlock;
use crate::behavior::block::BlockBehavior;
use crate::behavior::context::BlockPlaceContext;
use crate::enchantment_helper;
use crate::entity::{EntitySpawnError, add_spawned_entity, create_entity_instance};
use crate::world::World;

/// Maps a host block to the infested block disguised as it.
///
/// Populated by [`InfestedBlock::new`].
static BLOCK_BY_HOST_BLOCK: LazyLock<SyncRwLock<FxHashMap<Identifier, BlockRef>>> =
    LazyLock::new(|| SyncRwLock::new(FxHashMap::default()));

/// A block disguised as its host block that spawns a silverfish when broken.
///
/// Vanilla memoizes the host/infested state conversions; Steel copies the matching
/// properties directly, which yields the same states.
#[block_behavior]
pub struct InfestedBlock {
    block: BlockRef,
    #[json_arg(vanilla_blocks, json = "host_block")]
    host_block: BlockRef,
}

impl InfestedBlock {
    /// Creates infested block behavior and records the host → infested mapping.
    #[must_use]
    pub fn new(block: BlockRef, host_block: BlockRef) -> Self {
        BLOCK_BY_HOST_BLOCK
            .write()
            .insert(host_block.key.clone(), block);
        Self { block, host_block }
    }

    /// Whether some infested block disguises as `state`'s block.
    #[must_use]
    pub fn is_compatible_host_block(state: BlockStateId) -> bool {
        BLOCK_BY_HOST_BLOCK
            .read()
            .contains_key(&state.get_block().key)
    }

    /// The infested state disguised as `host_state`, keeping its properties.
    ///
    /// Returns `None` when `host_state` is not a [compatible host](Self::is_compatible_host_block).
    #[must_use]
    pub fn infested_state_by_host(host_state: BlockStateId) -> Option<BlockStateId> {
        let infested_block = BLOCK_BY_HOST_BLOCK
            .read()
            .get(&host_state.get_block().key)
            .copied()?;
        Some(
            infested_block
                .default_state()
                .with_properties_of(host_state),
        )
    }

    /// The host state `infested_state` disguises as, keeping its properties.
    #[must_use]
    pub fn host_state_by_infested(&self, infested_state: BlockStateId) -> BlockStateId {
        self.host_block
            .default_state()
            .with_properties_of(infested_state)
    }

    fn spawn_infestation(world: &Arc<World>, pos: BlockPos) {
        let position = pos.get_bottom_center();
        let silverfish =
            match create_entity_instance(world, &vanilla_entities::SILVERFISH, position) {
                Ok(silverfish) => silverfish,
                Err(EntitySpawnError::Peaceful) => return,
                Err(error) => {
                    log::warn!("Failed to create infestation silverfish at {pos:?}: {error:?}");
                    return;
                }
            };
        silverfish.snap_to(position, 0.0, 0.0);
        if add_spawned_entity(world, Arc::clone(&silverfish)).is_err() {
            return;
        }
        if let Some(mob) = silverfish.as_mob() {
            mob.spawn_anim();
        }
    }
}

impl BlockBehavior for InfestedBlock {
    fn get_state_for_placement(&self, _context: &BlockPlaceContext<'_>) -> Option<BlockStateId> {
        Some(self.block.default_state())
    }

    fn spawn_after_break(
        &self,
        _state: BlockStateId,
        world: &Arc<World>,
        pos: BlockPos,
        tool: &ItemStack,
        _drop_experience: bool,
    ) {
        if world.get_game_rule(&BLOCK_DROPS)
            && !enchantment_helper::has_tag(tool, &EnchantmentTag::PREVENTS_INFESTED_SPAWNS)
        {
            Self::spawn_infestation(world, pos);
        }
    }

    fn as_infested_block(&self) -> Option<&InfestedBlock> {
        Some(self)
    }
}

/// An infested pillar block (infested deepslate) that keeps its host's axis.
#[block_behavior]
pub struct InfestedRotatedPillarBlock {
    #[json_arg(vanilla_blocks, json = "host_block")]
    infested: InfestedBlock,
}

impl InfestedRotatedPillarBlock {
    /// Creates infested pillar behavior and records the host → infested mapping.
    #[must_use]
    pub fn new(block: BlockRef, host_block: BlockRef) -> Self {
        Self {
            infested: InfestedBlock::new(block, host_block),
        }
    }
}

impl BlockBehavior for InfestedRotatedPillarBlock {
    fn get_state_for_placement(&self, context: &BlockPlaceContext<'_>) -> Option<BlockStateId> {
        Some(RotatedPillarBlock::placement_state(
            self.infested.block,
            context,
        ))
    }

    fn spawn_after_break(
        &self,
        state: BlockStateId,
        world: &Arc<World>,
        pos: BlockPos,
        tool: &ItemStack,
        drop_experience: bool,
    ) {
        self.infested
            .spawn_after_break(state, world, pos, tool, drop_experience);
    }

    fn as_infested_block(&self) -> Option<&InfestedBlock> {
        Some(&self.infested)
    }
}

#[cfg(test)]
mod tests {
    use glam::DVec3;
    use steel_registry::blocks::properties::BlockStateProperties;
    use steel_registry::{
        init_vanilla_registry, vanilla_blocks, vanilla_game_rules, vanilla_items,
    };
    use steel_utils::axis::Axis;
    use steel_utils::types::UpdateFlags;
    use steel_utils::{ChunkPos, WorldAabb};

    use super::*;
    use crate::behavior::{BLOCK_BEHAVIORS, init_behaviors};
    use crate::entity::{SharedEntity, init_entities};
    use crate::test_support::{
        TestWorld, enchanted_item, fresh_test_world, insert_ready_full_chunk,
    };
    use crate::world::{ExplosionInteraction, ExplosionOptions};

    fn ready_world(name: &'static str, pos: BlockPos) -> TestWorld {
        init_vanilla_registry();
        init_behaviors();
        init_entities();
        let fixture = fresh_test_world(name);
        insert_ready_full_chunk(&fixture.world, ChunkPos::from_block_pos(pos));
        fixture
    }

    fn silverfish_in_block(world: &World, pos: BlockPos) -> Vec<SharedEntity> {
        let (x, y, z) = (f64::from(pos.x()), f64::from(pos.y()), f64::from(pos.z()));
        world.get_entities_in_aabb_matching(
            &WorldAabb::new(x, y, z, x + 1.0, y + 1.0, z + 1.0),
            |entity| entity.entity_type() == &vanilla_entities::SILVERFISH,
        )
    }

    #[test]
    fn host_and_infested_states_round_trip_keeping_the_pillar_axis() {
        init_vanilla_registry();
        init_behaviors();

        let stone = vanilla_blocks::STONE.default_state();
        let infested_stone = InfestedBlock::infested_state_by_host(stone);
        assert_eq!(
            infested_stone,
            Some(vanilla_blocks::INFESTED_STONE.default_state())
        );

        let axis = &BlockStateProperties::AXIS;
        let sideways_deepslate = vanilla_blocks::DEEPSLATE
            .default_state()
            .set_value(axis, Axis::X);
        let infested_deepslate = InfestedBlock::infested_state_by_host(sideways_deepslate)
            .expect("deepslate hosts infested deepslate");
        assert_eq!(
            infested_deepslate.get_block(),
            &vanilla_blocks::INFESTED_DEEPSLATE
        );
        assert_eq!(infested_deepslate.get_value(axis), Axis::X);

        let infested_pillar = BLOCK_BEHAVIORS
            .get_behavior(&vanilla_blocks::INFESTED_DEEPSLATE)
            .as_infested_block()
            .expect("infested deepslate extends InfestedBlock");
        assert_eq!(
            infested_pillar.host_state_by_infested(infested_deepslate),
            sideways_deepslate
        );

        let infested_stone_block = vanilla_blocks::INFESTED_STONE.default_state();
        assert!(
            !InfestedBlock::is_compatible_host_block(infested_stone_block),
            "infested blocks are not hosts themselves"
        );
        assert_eq!(
            InfestedBlock::infested_state_by_host(infested_stone_block),
            None
        );
    }

    #[test]
    fn breaking_spawns_a_silverfish_unless_silk_touch_or_block_drops_prevent_it() {
        let drop_pos = BlockPos::new(8, 64, 8);
        let fixture = ready_world("infested_block_spawn_after_break", drop_pos);
        let world = &fixture.world;
        let state = vanilla_blocks::INFESTED_COBBLESTONE.default_state();
        let behavior = BLOCK_BEHAVIORS.get_behavior(&vanilla_blocks::INFESTED_COBBLESTONE);

        world.drop_resources(state, drop_pos);
        let spawned = silverfish_in_block(world, drop_pos);
        let [silverfish] = spawned.as_slice() else {
            panic!("expected one silverfish, found {}", spawned.len());
        };
        assert_eq!(silverfish.position(), DVec3::new(8.5, 64.0, 8.5));

        let silk_touch_pos = drop_pos.offset(2, 0, 0);
        let silk_touch_pickaxe = enchanted_item(
            &vanilla_items::IRON_PICKAXE,
            Identifier::vanilla_static("silk_touch"),
            1,
        );
        behavior.spawn_after_break(state, world, silk_touch_pos, &silk_touch_pickaxe, true);
        assert!(silverfish_in_block(world, silk_touch_pos).is_empty());

        let no_drops_pos = drop_pos.offset(4, 0, 0);
        assert!(world.set_game_rule(&vanilla_game_rules::BLOCK_DROPS, false));
        behavior.spawn_after_break(state, world, no_drops_pos, &ItemStack::empty(), true);
        assert!(silverfish_in_block(world, no_drops_pos).is_empty());
    }

    #[test]
    fn exploding_spawns_a_silverfish_through_spawn_after_break() {
        let pos = BlockPos::new(8, 64, 8);
        let fixture = ready_world("infested_block_explosion", pos);
        let world = &fixture.world;
        assert!(world.set_block(
            pos,
            vanilla_blocks::INFESTED_DEEPSLATE.default_state(),
            UpdateFlags::UPDATE_ALL,
        ));

        world.explode(ExplosionOptions::new(
            pos.get_center(),
            1.0,
            ExplosionInteraction::Tnt,
        ));

        assert!(world.get_block_state(pos).is_air());
        assert_eq!(silverfish_in_block(world, pos).len(), 1);
    }
}
