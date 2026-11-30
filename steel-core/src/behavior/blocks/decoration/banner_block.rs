use std::sync::Weak;

use steel_macros::block_behavior;
use steel_math::{DEGREE_180, convert_to_rotation_segment};
use steel_registry::blocks::properties::{
    BlockStateProperties, Direction, EnumProperty, IntProperty,
};
use steel_registry::blocks::{BlockRef, block_state_ext::BlockStateExt};
use steel_registry::item_stack::ItemStack;
use steel_registry::vanilla_block_entity_types;
use steel_registry::vanilla_blocks;
use steel_registry::{DyeColor, REGISTRY};
use steel_utils::{BlockPos, BlockStateId, Downcast as _};

use crate::behavior::block::BlockEntityCreation;
use crate::behavior::{BlockBehavior, BlockPlaceContext};
use crate::block_entity::entities::BannerBlockEntity;
use crate::block_entity::{BLOCK_ENTITIES, SharedBlockEntity};
use crate::world::{LevelReader, ScheduledTickAccess, World};

const FACING: &EnumProperty<Direction> = &BlockStateProperties::HORIZONTAL_FACING;

/// Vanilla `AbstractBannerBlock.newBlockEntity`.
fn new_banner_block_entity(
    level: Weak<World>,
    pos: BlockPos,
    state: BlockStateId,
) -> BlockEntityCreation {
    BlockEntityCreation::from_registered_factory(BLOCK_ENTITIES.create(
        &vanilla_block_entity_types::BANNER,
        level,
        pos,
        state,
    ))
}

/// Vanilla `AbstractBannerBlock.getCloneItemStack`: the banner with all its components.
fn banner_clone_item_stack(block: BlockRef, block_entity: Option<SharedBlockEntity>) -> ItemStack {
    if let Some(banner) = block_entity
        .as_deref()
        .and_then(|entity| entity.downcast_ref::<BannerBlockEntity>())
    {
        return banner.get_item();
    }
    ItemStack::new(REGISTRY.items.by_block(block))
}

/// Vanilla `AbstractBannerBlock`, shared by standing and wall banners.
pub trait AbstractBannerBlock: Send + Sync {
    /// The banner's base dye color.
    fn color(&self) -> DyeColor;
}

/// Shared behavior for standing banner blocks
#[block_behavior]
pub struct BannerBlock {
    block: BlockRef,
    #[json_arg(
        r#enum = "DyeColor",
        json = "color",
        module = "steel_registry::dye_color"
    )]
    color: DyeColor,
}

const ROTATION_16: &IntProperty = &BlockStateProperties::ROTATION_16;

impl BannerBlock {
    /// Creates a new banner block behavior
    #[must_use]
    pub const fn new(block: BlockRef, color: DyeColor) -> Self {
        Self { block, color }
    }
}

impl AbstractBannerBlock for BannerBlock {
    fn color(&self) -> DyeColor {
        self.color
    }
}

impl BlockBehavior for BannerBlock {
    fn as_abstract_banner_block(&self) -> Option<&dyn AbstractBannerBlock> {
        Some(self)
    }

    fn new_block_entity(
        &self,
        level: Weak<World>,
        pos: BlockPos,
        state: BlockStateId,
    ) -> BlockEntityCreation {
        new_banner_block_entity(level, pos, state)
    }

    fn get_clone_item_stack(
        &self,
        block: BlockRef,
        _state: BlockStateId,
        block_entity: Option<SharedBlockEntity>,
        _include_data: bool,
    ) -> Option<ItemStack> {
        Some(banner_clone_item_stack(block, block_entity))
    }

    fn is_possible_to_respawn_in_this(&self, _state: BlockStateId) -> bool {
        true
    }

    fn can_survive(&self, _state: BlockStateId, world: &dyn LevelReader, pos: BlockPos) -> bool {
        world.get_block_state(pos.below()).is_solid()
    }

    fn update_shape(
        &self,
        state: BlockStateId,
        world: &dyn ScheduledTickAccess,
        pos: BlockPos,
        direction: Direction,
        _neighbor_pos: BlockPos,
        _neighbor_state: BlockStateId,
    ) -> BlockStateId {
        if direction == Direction::Down && !self.can_survive(state, world, pos) {
            return REGISTRY.blocks.get_default_state_id(&vanilla_blocks::AIR);
        }
        state
    }

    fn get_state_for_placement(&self, context: &BlockPlaceContext<'_>) -> Option<BlockStateId> {
        Some(self.block.default_state().set_value(
            ROTATION_16,
            convert_to_rotation_segment(context.rotation() + DEGREE_180),
        ))
    }
}

/// Shared behavior for wall banner blocks
#[block_behavior]
pub struct WallBannerBlock {
    block: BlockRef,
    #[json_arg(
        r#enum = "DyeColor",
        json = "color",
        module = "steel_registry::dye_color"
    )]
    color: DyeColor,
}

