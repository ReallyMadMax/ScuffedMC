//! Vanilla `Bucketable`: mobs that can be scooped up in a water bucket.

use simdnbt::owned::NbtCompound;
use steel_registry::data_components::CustomData;
use steel_registry::data_components::vanilla_components::{BUCKET_ENTITY_DATA, CUSTOM_NAME};
use steel_registry::item_stack::ItemStack;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_items;
use steel_utils::types::InteractionHand;

use crate::behavior::InteractionResult;
use crate::entity::{LivingEntity, Mob, RemovalReason};
use crate::player::Player;
use crate::player::player_inventory::Prediction;

const NO_AI_TAG: &str = "NoAI";
const SILENT_TAG: &str = "Silent";
const NO_GRAVITY_TAG: &str = "NoGravity";
const GLOWING_TAG: &str = "Glowing";
const INVULNERABLE_TAG: &str = "Invulnerable";
const PERSISTENCE_REQUIRED_TAG: &str = "PersistenceRequired";
const HEALTH_TAG: &str = "Health";

/// A mob a player can carry in a bucket (vanilla `Bucketable`).
pub trait Bucketable: Mob {
    /// Whether this mob was released from a bucket.
    #[expect(
        clippy::wrong_self_convention,
        reason = "vanilla's `Bucketable.fromBucket` getter, not a conversion"
    )]
    fn from_bucket(&self) -> bool;

    /// Marks whether this mob was released from a bucket.
    fn set_from_bucket(&self, from_bucket: bool);

    /// Writes this mob's state into the filled `bucket`.
    fn save_to_bucket_tag(&self, bucket: &mut ItemStack);

    /// Restores this mob's state from a bucket's entity data.
    fn load_from_bucket_tag(&self, tag: &NbtCompound);

    /// A fresh filled bucket holding this kind of mob.
    fn bucket_item_stack(&self) -> ItemStack;

    /// The sound played when this mob is scooped up.
    fn pickup_sound(&self) -> SoundEventRef;

    /// Whether `item_stack` can scoop this mob up.
    fn can_be_picked_up_with_bucket(&self, item_stack: &ItemStack) -> bool {
        item_stack.is(&vanilla_items::WATER_BUCKET)
    }
}

/// Edits `stack`'s `BUCKET_ENTITY_DATA`, removing it once empty (vanilla `CustomData.update`).
pub(crate) fn update_bucket_entity_data(
    stack: &mut ItemStack,
    update: impl FnOnce(&mut NbtCompound),
) {
    let mut tag = stack
        .get(BUCKET_ENTITY_DATA)
        .map_or_else(NbtCompound::new, CustomData::copy_tag);
    update(&mut tag);
    match CustomData::try_from_compound(tag).filter(|data| !data.is_empty()) {
        Some(data) => stack.set(BUCKET_ENTITY_DATA, data),
        None => stack.remove(BUCKET_ENTITY_DATA),
    }
}

/// Vanilla `Bucketable.saveDefaultDataToBucketTag`.
pub(crate) fn save_default_data_to_bucket_tag(mob: &dyn Mob, bucket: &mut ItemStack) {
    match mob.custom_name() {
        Some(custom_name) => bucket.set(CUSTOM_NAME, custom_name),
        None => bucket.remove(CUSTOM_NAME),
    }
    update_bucket_entity_data(bucket, |tag| {
        if mob.is_no_ai() {
            tag.insert(NO_AI_TAG, true);
        }
        if mob.is_silent() {
            tag.insert(SILENT_TAG, true);
        }
        if mob.is_no_gravity() {
            tag.insert(NO_GRAVITY_TAG, true);
        }
        if mob.has_glowing_tag() {
            tag.insert(GLOWING_TAG, true);
        }
        if mob.is_invulnerable() {
            tag.insert(INVULNERABLE_TAG, true);
        }
        if mob.is_persistence_required() {
            tag.insert(PERSISTENCE_REQUIRED_TAG, true);
        }
        tag.insert(HEALTH_TAG, mob.get_health());
    });
}

/// Vanilla `Bucketable.loadDefaultDataFromBucketTag`.
pub(crate) fn load_default_data_from_bucket_tag(mob: &dyn Mob, tag: &NbtCompound) {
    let flag = |name| tag.byte(name).map(|value| value != 0);
    if let Some(no_ai) = flag(NO_AI_TAG) {
        mob.set_no_ai(no_ai);
    }
    if let Some(silent) = flag(SILENT_TAG) {
        mob.set_silent(silent);
    }
    if let Some(no_gravity) = flag(NO_GRAVITY_TAG) {
        mob.set_no_gravity(no_gravity);
    }
    if let Some(glowing) = flag(GLOWING_TAG) {
        mob.set_glowing_tag(glowing);
    }
    if let Some(invulnerable) = flag(INVULNERABLE_TAG) {
        mob.set_invulnerable(invulnerable);
    }
    if flag(PERSISTENCE_REQUIRED_TAG) == Some(true) {
        mob.set_persistence_required();
    }
    if let Some(health) = tag.float(HEALTH_TAG) {
        mob.set_health(health);
    }
}

/// Scoops `mob` up with the bucket in `hand`, or returns `None` when the held item
/// cannot (vanilla `Bucketable.bucketMobPickup`).
pub(crate) fn bucket_mob_pickup<M: Bucketable + ?Sized>(
    player: &Player,
    hand: InteractionHand,
    mob: &M,
) -> Option<InteractionResult> {
    let held = {
        let inventory = player.inventory.lock();
        inventory.get_item_in_hand(hand).clone()
    };
    if !mob.can_be_picked_up_with_bucket(&held) || !LivingEntity::is_alive(mob) {
        return None;
    }

    mob.play_sound(mob.pickup_sound(), 1.0, 1.0);
    let mut bucket = mob.bucket_item_stack();
    mob.save_to_bucket_tag(&mut bucket);
    let overflow = player.inventory.lock().apply_filled_result(
        hand,
        bucket,
        player.has_infinite_materials(),
        false,
    );
    if !overflow.is_empty() {
        let _ = player.drop_item(overflow, false, Prediction::Predicted);
    }
    // TODO: Trigger the filled-bucket advancement criterion once advancements exist.
    mob.drop_leash();
    mob.set_removed(RemovalReason::Discarded);
    Some(InteractionResult::Success)
}
