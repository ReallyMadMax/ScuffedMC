//! Brewing stand block behavior.

use std::sync::{Arc, Weak};

use steel_macros::block_behavior;
use steel_protocol::packets::game::SoundSource;
use steel_registry::block_entity_type::BlockEntityTypeRef;
use steel_registry::blocks::BlockRef;
use steel_registry::{sound_events, vanilla_block_entity_types, vanilla_custom_stats};
use steel_utils::{BlockPos, BlockStateId, Direction, Downcast as _, translations};

use crate::behavior::block::{BlockBehavior, BlockEntityCreation};
use crate::behavior::{BlockHitResult, BlockPlaceContext, InteractionResult, InventoryAccess};
use crate::block_entity::entities::BrewingStandBlockEntity;
use crate::block_entity::{BLOCK_ENTITIES, BlockEntityTicker};
use crate::entity::Entity as _;
use crate::entity::ai::path::PathComputationType;
use crate::inventory::container::calculate_redstone_signal_from_containers;
use crate::inventory::lock::{ContainerLockGuard, ContainerRef};
use crate::inventory::menu::kinds::brewing_stand;
use crate::nameable::Nameable as _;
use crate::player::Player;
use crate::world::World;

const LOCKED_SOUND_VOLUME: f32 = 1.0;
const LOCKED_SOUND_PITCH: f32 = 1.0;

/// Vanilla `BrewingStandBlock`.
#[block_behavior]
pub struct BrewingStandBlock {
    block: BlockRef,
}

impl BrewingStandBlock {
    /// Creates brewing stand behavior.
    #[must_use]
    pub const fn new(block: BlockRef) -> Self {
        Self { block }
    }

    /// Vanilla `player.openMenu(brewingStand)`, including `BaseContainerBlockEntity`'s lock check.
    fn open(world: &Arc<World>, pos: BlockPos, player: &Player) {
        let Some(block_entity) = world.get_block_entity(pos) else {
            return;
        };
        let Some(stand) = block_entity.downcast_ref::<BrewingStandBlockEntity>() else {
            return;
        };
        let title = stand.name();
        if !stand.can_open(player) {
            if !player.is_spectator() {
                player.send_overlay_message(
                    &translations::CONTAINER_IS_LOCKED
                        .message([title])
                        .component(),
                );
                world.play_sound_at(
                    &sound_events::BLOCK_CHEST_LOCKED,
                    SoundSource::Blocks,
                    pos.get_center(),
                    LOCKED_SOUND_VOLUME,
                    LOCKED_SOUND_PITCH,
                    None,
                );
            }
            return;
        }
        let Some(container) = ContainerRef::from_block_entity(Arc::clone(&block_entity)) else {
            return;
        };
        let inventory = Arc::clone(&player.inventory);
        player.open_menu(title, move |context| {
            brewing_stand(inventory, context.container_id, container)
        });
    }
}

impl BlockBehavior for BrewingStandBlock {
    fn get_state_for_placement(&self, _context: &BlockPlaceContext<'_>) -> Option<BlockStateId> {
        Some(self.block.default_state())
    }

    fn new_block_entity(
        &self,
        level: Weak<World>,
        pos: BlockPos,
        state: BlockStateId,
    ) -> BlockEntityCreation {
        BlockEntityCreation::from_registered_factory(BLOCK_ENTITIES.create(
            &vanilla_block_entity_types::BREWING_STAND,
            level,
            pos,
            state,
        ))
    }

    fn get_block_entity_ticker(
        &self,
        _world: &Arc<World>,
        _state: BlockStateId,
        block_entity_type: BlockEntityTypeRef,
    ) -> Option<BlockEntityTicker> {
        BlockEntityTicker::for_matching_entity_tick(
            block_entity_type,
            &vanilla_block_entity_types::BREWING_STAND,
        )
    }

    fn use_without_item(
        &self,
        _state: BlockStateId,
        world: &Arc<World>,
        pos: BlockPos,
        player: &Player,
        _hit_result: &BlockHitResult,
        _inv: &mut InventoryAccess,
    ) -> InteractionResult {
        Self::open(world, pos, player);
        player.award_custom_stat(&vanilla_custom_stats::INTERACT_WITH_BREWINGSTAND);
        InteractionResult::Success
    }

    /// Vanilla `Containers.updateNeighboursAfterDestroy`.
    fn affect_neighbors_after_removal(
        &self,
        _state: BlockStateId,
        world: &Arc<World>,
        pos: BlockPos,
        _moved: bool,
    ) {
        world.update_neighbor_for_output_signal(pos, self.block);
    }

    fn has_analog_output_signal(&self, _state: BlockStateId) -> bool {
        true
    }

