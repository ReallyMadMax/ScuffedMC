//! Loom menu.
use smallvec::{SmallVec, smallvec};
use std::ptr;
use std::sync::{Arc, atomic::AtomicI64};

use steel_registry::banner_pattern::{BannerPattern, BannerPatternRef};
use steel_registry::data_components::components::{BannerPatternLayer, BannerPatternLayers};
use steel_registry::data_components::vanilla_components::{
    BANNER_PATTERNS, DYE, PROVIDES_BANNER_PATTERNS,
};
use steel_registry::holder_set::RegistryHolderSet;
use steel_registry::vanilla_banner_pattern_tags::BannerPatternTag;
use steel_registry::vanilla_item_tags::ItemTag;
use steel_registry::{
    REGISTRY, RegistryHolder, TaggedRegistryExt as _, item_stack::ItemStack, vanilla_blocks,
    vanilla_menu_types,
};
use steel_utils::{
    BlockPos,
    locks::{IntoShared, Shared},
};

use crate::{
    behavior::ITEM_BEHAVIORS,
    inventory::{
        container::{ResultContainer, SimpleContainer},
        prelude::*,
        slots::{LOOM_BANNER_SLOT, LOOM_DYE_SLOT, LOOM_PATTERN_SLOT, LoomResultHandler},
    },
    player::player_inventory::{PlayerInventory, Prediction},
    world::World,
};

/// Vanilla `PATTERN_NOT_SET`.
const PATTERN_NOT_SET: i16 = -1;
/// Vanilla `LoomMenu` refuses banners already carrying six layers.
const MAX_BANNER_LAYERS: usize = 6;
const INPUT_SLOT_COUNT: usize = 3;

/// Vanilla `itemStack.getItem() instanceof BannerItem`.
fn is_banner(stack: &ItemStack) -> bool {
    !stack.is_empty()
        && ITEM_BEHAVIORS
            .get_behavior(stack.item())
            .as_banner_item()
            .is_some()
}

/// Vanilla `LoomMenu.isDyeItem`.
fn is_dye_item(stack: &ItemStack) -> bool {
    stack.item().has_tag(&ItemTag::LOOM_DYES) && stack.has(DYE)
}

/// Vanilla `LoomMenu.isPatternItem`.
fn is_pattern_item(stack: &ItemStack) -> bool {
    stack.item().has_tag(&ItemTag::LOOM_PATTERNS) && stack.has(PROVIDES_BANNER_PATTERNS)
}

/// Vanilla `getSelectablePatterns`, in the order clients list them.
fn selectable_patterns(pattern_stack: &ItemStack) -> Vec<BannerPatternRef> {
    let holder_set = if pattern_stack.is_empty() {
        RegistryHolderSet::Tag(BannerPatternTag::NO_ITEM_REQUIRED)
    } else {
        match pattern_stack.get(PROVIDES_BANNER_PATTERNS) {
            Some(patterns) => patterns.clone(),
            None => return Vec::new(),
        }
    };
    match holder_set {
        RegistryHolderSet::Tag(tag) => REGISTRY.banner_patterns.get_tag(&tag).unwrap_or_default(),
        RegistryHolderSet::Direct(patterns) => patterns,
    }
}

/// Vanilla `setupResultSlot`'s result: one banner with `pattern` appended in the dye's color.
fn patterned_banner(banner: &ItemStack, dye: &ItemStack, pattern: BannerPatternRef) -> ItemStack {
    if banner.is_empty() || dye.is_empty() {
        return ItemStack::empty();
    }
    let Some(color) = dye.get(DYE).copied() else {
        return ItemStack::empty();
    };
    let mut result = banner.copy_with_count(1);
    let mut layers = result
        .get(BANNER_PATTERNS)
        .map_or_else(Vec::new, |layers| layers.layers().to_vec());
    layers.push(BannerPatternLayer::new(
        RegistryHolder::Reference(pattern),
        color,
    ));
    result.set(BANNER_PATTERNS, BannerPatternLayers::new(layers));
    result
}

