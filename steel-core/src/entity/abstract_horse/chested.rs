//! Vanilla `AbstractChestedHorse`: donkeys, mules and llamas, which can carry a chest.

use simdnbt::ToNbtTag as _;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::{NbtCompound, NbtList, NbtTag};
use steel_registry::entity_type::{EntityAttachmentPoint, EntityTypeRef};
use steel_registry::item_stack::ItemStack;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::{sound_events, vanilla_attributes, vanilla_items};
use steel_utils::nbt::NbtValueInput as _;
use steel_utils::random::legacy_random::LegacyRandom;
use steel_utils::types::InteractionHand;

use super::{AbstractHorse, generate_max_health, jittered_pitch};
use crate::entity::Mob;
use crate::inventory::container::{Container, load_all_items};
use crate::player::Player;

/// Vanilla `AbstractChestedHorse.getInventoryColumns` with a chest.
pub(crate) const CHESTED_INVENTORY_COLUMNS: usize = 5;
/// Vanilla `playChestEquipsSound`: the pitch varies by up to this much each way.
const CHEST_EQUIP_PITCH_SPREAD: f32 = 0.2;
/// Vanilla `AbstractChestedHorse.babyDimensions`: babies are half size.
pub(crate) const CHESTED_BABY_SCALE: f32 = 0.5;
/// Vanilla `babyDimensions`: the passenger sits this far above the adult's height...
const CHESTED_BABY_PASSENGER_RISE: f32 = 0.031_25;
/// ...and this far back.
const CHESTED_BABY_PASSENGER_BACK: f32 = -0.3125;

/// Vanilla `AbstractChestedHorse.babyDimensions`' passenger attachment, at adult size.
pub(crate) fn chested_baby_passenger(entity_type: EntityTypeRef) -> [EntityAttachmentPoint; 1] {
    [EntityAttachmentPoint::new(
        0.0,
        f64::from(entity_type.dimensions.height + CHESTED_BABY_PASSENGER_RISE),
        f64::from(CHESTED_BABY_PASSENGER_BACK),
    )]
}

/// Vanilla `AbstractChestedHorse`.
pub trait AbstractChestedHorse: AbstractHorse {
    /// Reads the synced `DATA_ID_CHEST` flag.
    fn has_chest(&self) -> bool;

    /// Writes the synced `DATA_ID_CHEST` flag.
    fn set_chest(&self, chest: bool);

    /// The sound of a chest being strapped on (vanilla `playChestEquipsSound`).
    fn chest_equip_sound(&self) -> SoundEventRef {
        &sound_events::ENTITY_DONKEY_CHEST
    }

    /// Vanilla `AbstractChestedHorse.getInventoryColumns`.
    fn chested_inventory_columns(&self) -> usize {
        if self.has_chest() {
            CHESTED_INVENTORY_COLUMNS
        } else {
            0
        }
    }

    /// Vanilla `AbstractChestedHorse.randomizeAttributes`: only the health is rolled.
    fn randomize_chested_attributes(&self, random: &mut LegacyRandom) {
        self.attributes().lock().set_base_value(
            vanilla_attributes::MAX_HEALTH,
            f64::from(generate_max_health(random)),
        );
    }

    /// Vanilla `equipChest`.
    fn equip_chest(&self, player: &Player, hand: InteractionHand) {
        self.set_chest(true);
        self.play_sound(
            self.chest_equip_sound(),
            1.0,
            jittered_pitch(CHEST_EQUIP_PITCH_SPREAD),
        );
        Mob::use_player_item(self, player, hand);
        self.create_inventory();
    }

    /// The chest branch of vanilla `AbstractChestedHorse.mobInteract`, for
    /// [`AbstractHorse::try_equip_chest`].
    fn try_equip_chest_chested(
        &self,
        player: &Player,
        hand: InteractionHand,
        item_stack: &ItemStack,
    ) -> bool {
        if self.has_chest() || !item_stack.is(&vanilla_items::CHEST) {
            return false;
        }
        self.equip_chest(player, hand);
        true
    }

    /// Vanilla `AbstractChestedHorse.dropEquipment`: also drops the chest itself.
    fn drop_chested_equipment(&self) {
        self.drop_abstract_horse_equipment();
        if self.has_chest() {
            self.spawn_at_location(ItemStack::new(&vanilla_items::CHEST), 0.0);
            self.set_chest(false);
        }
    }

    /// Vanilla `AbstractChestedHorse.addAdditionalSaveData`.
    fn save_chested_horse(&self, nbt: &mut NbtCompound) {
        self.save_abstract_horse(nbt);
        let has_chest = self.has_chest();
        nbt.insert("ChestedHorse", i8::from(has_chest));
        if !has_chest {
            return;
        }
        let inventory = self.inventory();
        let inventory = inventory.lock();
        let mut items = Vec::new();
        for (slot, stack) in inventory.items().iter().enumerate() {
            if !stack.is_empty()
                && let NbtTag::Compound(mut item) = stack.clone().to_nbt_tag()
            {
                item.insert("Slot", slot as i8);
                items.push(item);
            }
        }
        nbt.insert("Items", NbtList::Compound(items));
    }

    /// Vanilla `AbstractChestedHorse.readAdditionalSaveData`: the inventory is rebuilt
    /// at the saved size before its items load.
    fn load_chested_horse(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.load_abstract_horse(nbt);
        self.set_chest(
            nbt.byte_value("ChestedHorse")
                .is_some_and(|value| value != 0),
        );
        self.create_inventory();
        if self.has_chest() {
            load_all_items(nbt, self.inventory().lock().items_mut());
        }
    }
}
