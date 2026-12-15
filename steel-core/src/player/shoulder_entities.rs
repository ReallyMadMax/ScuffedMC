//! Vanilla `ServerPlayer`'s shoulder entities: the saved entities, parrots in vanilla,
//! riding the player's left and right shoulders until something knocks them off.

use std::io::Cursor;
use std::str::FromStr as _;
use std::sync::Arc;

use simdnbt::owned::NbtCompound;
use simdnbt::owned::read_compound;
use steel_registry::item_stack::ItemStack;
use steel_registry::{ParrotVariant, vanilla_entities};
use steel_utils::Identifier;
use steel_utils::random::Random as _;

use super::Player;
use crate::entity::entities::ParrotEntity;
use crate::entity::{
    Entity, EntitySpawnReason, LIVING_ENTITY_FLAG_SPIN_ATTACK, LivingEntity as _,
    LivingEntitySyncedData as _, SharedEntity, load_entity_recursive_owned, runtime_random,
};
use crate::world::World;

const TAG_ID: &str = "id";
const TAG_SILENT: &str = "Silent";
const TAG_PARROT_VARIANT: &str = "Variant";
/// Vanilla `removeEntitiesOnShoulder`: an entity stays on for at least this many ticks.
const MIN_TICKS_ON_SHOULDER: i64 = 20;
/// Vanilla `handleShoulderEntities`: falling further than this knocks them off.
const MAX_FALL_DISTANCE: f64 = 0.5;
/// Vanilla `respawnEntityOnShoulder`: they reappear this high above the player's feet.
const RESPAWN_HEIGHT: f64 = 0.7_f32 as f64;
/// Vanilla `playShoulderEntityAmbientSound`: one tick in this many a shoulder entity calls.
const AMBIENT_SOUND_CHANCE: i32 = 200;
/// Vanilla `playShoulderEntityAmbientSound`'s volume.
const AMBIENT_SOUND_VOLUME: f32 = 1.0;

/// What rides on a player's shoulders: each shoulder's saved entity, empty when none, and
/// when the last one landed.
#[derive(Debug, Clone, Default)]
pub(crate) struct ShoulderEntities {
    left: NbtCompound,
    right: NbtCompound,
    time_entity_sat_on_shoulder: i64,
}

impl ShoulderEntities {
    /// Whether the saved entity is a parrot (vanilla `tag.read("id") == EntityTypes.PARROT`).
    fn is_parrot(tag: &NbtCompound) -> bool {
        tag.string(TAG_ID)
            .and_then(|id| Identifier::from_str(id.to_str().as_ref()).ok())
            .is_some_and(|id| id == vanilla_entities::PARROT.key)
    }

    /// Vanilla `Player.extractParrotVariant`: the variant of a saved parrot, for the synced
    /// shoulder data.
    fn parrot_variant(tag: &NbtCompound) -> Option<u32> {
        if !Self::is_parrot(tag) {
            return None;
        }
        let variant = tag
            .int(TAG_PARROT_VARIANT)
            .unwrap_or(ParrotVariant::default().id());
        u32::try_from(ParrotVariant::by_id(variant).id()).ok()
    }
}

impl Player {
    /// Vanilla `getShoulderEntityLeft`.
    #[must_use]
    pub fn shoulder_entity_left(&self) -> NbtCompound {
        self.shoulder_entities.lock().left.clone()
    }

    /// Vanilla `getShoulderEntityRight`.
    #[must_use]
    pub fn shoulder_entity_right(&self) -> NbtCompound {
        self.shoulder_entities.lock().right.clone()
    }

    /// Vanilla `setShoulderEntityLeft`, which also syncs the parrot shown there.
    pub fn set_shoulder_entity_left(&self, tag: NbtCompound) {
        let variant = ShoulderEntities::parrot_variant(&tag);
        self.shoulder_entities.lock().left = tag;
        self.entity_data.lock().shoulder_parrot_left.set(variant);
    }

    /// Vanilla `setShoulderEntityRight`, which also syncs the parrot shown there.
    pub fn set_shoulder_entity_right(&self, tag: NbtCompound) {
        let variant = ShoulderEntities::parrot_variant(&tag);
        self.shoulder_entities.lock().right = tag;
        self.entity_data.lock().shoulder_parrot_right.set(variant);
    }

    /// The parrot variants shown on the left and right shoulders.
    #[must_use]
    pub fn shoulder_parrots(&self) -> (Option<u32>, Option<u32>) {
        let data = self.entity_data.lock();
        (
            *data.shoulder_parrot_left.get(),
            *data.shoulder_parrot_right.get(),
        )
    }

    /// Vanilla `setEntityOnShoulder`: puts the saved `entity_tag` on the first free
    /// shoulder of a player standing on dry ground; returns whether it found room.
    pub fn set_entity_on_shoulder(&self, entity_tag: NbtCompound) -> bool {
        if self.is_passenger()
            || !self.on_ground()
            || self.is_in_water()
            || self.is_in_powder_snow()
        {
            return false;
        }
        let now = self.level().map_or(0, |world| world.game_time());
        let (left_free, right_free) = {
            let shoulders = self.shoulder_entities.lock();
            (shoulders.left.is_empty(), shoulders.right.is_empty())
        };
        if left_free {
            self.set_shoulder_entity_left(entity_tag);
        } else if right_free {
            self.set_shoulder_entity_right(entity_tag);
        } else {
            return false;
        }
        self.shoulder_entities.lock().time_entity_sat_on_shoulder = now;
        true
    }