/// Builds the loom menu.
#[must_use]
pub fn loom(
    inventory: Shared<PlayerInventory>,
    container_id: u8,
    pos: BlockPos,
    world: &Arc<World>,
) -> Menu {
    let input_container = SimpleContainer::new(INPUT_SLOT_COUNT).into_shared();
    let result_container = ResultContainer::new().into_shared();

    let mut builder = MenuBuilder::new(&vanilla_menu_types::LOOM, container_id);
    let input = builder.section_all_with(
        &input_container,
        SectionKind::restricted(|index, stack| match index {
            LOOM_BANNER_SLOT => is_banner(stack),
            LOOM_DYE_SLOT => is_dye_item(stack),
            _ => is_pattern_item(stack),
        }),
    );
    let result = builder.result_slot(LoomResultHandler::new(
        Arc::clone(&input_container),
        Arc::clone(&result_container),
        Arc::new(AtomicI64::new(0)),
        pos,
        Arc::clone(world),
    ));
    let player = builder.player_inventory(&inventory);
    let selected_pattern = builder.data_slot(0);

    builder.route(result, player.all(), FillDirection::Backward);
    builder.route(input, player.all(), FillDirection::Forward);
    builder.drain(input);

    builder.build(LoomKind {
        input_container,
        result_container,
        block_pos: pos,
        world: Arc::clone(world),
        input,
        result,
        player,
        selected_pattern,
        selectable_patterns: Vec::new(),
    })
}

/// Per-menu loom state.
pub struct LoomKind {
    input_container: Shared<SimpleContainer>,
    result_container: Shared<ResultContainer>,
    block_pos: BlockPos,
    world: Arc<World>,
    input: Section,
    result: Section,
    player: PlayerInventorySections,
    /// Client-facing `selectedBannerPatternIndex`.
    selected_pattern: DataSlot,
    /// Vanilla `selectablePatterns`.
    selectable_patterns: Vec<BannerPatternRef>,
}

// SAFETY: This Steel-owned key uniquely identifies the concrete menu kind
// within the process.
unsafe impl steel_utils::DowncastType for LoomKind {
    const TYPE_KEY: steel_utils::DowncastTypeKey =
        steel_utils::DowncastTypeKey::new("steel:menu/loom");
}

impl LoomKind {
    fn ids(&self) -> [ContainerId; 2] {
        [
            ContainerId::from_arc(&self.input_container),
            ContainerId::from_arc(&self.result_container),
        ]
    }

    fn selected_index(&self, behavior: &MenuBehavior) -> Option<usize> {
        usize::try_from(self.selected_pattern.get(behavior))
            .ok()
            .filter(|index| *index < self.selectable_patterns.len())
    }

    fn set_selected(&self, behavior: &mut MenuBehavior, index: Option<usize>) {
        let value = index
            .and_then(|index| i16::try_from(index).ok())
            .unwrap_or(PATTERN_NOT_SET);
        self.selected_pattern.set(behavior, value);
    }

    /// Vanilla `slotsChanged`: rebuilds the pattern list and keeps a still-offered selection.
    fn refresh(&mut self, behavior: &mut MenuBehavior, guard: &mut ContainerLockGuard) {
        let Some([input, result]) = guard.get_disjoint_mut(self.ids()) else {
            log::warn!("failed to lock loom input and result after a slot change");
            return;
        };
        let banner = input.get_item(LOOM_BANNER_SLOT).clone();
        let dye = input.get_item(LOOM_DYE_SLOT).clone();
        let pattern_stack = input.get_item(LOOM_PATTERN_SLOT).clone();
        if banner.is_empty() || dye.is_empty() {
            result.set_item(0, ItemStack::empty());
            self.selectable_patterns.clear();
            self.set_selected(behavior, None);
            return;
        }
        let previous_selection = self
            .selected_index(behavior)
            .map(|index| self.selectable_patterns[index]);
        self.selectable_patterns = selectable_patterns(&pattern_stack);
        let display = if self.selectable_patterns.len() == 1 {
            Some(0)
        } else {
            previous_selection.and_then(|previous| {
                self.selectable_patterns
                    .iter()
                    .position(|pattern| ptr::eq::<BannerPattern>(*pattern, previous))
            })
        };
        let at_max_layers = banner
            .get(BANNER_PATTERNS)
            .is_some_and(|layers| layers.layers().len() >= MAX_BANNER_LAYERS);
        match display {
            Some(index) if !at_max_layers => {
                self.set_selected(behavior, Some(index));
                let produced = patterned_banner(&banner, &dye, self.selectable_patterns[index]);
                if !ItemStack::matches(&produced, result.get_item(0)) {
                    result.set_item(0, produced);
                }
            }
            _ => {
                self.set_selected(behavior, None);
                result.set_item(0, ItemStack::empty());
            }
        }
    }
}

