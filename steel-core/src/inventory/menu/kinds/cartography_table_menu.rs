//! Cartography table menu.
use std::sync::Arc;

use smallvec::{SmallVec, smallvec};

use steel_registry::data_components::vanilla_components::MAP_ID;
use steel_registry::{item_stack::ItemStack, vanilla_blocks, vanilla_menu_types};
use steel_utils::{
    BlockPos,
    locks::{IntoShared, Shared},
};

use crate::{
    inventory::{
        container::{ResultContainer, SimpleContainer},
        prelude::*,
        slots::{
            CARTOGRAPHY_ADDITIONAL_SLOT, CARTOGRAPHY_MAP_SLOT, CartographyResultHandler,
            is_additional_item,
        },
    },
    player::player_inventory::{PlayerInventory, Prediction},
    world::World,
};

const INPUT_SLOT_COUNT: usize = 2;

/// Builds the cartography table menu.
#[must_use]
pub fn cartography_table(
    inventory: Shared<PlayerInventory>,
    container_id: u8,
    pos: BlockPos,
    world: &Arc<World>,
) -> Menu {
    let input_container = SimpleContainer::new(INPUT_SLOT_COUNT).into_shared();
    let result_container = ResultContainer::new().into_shared();
    let handler = Arc::new(CartographyResultHandler::new(
        Arc::clone(&input_container),
        Arc::clone(&result_container),
        pos,
        Arc::clone(world),
    ));

    let mut builder = MenuBuilder::new(&vanilla_menu_types::CARTOGRAPHY_TABLE, container_id);
    let input = builder.section_all_with(
        &input_container,
        SectionKind::restricted(|index, stack| match index {
            CARTOGRAPHY_MAP_SLOT => stack.has(MAP_ID),
            _ => is_additional_item(stack),
        }),
    );
    let result = builder.post_processed_result_slot(Arc::clone(&handler));
    let player = builder.player_inventory(&inventory);

    // The result and player inventory shift-click through `CartographyTableKind::quick_move`.
    builder.route(input, player.all(), FillDirection::Forward);
    builder.drain(input);

    builder.build(CartographyTableKind {
        handler,
        input_container,
        result_container,
        block_pos: pos,
        world: Arc::clone(world),
        input,
        result,
        player,
    })
}

/// Per-menu cartography table state.
pub struct CartographyTableKind {
    handler: Arc<CartographyResultHandler>,
    input_container: Shared<SimpleContainer>,
    result_container: Shared<ResultContainer>,
    block_pos: BlockPos,
    world: Arc<World>,
    input: Section,
    result: Section,
    player: PlayerInventorySections,
}

// SAFETY: This Steel-owned key uniquely identifies the concrete menu kind
// within the process.
unsafe impl steel_utils::DowncastType for CartographyTableKind {
    const TYPE_KEY: steel_utils::DowncastTypeKey =
        steel_utils::DowncastTypeKey::new("steel:menu/cartography_table");
}

impl CartographyTableKind {
    /// The slot range vanilla shift-clicks `stack` into from player inventory slot
    /// `slot_index`.
    fn player_slot_destination(&self, stack: &ItemStack, slot_index: usize) -> (usize, usize) {
        let input_slot = |slot| {
            let start = self.input.start() + slot;
            (start, start + 1)
        };
        if stack.has(MAP_ID) {
            return input_slot(CARTOGRAPHY_MAP_SLOT);
        }
        if is_additional_item(stack) {
            return input_slot(CARTOGRAPHY_ADDITIONAL_SLOT);
        }
        let section = if self.player.main().contains(slot_index) {
            self.player.hotbar()
        } else {
            self.player.main()
        };
        (section.start(), section.end())
    }

    /// Vanilla `quickMoveStack` for a player inventory slot.
    fn quick_move_player_slot(
        &self,
        behavior: &MenuBehavior,
        guard: &mut ContainerLockGuard,
        slot_index: usize,
        player: &Player,
    ) -> ItemStack {
        let clicked = behavior.slots()[slot_index].get_item(guard).clone();
        if clicked.is_empty() {
            return ItemStack::empty();
        }
        let (start, end) = self.player_slot_destination(&clicked, slot_index);
        let mut remaining = clicked.clone();
        if !behavior.move_item_stack_to(
            guard,
            slot_index,
            &mut remaining,
            start,
            end,
            FillDirection::Forward,
        ) {
            return ItemStack::empty();
        }
        behavior.update_quick_move_source(guard, slot_index, &remaining, &clicked);
        if remaining.count() == clicked.count() {
            return ItemStack::empty();
        }
        if let Some(remainder) = behavior.slots()[slot_index].on_take(guard, &mut remaining, player)
        {
            player.add_item_or_drop_with_guard(guard, remainder, Prediction::Predicted);
        }
        clicked
    }
}

impl MenuKind for CartographyTableKind {
    fn can_take_item_for_pick_all(&self, _carried: &ItemStack, slot_index: usize) -> bool {
        !self.result.contains(slot_index)
    }

    fn still_valid(&self, _behavior: &MenuBehavior, player: &Player) -> bool {
        still_valid_block(
            &self.world,
            self.block_pos,
            &vanilla_blocks::CARTOGRAPHY_TABLE,
            player,
        )
    }

    /// Vanilla builds both its input and its result container to report changes.
    fn listened_containers(&self) -> SmallVec<[ContainerId; 2]> {
        smallvec![
            ContainerId::from_arc(&self.input_container),
            ContainerId::from_arc(&self.result_container),
        ]
    }

    fn slots_changed(
        &mut self,
        _behavior: &mut MenuBehavior,
        guard: &mut ContainerLockGuard,
        _container: ContainerId,
        player: &Player,
    ) {
        self.handler.update_result(guard, player);
    }

    /// Clears the virtual result on close. Inputs are drained by [`Menu::removed`].
    fn removed(&mut self, _behavior: &mut MenuBehavior, _player: &Player) {
        self.result_container.lock().set_item(0, ItemStack::empty());
    }

    /// Vanilla `CartographyTableMenu.quickMoveStack` for the result and the player
    /// inventory; the inputs use the route table.
    fn quick_move(
        &mut self,
        behavior: &mut MenuBehavior,
        guard: &mut ContainerLockGuard,
        slot_index: usize,
        player: &Player,
    ) -> Option<ItemStack> {
        if self.result.contains(slot_index) {
            // A result crafted in place that cannot move stays, as in vanilla.
            return Some(
                behavior
                    .quick_move_crafted_result(guard, slot_index, self.player.all(), player)
                    .map_or_else(ItemStack::empty, |(clicked, _)| clicked),
            );
        }
        self.player
            .all()
            .contains(slot_index)
            .then(|| self.quick_move_player_slot(behavior, guard, slot_index, player))
    }
}
