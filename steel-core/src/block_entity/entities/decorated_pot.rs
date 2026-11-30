//! Decorated pot block entity.

use std::sync::Weak;

use simdnbt::borrow::{BaseNbtCompound, NbtCompound as NbtCompoundView};
use simdnbt::owned::NbtCompound;
use simdnbt::{FromNbtTag as _, ToNbtTag as _};
use steel_registry::data_components::components::{ItemContainerContents, PotDecorations};
use steel_registry::data_components::vanilla_components::{
    CONTAINER, POT_DECORATIONS, SeededContainerLoot,
};
use steel_registry::item_stack::ItemStack;
use steel_registry::{ItemStackTemplate, vanilla_block_entity_types, vanilla_items};
use steel_utils::{BlockPos, BlockStateId, DowncastType, DowncastTypeKey, locks::SyncMutex};

use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::data_components::DataComponentMap;

use crate::block_entity::{
    BlockEntity, BlockEntityBase, ImplicitComponentGetter, RandomizableContainer,
    randomizable_container::RandomizableContainerStorage,
};
use crate::inventory::lock::ContainerRef;
use crate::loot::LootResult;
use crate::player::Player;
use crate::world::World;

const SHERDS_NBT_KEY: &str = "sherds";
const ITEM_NBT_KEY: &str = "item";
/// Vanilla `ContainerSingleItem` holds one stack.
const POT_SLOTS: usize = 1;
const POT_SLOT: usize = 0;
/// Vanilla `DecoratedPotBlockEntity.EVENT_POT_WOBBLES`.
pub const EVENT_POT_WOBBLES: i32 = 1;

/// Vanilla `DecoratedPotBlockEntity.WobbleStyle`, in ordinal order.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WobbleStyle {
    /// An item went in.
    Positive,
    /// An insert failed.
    Negative,
}

impl WobbleStyle {
    const COUNT: i32 = 2;

    const fn ordinal(self) -> i32 {
        match self {
            Self::Positive => 0,
            Self::Negative => 1,
        }
    }
}

/// Vanilla `DecoratedPotBlockEntity`: sherd decorations plus one stored stack.
pub struct DecoratedPotBlockEntity {
    storage: RandomizableContainerStorage,
    decorations: SyncMutex<PotDecorations>,
}

// SAFETY: This Steel-owned key uniquely identifies `DecoratedPotBlockEntity`.
unsafe impl DowncastType for DecoratedPotBlockEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:block_entity/decorated_pot");
}

impl DecoratedPotBlockEntity {
    /// Creates an undecorated, empty pot.
    #[must_use]
    pub fn new(level: Weak<World>, pos: BlockPos, state: BlockStateId) -> Self {
        Self {
            storage: RandomizableContainerStorage::new(
                &vanilla_block_entity_types::DECORATED_POT,
                POT_SLOTS,
                level,
                pos,
                state,
            ),
            decorations: SyncMutex::new(PotDecorations::EMPTY),
        }
    }

    /// Vanilla `getDecorations`.
    #[must_use]
    pub fn decorations(&self) -> PotDecorations {
        self.decorations.lock().clone()
    }

    /// Vanilla `createDecoratedPotInstance`.
    #[must_use]
    pub fn decorated_pot_instance(decorations: PotDecorations) -> ItemStack {
        let mut pot = ItemStack::new(&vanilla_items::DECORATED_POT);
        pot.set(POT_DECORATIONS, decorations);
        pot
    }

    /// The pot's inventory.
    #[must_use]
    pub fn container(&self) -> ContainerRef {
        self.storage.container_ref.clone()
    }

    /// Vanilla `getTheItem`, after unpacking any loot table.
    pub fn the_item(&self) -> LootResult<ItemStack> {
        self.storage.unpack_loot_table(None)?;
        Ok(self.storage.with_items(|items| items[POT_SLOT].clone()))
    }

    /// Vanilla `setTheItem`, after unpacking any loot table.
    pub fn set_the_item(&self, stack: ItemStack) -> LootResult<()> {
        self.storage.unpack_loot_table(None)?;
        self.storage.with_items(|items| items[POT_SLOT] = stack);
        BlockEntity::set_changed(self);
        Ok(())
    }