    /// Vanilla `startAutoSpinAttack`: a riptide launch, which also throws off what rides
    /// on the shoulders.
    pub fn start_auto_spin_attack(&self, ticks: i32, damage: f32, item: ItemStack) {
        self.living_base()
            .start_auto_spin_attack(ticks, damage, item);
        self.remove_entities_on_shoulder();
        self.entity_data
            .set_living_entity_flag(LIVING_ENTITY_FLAG_SPIN_ATTACK, true);
    }

    /// Vanilla `removeEntitiesOnShoulder`: entities that rode at least a second jump off.
    pub fn remove_entities_on_shoulder(&self) {
        let Some(world) = self.level() else {
            return;
        };
        let sat_at = self.shoulder_entities.lock().time_entity_sat_on_shoulder;
        if sat_at + MIN_TICKS_ON_SHOULDER >= world.game_time() {
            return;
        }
        let left = self.shoulder_entity_left();
        self.respawn_entity_on_shoulder(&world, &left);
        self.set_shoulder_entity_left(NbtCompound::new());
        let right = self.shoulder_entity_right();
        self.respawn_entity_on_shoulder(&world, &right);
        self.set_shoulder_entity_right(NbtCompound::new());
    }

    /// Vanilla `respawnEntityOnShoulder`: loads the saved entity just above the player,
    /// owned by the player again if it is tamable.
    fn respawn_entity_on_shoulder(&self, world: &Arc<World>, tag: &NbtCompound) {
        if tag.is_empty() {
            return;
        }
        let Some(loaded) = load_entity_recursive_owned(world, tag, EntitySpawnReason::Load, |_| {})
        else {
            return;
        };
        let entity = loaded.root;
        if let Some(tamable) = entity.as_tamable_animal()
            && let Some(player) = world.players.get_by_uuid(&self.uuid())
        {
            let owner: SharedEntity = player;
            tamable.set_owner(Some(&owner));
        }
        let position = self.position();
        if entity
            .try_set_position(glam::DVec3::new(
                position.x,
                position.y + RESPAWN_HEIGHT,
                position.z,
            ))
            .is_err()
        {
            return;
        }
        entity.set_old_position_to_current();
        if let Err(error) = world.try_add_entity(entity) {
            log::debug!("failed to respawn a shoulder entity: {error}");
        }
    }

    /// Vanilla `ServerPlayer.handleShoulderEntities`, at the end of the player's `aiStep`:
    /// shoulder parrots call now and then, and falling, water, flying, sleeping and powder
    /// snow knock them off.
    pub(crate) fn handle_shoulder_entities(&self) {
        let (left, right) = {
            let shoulders = self.shoulder_entities.lock();
            (shoulders.left.clone(), shoulders.right.clone())
        };
        self.play_shoulder_entity_ambient_sound(&left);
        self.play_shoulder_entity_ambient_sound(&right);
        if self.fall_distance() > MAX_FALL_DISTANCE
            || self.is_in_water()
            || self.is_flying()
            || self.is_sleeping()
            || self.is_in_powder_snow()
        {
            self.remove_entities_on_shoulder();
        }
    }

    /// Vanilla `playShoulderEntityAmbientSound`: a shoulder parrot that is not silent now
    /// and then imitates a nearby mob, or else makes its own call.
    fn play_shoulder_entity_ambient_sound(&self, tag: &NbtCompound) {
        if tag.is_empty() || tag.byte(TAG_SILENT).is_some_and(|silent| silent != 0) {
            return;
        }
        let mut random = runtime_random();
        if random.next_i32_bounded(AMBIENT_SOUND_CHANCE) != 0 {
            return;
        }
        let is_parrot = ShoulderEntities::is_parrot(tag);
        let Some(world) = self.level() else {
            return;
        };
        if is_parrot && !ParrotEntity::imitate_nearby_mobs(&world, self, &mut random) {
            world.play_sound_at(
                ParrotEntity::ambient_sound_for(&world, &mut random),
                self.sound_source(),
                self.position(),
                AMBIENT_SOUND_VOLUME,
                ParrotEntity::pitch(&mut random),
                None,
            );
        }
    }

    /// Copies the shoulder entities of the player this one replaces (vanilla
    /// `ServerPlayer.restoreFrom`).
    pub(crate) fn restore_shoulder_entities_from(&self, old_player: &Self) {
        self.set_shoulder_entity_left(old_player.shoulder_entity_left());
        self.set_shoulder_entity_right(old_player.shoulder_entity_right());
    }
}

/// A shoulder entity saved as NBT bytes, empty for none.
pub(crate) fn shoulder_entity_to_bytes(tag: &NbtCompound) -> Vec<u8> {
    if tag.is_empty() {
        return Vec::new();
    }
    let mut bytes = Vec::new();
    tag.write(&mut bytes);
    bytes
}

/// The shoulder entity saved by [`shoulder_entity_to_bytes`].
pub(crate) fn shoulder_entity_from_bytes(bytes: &[u8]) -> NbtCompound {
    if bytes.is_empty() {
        return NbtCompound::new();
    }
    read_compound(&mut Cursor::new(bytes)).unwrap_or_default()
}

/// The entity's saved data with its id, as vanilla's shoulder entities store it.
pub(crate) fn shoulder_entity_tag(entity: &dyn Entity) -> NbtCompound {
    let mut tag = entity.nbt_for_data_compare();
    tag.insert(TAG_ID, entity.entity_type().key.to_string());
    tag
}