impl MenuKind for LoomKind {
    fn can_take_item_for_pick_all(&self, _carried: &ItemStack, slot_index: usize) -> bool {
        !self.result.contains(slot_index)
    }

    fn still_valid(&self, _behavior: &MenuBehavior, player: &Player) -> bool {
        still_valid_block(&self.world, self.block_pos, &vanilla_blocks::LOOM, player)
    }

    /// Vanilla `clickMenuButton`: selects one of the offered patterns.
    fn click_menu_button(
        &mut self,
        behavior: &mut MenuBehavior,
        button_id: i32,
        _player: &Player,
    ) -> bool {
        let Some(index) = usize::try_from(button_id)
            .ok()
            .filter(|index| *index < self.selectable_patterns.len())
        else {
            return false;
        };
        self.set_selected(behavior, Some(index));
        let mut guard = ContainerLockGuard::lock_storage(&[
            ContainerRef::from(Arc::clone(&self.input_container)),
            ContainerRef::from(Arc::clone(&self.result_container)),
        ]);
        if let Some([input, result]) = guard.get_disjoint_mut(self.ids()) {
            let produced = patterned_banner(
                input.get_item(LOOM_BANNER_SLOT),
                input.get_item(LOOM_DYE_SLOT),
                self.selectable_patterns[index],
            );
            if !ItemStack::matches(&produced, result.get_item(0)) {
                result.set_item(0, produced);
            }
        }
        true
    }

    fn listened_containers(&self) -> SmallVec<[ContainerId; 2]> {
        smallvec![ContainerId::from_arc(&self.input_container)]
    }

    fn slots_changed(
        &mut self,
        behavior: &mut MenuBehavior,
        guard: &mut ContainerLockGuard,
        _container: ContainerId,
        _player: &Player,
    ) {
        self.refresh(behavior, guard);
    }

    /// Clears the virtual result on close. Inputs are drained by [`Menu::removed`].
    fn removed(&mut self, _behavior: &mut MenuBehavior, _player: &Player) {
        self.result_container.lock().set_item(0, ItemStack::empty());
    }

    /// Vanilla `LoomMenu.quickMoveStack` for player-inventory slots.
    fn quick_move(
        &mut self,
        behavior: &mut MenuBehavior,
        guard: &mut ContainerLockGuard,
        slot_index: usize,
        player: &Player,
    ) -> Option<ItemStack> {
        if !self.player.all().contains(slot_index) {
            return None;
        }
        let clicked = behavior.slots()[slot_index].get_item(guard).clone();
        if clicked.is_empty() {
            return Some(ItemStack::empty());
        }
        let input_slot = |slot: usize| self.input.start() + slot;
        let (start, end) = if is_banner(&clicked) {
            (
                input_slot(LOOM_BANNER_SLOT),
                input_slot(LOOM_BANNER_SLOT) + 1,
            )
        } else if is_dye_item(&clicked) {
            (input_slot(LOOM_DYE_SLOT), input_slot(LOOM_DYE_SLOT) + 1)
        } else if is_pattern_item(&clicked) {
            (
                input_slot(LOOM_PATTERN_SLOT),
                input_slot(LOOM_PATTERN_SLOT) + 1,
            )
        } else if self.player.main().contains(slot_index) {
            (self.player.hotbar().start(), self.player.hotbar().end())
        } else {
            (self.player.main().start(), self.player.main().end())
        };
        let mut remaining = clicked.clone();
        if !behavior.move_item_stack_to(
            guard,
            slot_index,
            &mut remaining,
            start,
            end,
            FillDirection::Forward,
        ) {
            return Some(ItemStack::empty());
        }
        behavior.update_quick_move_source(guard, slot_index, &remaining, &clicked);
        if remaining.count() == clicked.count() {
            return Some(ItemStack::empty());
        }
        if let Some(remainder) = behavior.slots()[slot_index].on_take(guard, &mut remaining, player)
        {
            player.add_item_or_drop_with_guard(guard, remainder, Prediction::Predicted);
        }
        Some(clicked)
    }
}

#[cfg(test)]
mod tests;