impl WallBannerBlock {
    /// Creates a new wall banner block behavior
    #[must_use]
    pub const fn new(block: BlockRef, color: DyeColor) -> Self {
        Self { block, color }
    }
}

impl AbstractBannerBlock for WallBannerBlock {
    fn color(&self) -> DyeColor {
        self.color
    }
}

impl BlockBehavior for WallBannerBlock {
    fn as_abstract_banner_block(&self) -> Option<&dyn AbstractBannerBlock> {
        Some(self)
    }

    fn new_block_entity(
        &self,
        level: Weak<World>,
        pos: BlockPos,
        state: BlockStateId,
    ) -> BlockEntityCreation {
        new_banner_block_entity(level, pos, state)
    }

    fn get_clone_item_stack(
        &self,
        block: BlockRef,
        _state: BlockStateId,
        block_entity: Option<SharedBlockEntity>,
        _include_data: bool,
    ) -> Option<ItemStack> {
        Some(banner_clone_item_stack(block, block_entity))
    }

    fn is_possible_to_respawn_in_this(&self, _state: BlockStateId) -> bool {
        true
    }

    fn can_survive(&self, state: BlockStateId, world: &dyn LevelReader, pos: BlockPos) -> bool {
        let facing = state.get_value(FACING);
        world
            .get_block_state(facing.opposite().relative(pos))
            .is_solid()
    }

    fn update_shape(
        &self,
        state: BlockStateId,
        world: &dyn ScheduledTickAccess,
        pos: BlockPos,
        direction: Direction,
        _neighbor_pos: BlockPos,
        _neighbor_state: BlockStateId,
    ) -> BlockStateId {
        let facing = state.get_value(FACING);
        if direction == facing.opposite() && !self.can_survive(state, world, pos) {
            return REGISTRY.blocks.get_default_state_id(&vanilla_blocks::AIR);
        }
        state
    }