    /// Vanilla `AbstractContainerMenu.getRedstoneSignalFromBlockEntity`.
    fn get_analog_output_signal(
        &self,
        _state: BlockStateId,
        world: &World,
        pos: BlockPos,
        _direction: Direction,
    ) -> i32 {
        let Some(container) = world
            .get_block_entity(pos)
            .and_then(ContainerRef::from_block_entity)
        else {
            return 0;
        };
        let Ok(guard) = ContainerLockGuard::lock_all(&[&container]) else {
            return 0;
        };
        calculate_redstone_signal_from_containers(guard.get(container.container_id()))
    }

    fn is_pathfindable(&self, _state: BlockStateId, _kind: PathComputationType) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use steel_registry::blocks::block_state_ext::BlockStateExt as _;
    use steel_registry::blocks::properties::BlockStateProperties;
    use steel_registry::data_components::components::PotionContents;
    use steel_registry::data_components::vanilla_components::POTION_CONTENTS;
    use steel_registry::item_stack::ItemStack;
    use steel_registry::{
        RegistryReference, init_vanilla_registry, potion::Potion, stat::vanilla_stat_types,
        vanilla_blocks, vanilla_custom_stats, vanilla_items, vanilla_potions,
    };
    use steel_utils::{ChunkPos, types::UpdateFlags};

    use super::*;
    use crate::behavior::init_behaviors;
    use crate::block_entity::entities::{FUEL_SLOT, INGREDIENT_SLOT};
    use crate::block_entity::{SharedBlockEntity, init_block_entities};
    use crate::inventory::click::Click;
    use crate::inventory::container::Container as _;
    use crate::test_support::{
        TestPlayerBuilder, TestWorld, fresh_test_world, insert_ready_full_chunk, use_block,
    };

    const POS: BlockPos = BlockPos::new(5, 64, 5);
    /// Vanilla brew duration at speed multiplier one.
    const BREW_TICKS: usize = 400;
    /// Menu index of the first main-inventory slot (player inventory index 9).
    const FIRST_MAIN_SLOT: usize = 5;
    const FIRST_MAIN_INVENTORY_INDEX: usize = 9;

    fn fixture(name: &'static str) -> TestWorld {
        init_vanilla_registry();
        init_behaviors();
        init_block_entities();
        let fixture = fresh_test_world(name);
        insert_ready_full_chunk(&fixture.world, ChunkPos::from_block_pos(POS));
        assert!(fixture.world.set_block(
            POS,
            vanilla_blocks::BREWING_STAND.default_state(),
            UpdateFlags::UPDATE_NONE
        ));
        fixture
    }

    fn potion(potion: &'static Potion) -> ItemStack {
        let mut stack = ItemStack::new(&vanilla_items::POTION);
        stack.set(
            POTION_CONTENTS,
            PotionContents::new(Some(RegistryReference::new(potion)), None, Vec::new(), None),
        );
        stack
    }

    fn stand(world: &World) -> SharedBlockEntity {
        world.get_block_entity(POS).expect("brewing stand entity")
    }

    fn set_slot(world: &World, slot: usize, stack: ItemStack) {
        let container = stand(world).container_ref().expect("container");
        let mut guard = ContainerLockGuard::lock_all(&[&container]).expect("lock");
        assert!(guard.set_item(container.container_id(), slot, stack));
    }

    fn slot(world: &World, slot: usize) -> ItemStack {
        let container = stand(world).container_ref().expect("container");
        let guard = ContainerLockGuard::lock_all(&[&container]).expect("lock");
        guard
            .get(container.container_id())
            .expect("container")
            .get_item(slot)
            .clone()
    }

    fn tick(world: &Arc<World>, times: usize) {
        let stand = stand(world);
        for _ in 0..times {
            stand.tick(world);
        }
    }

    fn holds(stack: &ItemStack, expected: &'static Potion) -> bool {
        stack.get(POTION_CONTENTS).and_then(PotionContents::potion)
            == Some(RegistryReference::new(expected))
    }

    #[test]
    fn nether_wart_brews_awkward_potions_after_four_hundred_ticks() {
        let fixture = fixture("brewing_stand_brew");
        let world = &fixture.world;
        set_slot(world, 0, potion(&vanilla_potions::WATER));
        set_slot(world, 2, potion(&vanilla_potions::WATER));
        set_slot(
            world,
            INGREDIENT_SLOT,
            ItemStack::with_count(&vanilla_items::NETHER_WART, 2),
        );
        set_slot(
            world,
            FUEL_SLOT,
            ItemStack::with_count(&vanilla_items::BLAZE_POWDER, 2),
        );

        tick(world, BREW_TICKS);
        assert!(
            holds(&slot(world, 0), &vanilla_potions::WATER),
            "not yet brewed"
        );
        assert_eq!(
            slot(world, FUEL_SLOT).count(),
            1,
            "one blaze powder refuels"
        );

        tick(world, 1);
        assert!(holds(&slot(world, 0), &vanilla_potions::AWKWARD));
        assert!(slot(world, 1).is_empty());
        assert!(holds(&slot(world, 2), &vanilla_potions::AWKWARD));
        assert_eq!(slot(world, INGREDIENT_SLOT).count(), 1);
    }

