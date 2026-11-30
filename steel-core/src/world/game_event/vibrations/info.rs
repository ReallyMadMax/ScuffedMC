//! Vanilla `VibrationInfo`.

use std::ptr;
use std::sync::Arc;

use glam::DVec3;
use simdnbt::borrow::NbtCompound as NbtCompoundView;
use simdnbt::owned::{NbtCompound, NbtList, NbtTag};
use steel_registry::game_events::GameEventRef;
use steel_registry::{REGISTRY, RegistryExt as _};
use steel_utils::nbt::{NbtNumeric, nbt_collection_values};
use steel_utils::{Identifier, UuidExt as _};
use uuid::Uuid;

use crate::entity::{Entity, SharedEntity};
use crate::world::World;

const GAME_EVENT_KEY: &str = "game_event";
const DISTANCE_KEY: &str = "distance";
const POS_KEY: &str = "pos";
const SOURCE_KEY: &str = "source";
const PROJECTILE_OWNER_KEY: &str = "projectile_owner";
/// Coordinates in vanilla's `Vec3.CODEC` list.
const VEC3_COMPONENTS: usize = 3;

/// One heard vibration: the game event, where it came from, and who caused it.
///
/// Like vanilla, a vibration heard this session keeps its source entity alive until it is
/// delivered, so a projectile that is gone by then still counts as the source. Saved
/// vibrations keep only the UUIDs and resolve them on delivery.
#[derive(Clone)]
pub struct VibrationInfo {
    game_event: GameEventRef,
    distance: f32,
    pos: DVec3,
    uuid: Option<Uuid>,
    projectile_owner_uuid: Option<Uuid>,
    entity: Option<SharedEntity>,
}

impl VibrationInfo {
    /// A vibration of `game_event` heard `distance` blocks from `pos`, caused by `entity`.
    #[must_use]
    pub fn new(
        world: &World,
        game_event: GameEventRef,
        distance: f32,
        pos: DVec3,
        entity: Option<&dyn Entity>,
    ) -> Self {
        Self {
            game_event,
            distance,
            pos,
            uuid: entity.map(Entity::uuid),
            projectile_owner_uuid: entity
                .and_then(Entity::projectile_owner)
                .map(|owner| owner.uuid()),
            entity: entity.and_then(|entity| Self::live_entity(world, entity)),
        }
    }

    /// The shared handle of `entity`, which game event contexts only lend out.
    fn live_entity(world: &World, entity: &dyn Entity) -> Option<SharedEntity> {
        world
            .get_entity_by_id(entity.id())
            .filter(|live| ptr::addr_eq(Arc::as_ptr(live), ptr::from_ref(entity)))
    }

    /// The vibrating game event.
    #[must_use]
    pub const fn game_event(&self) -> GameEventRef {
        self.game_event
    }

    /// The distance between the vibration and the listener when it was heard.
    #[must_use]
    pub const fn distance(&self) -> f32 {
        self.distance
    }

    /// Where the vibration came from.
    #[must_use]
    pub const fn pos(&self) -> DVec3 {
        self.pos
    }

    /// The UUID of the entity that caused the vibration.
    #[must_use]
    pub const fn uuid(&self) -> Option<Uuid> {
        self.uuid
    }

    /// The UUID of the owner of the projectile that caused the vibration.
    #[must_use]
    pub const fn projectile_owner_uuid(&self) -> Option<Uuid> {
        self.projectile_owner_uuid
    }

    /// The entity that caused the vibration, looked up by UUID once it was saved.
    #[must_use]
    pub fn get_entity(&self, world: &World) -> Option<SharedEntity> {
        self.entity
            .clone()
            .or_else(|| self.uuid.and_then(|uuid| world.get_entity_by_uuid(&uuid)))
    }

    /// The owner of the projectile that caused the vibration.
    #[must_use]
    pub fn get_projectile_owner(&self, world: &World) -> Option<SharedEntity> {
        self.get_entity(world)
            .and_then(|entity| entity.projectile_owner())
            .or_else(|| {
                self.projectile_owner_uuid
                    .and_then(|uuid| world.get_entity_by_uuid(&uuid))
            })
    }

    /// Vanilla `VibrationInfo.CODEC` decoding; `None` when any field is invalid.
    #[must_use]
    pub fn load(nbt: &NbtCompoundView<'_, '_>) -> Option<Self> {
        let game_event = nbt
            .string(GAME_EVENT_KEY)?
            .to_string()
            .parse::<Identifier>()
            .ok()
            .and_then(|key| REGISTRY.game_events.by_key(&key))?;
        let distance = nbt.get(DISTANCE_KEY)?.codec_f32()?;
        if !(0.0..=f32::MAX).contains(&distance) {
            return None;
        }
        let pos = Self::read_pos(nbt)?;
        Some(Self {
            game_event,
            distance,
            pos,
            uuid: Self::read_lenient_uuid(nbt, SOURCE_KEY),
            projectile_owner_uuid: Self::read_lenient_uuid(nbt, PROJECTILE_OWNER_KEY),
            entity: None,
        })
    }

    /// Vanilla `Vec3.CODEC`: exactly three numbers.
    fn read_pos(nbt: &NbtCompoundView<'_, '_>) -> Option<DVec3> {
        let values = nbt_collection_values(&nbt.get(POS_KEY)?.to_owned())?;
        if values.len() != VEC3_COMPONENTS {
            return None;
        }
        let coordinates = values
            .iter()
            .map(NbtNumeric::codec_f64)
            .collect::<Option<Vec<_>>>()?;
        Some(DVec3::new(coordinates[0], coordinates[1], coordinates[2]))
    }

    /// Vanilla `lenientOptionalFieldOf` with `UUIDUtil.CODEC`: a malformed UUID is no UUID.
    fn read_lenient_uuid(nbt: &NbtCompoundView<'_, '_>, key: &str) -> Option<Uuid> {
        Uuid::from_int_array(&nbt.int_array(key)?)
    }

    /// Vanilla `VibrationInfo.CODEC` encoding.
    #[must_use]
    pub fn save(&self) -> NbtCompound {
        let mut nbt = NbtCompound::new();
        nbt.insert(GAME_EVENT_KEY, self.game_event.key.to_string());
        nbt.insert(DISTANCE_KEY, self.distance);
        nbt.insert(
            POS_KEY,
            NbtTag::List(NbtList::Double(vec![self.pos.x, self.pos.y, self.pos.z])),
        );
        if let Some(uuid) = self.uuid {
            nbt.insert(SOURCE_KEY, NbtTag::IntArray(uuid.to_int_array().to_vec()));
        }
        if let Some(owner) = self.projectile_owner_uuid {
            nbt.insert(
                PROJECTILE_OWNER_KEY,
                NbtTag::IntArray(owner.to_int_array().to_vec()),
            );
        }
        nbt
    }
}
