//! Vanilla `BannerBlockEntity`: the pattern layers and custom name of a placed banner.

use std::sync::Weak;

use simdnbt::borrow::{BaseNbtCompound as BorrowedNbtCompound, NbtCompound as NbtCompoundView};
use simdnbt::owned::NbtCompound;
use simdnbt::{FromNbtTag as _, ToNbtTag as _};
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::data_components::DataComponentMap;
use steel_registry::data_components::components::BannerPatternLayers;
use steel_registry::data_components::vanilla_components::{BANNER_PATTERNS, CUSTOM_NAME};
use steel_registry::item_stack::ItemStack;
use steel_registry::{DyeColor, REGISTRY, vanilla_block_entity_types};
use steel_utils::locks::SyncMutex;
use steel_utils::{BlockPos, BlockStateId, DowncastType, DowncastTypeKey};
use text_components::TextComponent;
use text_components::translation::Translation;

use crate::behavior::BLOCK_BEHAVIORS;
use crate::behavior::blocks::AbstractBannerBlock;
use crate::block_entity::{BlockEntity, BlockEntityBase, ImplicitComponentGetter};
use crate::nameable::Nameable;
use crate::world::World;

/// Vanilla `TAG_PATTERNS`.
const PATTERNS_TAG: &str = "patterns";
/// Vanilla's custom name field.
const CUSTOM_NAME_TAG: &str = "CustomName";
/// Vanilla `DEFAULT_NAME`. The language file has no entry for this key.
const DEFAULT_NAME: Translation<0> = Translation("block.minecraft.banner");

#[derive(Default)]
struct BannerState {
    name: Option<TextComponent>,
    patterns: BannerPatternLayers,
}

/// The block entity of every standing and wall banner.
///
/// Vanilla also stores the block's base color here; Steel reads it from the block.
pub struct BannerBlockEntity {
    base: BlockEntityBase,
    state: SyncMutex<BannerState>,
}

// SAFETY: This key is owned by Steel and uniquely identifies `BannerBlockEntity`.
unsafe impl DowncastType for BannerBlockEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:block_entity/banner");
}

impl BannerBlockEntity {
    /// Creates a banner block entity without patterns or name.
    #[must_use]
    pub fn new(level: Weak<World>, pos: BlockPos, state: BlockStateId) -> Self {
        Self {
            base: BlockEntityBase::new(&vanilla_block_entity_types::BANNER, level, pos, state),
            state: SyncMutex::new(BannerState::default()),
        }
    }

    /// The base color of the banner block this entity belongs to.
    #[must_use]
    pub fn get_base_color(&self) -> DyeColor {
        BLOCK_BEHAVIORS
            .get_behavior(self.get_block_state().get_block())
            .as_abstract_banner_block()
            .map_or(DyeColor::White, AbstractBannerBlock::color)
    }

    /// The banner's pattern layers, bottom first.
    #[must_use]
    pub fn patterns(&self) -> BannerPatternLayers {
        self.state.lock().patterns.clone()
    }

    /// Vanilla `getItem`: the banner item carrying every component of this banner.
    #[must_use]
    pub fn get_item(&self) -> ItemStack {
        let block = self.get_block_state().get_block();
        let mut item = ItemStack::new(REGISTRY.items.by_block(block));
        for (key, data) in self.collect_components().iter() {
            if !item.set_raw(key.clone(), data.clone()) {
                log::warn!("banner skipped invalid component {key}");
            }
        }
        item
    }
}

impl BlockEntity for BannerBlockEntity {
    fn base(&self) -> &BlockEntityBase {
        &self.base
    }

    fn load_additional(&self, nbt: &BorrowedNbtCompound<'_>) {
        let nbt: NbtCompoundView<'_, '_> = nbt.into();
        let mut state = self.state.lock();
        // Vanilla `parseCustomNameSafe` and `orElse(EMPTY)`: malformed data is dropped.
        state.name = nbt
            .get(CUSTOM_NAME_TAG)
            .and_then(|tag| TextComponent::from_nbt(&tag.to_owned()));
        state.patterns = BannerPatternLayers::from_optional_nbt_tag(nbt.get(PATTERNS_TAG))
            .ok()
            .flatten()
            .unwrap_or_default();
    }

    fn save_additional(&self, nbt: &mut NbtCompound) {
        let state = self.state.lock();
        if state.patterns != BannerPatternLayers::empty() {
            nbt.insert(PATTERNS_TAG, state.patterns.clone().to_nbt_tag());
        }
        if let Some(name) = state.name.as_ref() {
            nbt.insert(CUSTOM_NAME_TAG, name.to_codec_nbt());
        }
    }

    /// Vanilla sends `saveWithoutMetadata` so clients can render the patterns.
    fn get_update_tag(&self) -> Option<NbtCompound> {
        Some(self.save_without_metadata())
    }

    fn apply_implicit_components(&self, components: &mut ImplicitComponentGetter<'_>) {
        let patterns = components.get_or_default(BANNER_PATTERNS, BannerPatternLayers::empty());
        let name = components.get(CUSTOM_NAME);
        let mut state = self.state.lock();
        state.patterns = patterns;
        state.name = name;
    }

    fn collect_implicit_components(&self, components: &mut DataComponentMap) {
        let state = self.state.lock();
        components.set(BANNER_PATTERNS, Some(state.patterns.clone()));
        components.set(CUSTOM_NAME, state.name.clone());
    }

    fn as_nameable(&self) -> Option<&dyn Nameable> {
        Some(self)
    }
}

impl Nameable for BannerBlockEntity {
    fn custom_name(&self) -> Option<TextComponent> {
        self.state.lock().name.clone()
    }

    fn name(&self) -> TextComponent {
        self.custom_name()
            .unwrap_or_else(|| DEFAULT_NAME.msg().component())
    }
}