    /// Vanilla `wobble`: tells clients to animate the pot.
    pub fn wobble(&self, style: WobbleStyle) {
        if let Some(world) = self.get_level() {
            world.block_event(
                self.get_block_pos(),
                self.get_block_state().get_block(),
                EVENT_POT_WOBBLES,
                style.ordinal(),
            );
        }
    }
}

impl BlockEntity for DecoratedPotBlockEntity {
    fn base(&self) -> &BlockEntityBase {
        &self.storage.base
    }

    fn load_additional(&self, nbt: &BaseNbtCompound<'_>) {
        let view: NbtCompoundView<'_, '_> = nbt.into();
        *self.decorations.lock() = view
            .get(SHERDS_NBT_KEY)
            .and_then(PotDecorations::from_nbt_tag)
            .unwrap_or(PotDecorations::EMPTY);
        if !self.storage.try_load_loot_table(nbt) {
            let item = view
                .compound(ITEM_NBT_KEY)
                .and_then(|item| ItemStack::from_borrowed_compound(&item))
                .unwrap_or_else(ItemStack::empty);
            self.storage.with_items(|items| items[POT_SLOT] = item);
        }
    }

    fn save_additional(&self, nbt: &mut NbtCompound) {
        let decorations = self.decorations();
        if decorations != PotDecorations::EMPTY {
            nbt.insert(SHERDS_NBT_KEY, decorations.to_nbt_tag());
        }
        if !self.storage.try_save_loot_table(nbt) {
            let item = self.storage.with_items(|items| items[POT_SLOT].clone());
            if !item.is_empty() {
                nbt.insert(ITEM_NBT_KEY, item.to_nbt_tag_ref());
            }
        }
    }

    /// Vanilla `getUpdateTag`: clients render the sherds and the stored item.
    fn get_update_tag(&self) -> Option<NbtCompound> {
        Some(self.save_custom_only())
    }

    fn pre_remove_side_effects(&self, pos: BlockPos, _state: BlockStateId) {
        // Vanilla `ContainerSingleItem` pots drop their stored item through
        // `Containers.updateNeighboursAfterDestroy`'s block-entity removal.
        self.storage.pre_remove_side_effects(pos);
    }

    fn collect_implicit_components(&self, components: &mut DataComponentMap) {
        components.set(POT_DECORATIONS, Some(self.decorations()));
        // Vanilla `ItemContainerContents.fromItems(List.of(item))` drops trailing empties.
        let item = self.storage.with_items(|items| items[POT_SLOT].clone());
        let contents = if item.is_empty() {
            Ok(ItemContainerContents::empty())
        } else {
            ItemStackTemplate::from_stack(&item)
                .and_then(|template| ItemContainerContents::new(vec![Some(template)]))
        };
        match contents {
            Ok(contents) => components.set(CONTAINER, Some(contents)),
            Err(error) => log::warn!("Decorated pot item cannot become a component: {error}"),
        }
    }

    fn apply_implicit_components(&self, components: &mut ImplicitComponentGetter<'_>) {
        *self.decorations.lock() = components
            .get(POT_DECORATIONS)
            .unwrap_or(PotDecorations::EMPTY);
        let item = components
            .get(CONTAINER)
            .and_then(|contents| contents.items().first().cloned().flatten())
            .map_or_else(ItemStack::empty, |template| template.create());
        self.storage.with_items(|items| items[POT_SLOT] = item);
    }

    fn container_ref(&self) -> Option<ContainerRef> {
        Some(self.storage.container_ref.clone())
    }

    fn as_randomizable_container(&self) -> Option<&dyn RandomizableContainer> {
        Some(self)
    }

    /// Vanilla `triggerEvent`: the wobble animation is client-side.
    fn trigger_event(&self, param_a: i32, param_b: i32) -> bool {
        param_a == EVENT_POT_WOBBLES && (0..WobbleStyle::COUNT).contains(&param_b)
    }
}

impl RandomizableContainer for DecoratedPotBlockEntity {
    fn loot_table(&self) -> Option<SeededContainerLoot> {
        self.storage.loot_table()
    }

    fn set_loot_table(&self, loot: Option<SeededContainerLoot>) {
        self.storage.set_loot_table(loot);
    }

    fn unpack_loot_table(&self, player: Option<&Player>) -> LootResult<()> {
        self.storage.unpack_loot_table(player)
    }
}