    #[test]
    fn removing_the_reagent_cancels_the_brew() {
        let fixture = fixture("brewing_stand_cancel");
        let world = &fixture.world;
        set_slot(world, 0, potion(&vanilla_potions::WATER));
        set_slot(
            world,
            INGREDIENT_SLOT,
            ItemStack::new(&vanilla_items::NETHER_WART),
        );
        set_slot(
            world,
            FUEL_SLOT,
            ItemStack::new(&vanilla_items::BLAZE_POWDER),
        );
        tick(world, 10);

        set_slot(world, INGREDIENT_SLOT, ItemStack::empty());
        tick(world, BREW_TICKS);

        assert!(holds(&slot(world, 0), &vanilla_potions::WATER));
    }

    #[test]
    fn bottle_slots_publish_has_bottle_states() {
        let fixture = fixture("brewing_stand_bottles");
        let world = &fixture.world;
        set_slot(world, 1, potion(&vanilla_potions::WATER));

        tick(world, 1);

        let state = world.get_block_state(POS);
        assert!(!state.get_value(&BlockStateProperties::HAS_BOTTLE_0));
        assert!(state.get_value(&BlockStateProperties::HAS_BOTTLE_1));
        assert!(!state.get_value(&BlockStateProperties::HAS_BOTTLE_2));
    }

    #[test]
    fn hopper_faces_and_placement_rules_match_vanilla() {
        let fixture = fixture("brewing_stand_faces");
        let world = &fixture.world;
        let container = stand(world).container_ref().expect("container");
        let guard = ContainerLockGuard::lock_all(&[&container]).expect("lock");
        let stand = guard.get(container.container_id()).expect("container");

        assert_eq!(
            stand.slots_for_face(Direction::Up),
            Some(&[INGREDIENT_SLOT][..])
        );
        assert_eq!(
            stand.slots_for_face(Direction::Down),
            Some(&[0, 1, 2, 3][..])
        );
        assert_eq!(
            stand.slots_for_face(Direction::North),
            Some(&[0, 1, 2, 4][..])
        );
        assert!(stand.can_place_item(FUEL_SLOT, &ItemStack::new(&vanilla_items::BLAZE_POWDER)));
        assert!(!stand.can_place_item(FUEL_SLOT, &ItemStack::new(&vanilla_items::COAL)));
        assert!(stand.can_place_item(0, &ItemStack::new(&vanilla_items::GLASS_BOTTLE)));
        assert!(!stand.can_place_item(0, &ItemStack::new(&vanilla_items::STONE)));
        assert!(!stand.can_take_item_through_face(
            INGREDIENT_SLOT,
            &ItemStack::new(&vanilla_items::NETHER_WART),
            Direction::Down
        ));
        assert!(stand.can_take_item_through_face(
            INGREDIENT_SLOT,
            &ItemStack::new(&vanilla_items::GLASS_BOTTLE),
            Direction::Down
        ));
    }

    #[test]
    fn using_opens_the_menu_and_quick_move_routes_fuel_reagents_and_potions() {
        let fixture = fixture("brewing_stand_menu");
        let world = &fixture.world;
        let player = TestPlayerBuilder::new(Arc::clone(world), "Brewer", 1).build();
        player.set_client_loaded(true);

        use_block(world, POS, &player);
        assert!(player.has_container_open());
        let interacted =
            vanilla_stat_types::CUSTOM.get(&vanilla_custom_stats::INTERACT_WITH_BREWINGSTAND);
        assert!(
            player
                .stats()
                .into_iter()
                .any(|(stat, count)| stat == interacted && count == 1)
        );
        player.do_close_container();

        let container = stand(world).container_ref().expect("container");
        let mut menu = brewing_stand(Arc::clone(&player.inventory), 1, container);
        for (offset, stack) in [
            ItemStack::new(&vanilla_items::BLAZE_POWDER),
            ItemStack::new(&vanilla_items::NETHER_WART),
            ItemStack::with_count(&vanilla_items::POTION, 1),
        ]
        .into_iter()
        .enumerate()
        {
            player
                .inventory
                .lock()
                .set_item(FIRST_MAIN_INVENTORY_INDEX + offset, stack);
            menu.clicked(
                Click::QuickMove {
                    slot: FIRST_MAIN_SLOT + offset,
                },
                &player,
            );
        }

        assert!(slot(world, FUEL_SLOT).is(&vanilla_items::BLAZE_POWDER));
        assert!(slot(world, INGREDIENT_SLOT).is(&vanilla_items::NETHER_WART));
        assert!(slot(world, 0).is(&vanilla_items::POTION));
    }
}