    fn get_state_for_placement(&self, context: &BlockPlaceContext<'_>) -> Option<BlockStateId> {
        for direction in context.get_nearest_looking_directions() {
            if !direction.is_horizontal() {
                continue;
            }

            let state = self
                .block
                .default_state()
                .set_value(FACING, direction.opposite());
            if self.can_survive(state, context.world.as_ref(), context.place_pos()) {
                return Some(state);
            }
        }

        None
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use steel_registry::blocks::BlockRef;
    use steel_registry::data_components::components::{BannerPatternLayer, BannerPatternLayers};
    use steel_registry::data_components::vanilla_components::{BANNER_PATTERNS, CUSTOM_NAME};
    use steel_registry::item_stack::ItemStack;
    use steel_registry::{
        DyeColor, RegistryHolder, init_vanilla_registry, vanilla_banner_patterns, vanilla_blocks,
        vanilla_items,
    };
    use steel_utils::types::UpdateFlags;
    use steel_utils::{BlockPos, ChunkPos};
    use text_components::TextComponent;

    use steel_utils::Downcast as _;

    use crate::behavior::{BLOCK_BEHAVIORS, BlockLootContext, init_behaviors};
    use crate::block_entity::entities::BannerBlockEntity;
    use crate::block_entity::{BlockEntity, init_block_entities};
    use crate::test_support::{TestWorld, fresh_test_world, insert_ready_full_chunk};
    use crate::world::World;

    const POS: BlockPos = BlockPos::new(5, 64, 5);

    fn fixture(name: &'static str) -> TestWorld {
        init_vanilla_registry();
        init_behaviors();
        init_block_entities();
        let fixture = fresh_test_world(name);
        insert_ready_full_chunk(&fixture.world, ChunkPos::new(0, 0));
        assert!(fixture.world.set_block(
            POS.below(),
            vanilla_blocks::STONE.default_state(),
            UpdateFlags::UPDATE_ALL
        ));
        fixture
    }

    fn patterns() -> BannerPatternLayers {
        BannerPatternLayers::new(vec![
            BannerPatternLayer::new(
                RegistryHolder::reference(&vanilla_banner_patterns::CREEPER),
                DyeColor::Lime,
            ),
            BannerPatternLayer::new(
                RegistryHolder::reference(&vanilla_banner_patterns::BORDER),
                DyeColor::Black,
            ),
        ])
    }

    fn name() -> TextComponent {
        TextComponent::plain("Creeper Flag")
    }

    /// Places `block` and applies a patterned, named banner item to it, as placing
    /// that item does.
    fn place_decorated(world: &Arc<World>, block: BlockRef) {
        assert!(world.set_block(POS, block.default_state(), UpdateFlags::UPDATE_ALL));
        let mut item = ItemStack::new(&vanilla_items::WHITE_BANNER);
        item.set(BANNER_PATTERNS, patterns());
        item.set(CUSTOM_NAME, name());
        banner(world).apply_components_from_item_stack(&item);
    }

    fn banner(world: &World) -> Arc<dyn BlockEntity> {
        world.get_block_entity(POS).expect("banner block entity")
    }

    fn picked(world: &World, block: BlockRef) -> ItemStack {
        BLOCK_BEHAVIORS
            .get_behavior(block)
            .get_clone_item_stack(
                block,
                world.get_block_state(POS),
                world.get_block_entity(POS),
                false,
            )
            .expect("a banner item")
    }

    #[test]
    fn picking_a_banner_keeps_its_patterns_and_name() {
        let fixture = fixture("banner_pick");
        let world = &fixture.world;
        place_decorated(world, &vanilla_blocks::WHITE_BANNER);

        let item = picked(world, &vanilla_blocks::WHITE_BANNER);

        assert!(item.is(&vanilla_items::WHITE_BANNER));
        assert_eq!(item.get(BANNER_PATTERNS), Some(&patterns()));
        assert_eq!(item.get(CUSTOM_NAME), Some(&name()));
    }

    #[test]
    fn picking_a_wall_banner_gives_the_standing_banner_item_with_its_patterns() {
        let fixture = fixture("wall_banner_pick");
        let world = &fixture.world;
        place_decorated(world, &vanilla_blocks::WHITE_WALL_BANNER);

        let item = picked(world, &vanilla_blocks::WHITE_WALL_BANNER);

        assert!(item.is(&vanilla_items::WHITE_BANNER));
        assert_eq!(item.get(BANNER_PATTERNS), Some(&patterns()));
    }

    #[test]
    fn banner_patterns_and_name_are_saved_and_loaded() {
        let fixture = fixture("banner_nbt");
        let world = &fixture.world;
        place_decorated(world, &vanilla_blocks::WHITE_BANNER);

        let saved = banner(world).save_custom_only();
        assert!(saved.get("patterns").is_some(), "patterns are saved");
        assert!(
            saved.get("CustomName").is_some(),
            "the custom name is saved"
        );

        assert!(world.set_block(
            POS,
            vanilla_blocks::AIR.default_state(),
            UpdateFlags::UPDATE_ALL
        ));
        assert!(world.set_block(
            POS,
            vanilla_blocks::WHITE_BANNER.default_state(),
            UpdateFlags::UPDATE_ALL
        ));
        assert!(banner(world).load_with_owned_components(&saved).is_ok());

        let item = picked(world, &vanilla_blocks::WHITE_BANNER);
        assert_eq!(item.get(BANNER_PATTERNS), Some(&patterns()));
        assert_eq!(item.get(CUSTOM_NAME), Some(&name()));
    }

    #[test]
    fn a_plain_banner_saves_neither_patterns_nor_name() {
        let fixture = fixture("banner_plain_nbt");
        let world = &fixture.world;
        assert!(world.set_block(
            POS,
            vanilla_blocks::WHITE_BANNER.default_state(),
            UpdateFlags::UPDATE_ALL
        ));

        let saved = banner(world).save_custom_only();

        assert!(saved.get("patterns").is_none());
        assert!(saved.get("CustomName").is_none());
    }

    #[test]
    fn clients_receive_the_banner_patterns() {
        let fixture = fixture("banner_update_tag");
        let world = &fixture.world;
        place_decorated(world, &vanilla_blocks::WHITE_BANNER);

        let tag = banner(world)
            .get_update_tag()
            .expect("banners send their data to clients");

        assert!(tag.get("patterns").is_some());
    }

    #[test]
    fn breaking_a_banner_drops_it_with_its_patterns_and_name() {
        let fixture = fixture("banner_drop");
        let world = &fixture.world;
        place_decorated(world, &vanilla_blocks::WHITE_BANNER);

        let drops = BlockLootContext::new(world, POS).get_drops(world.get_block_state(POS));

        assert_eq!(drops.len(), 1);
        assert!(drops[0].is(&vanilla_items::WHITE_BANNER));
        assert_eq!(drops[0].get(BANNER_PATTERNS), Some(&patterns()));
        assert_eq!(drops[0].get(CUSTOM_NAME), Some(&name()));
    }

    #[test]
    fn banner_block_entities_take_their_base_color_from_the_block() {
        let fixture = fixture("banner_base_color");
        let world = &fixture.world;
        for (block, color) in [
            (&vanilla_blocks::LIME_BANNER, DyeColor::Lime),
            (&vanilla_blocks::BLACK_WALL_BANNER, DyeColor::Black),
        ] {
            assert!(world.set_block(POS, block.default_state(), UpdateFlags::UPDATE_ALL));
            let entity = banner(world);
            let banner = entity
                .downcast_ref::<BannerBlockEntity>()
                .expect("a banner block entity");
            assert_eq!(banner.get_base_color(), color);
        }
    }
}
