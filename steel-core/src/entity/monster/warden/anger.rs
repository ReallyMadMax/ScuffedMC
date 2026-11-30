//! Vanilla `AngerLevel` and `AngerManagement`: how angry a warden is at each suspect.

use std::mem;

use simdnbt::borrow::NbtCompound as NbtCompoundView;
use simdnbt::owned::{NbtCompound, NbtList, NbtTag};
use steel_registry::sound_event::SoundEventRef;
use steel_registry::{sound_events, vanilla_entities};
use steel_utils::UuidExt as _;
use steel_utils::nbt::NbtValueInput as _;
use uuid::Uuid;

use crate::entity::{Entity, RemovalReason, SharedEntity};
use crate::world::World;

/// Vanilla `AngerLevel`: the warden's mood, from its anger.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AngerLevel {
    /// Below agitation.
    Calm,
    /// From 40 anger.
    Agitated,
    /// From 80 anger: it hunts.
    Angry,
}

impl AngerLevel {
    /// Vanilla `SORTED_LEVELS`: the levels from the highest minimum anger down.
    const SORTED_LEVELS: [Self; 3] = [Self::Angry, Self::Agitated, Self::Calm];

    /// The least anger this level needs.
    #[must_use]
    pub const fn minimum_anger(self) -> i32 {
        match self {
            Self::Calm => 0,
            Self::Agitated => 40,
            Self::Angry => 80,
        }
    }

    /// Vanilla `getAmbientSound`.
    #[must_use]
    pub const fn ambient_sound(self) -> SoundEventRef {
        match self {
            Self::Calm => &sound_events::ENTITY_WARDEN_AMBIENT,
            Self::Agitated => &sound_events::ENTITY_WARDEN_AGITATED,
            Self::Angry => &sound_events::ENTITY_WARDEN_ANGRY,
        }
    }

    /// Vanilla `getListeningSound`.
    #[must_use]
    pub const fn listening_sound(self) -> SoundEventRef {
        match self {
            Self::Calm => &sound_events::ENTITY_WARDEN_LISTENING,
            Self::Agitated | Self::Angry => &sound_events::ENTITY_WARDEN_LISTENING_ANGRY,
        }
    }

    /// Vanilla `byAnger`: the highest level whose minimum `anger` reaches.
    #[must_use]
    pub fn by_anger(anger: i32) -> Self {
        Self::SORTED_LEVELS
            .into_iter()
            .find(|level| anger >= level.minimum_anger())
            .unwrap_or(Self::Calm)
    }

    /// Vanilla `isAngry`.
    #[must_use]
    pub fn is_angry(self) -> bool {
        self == Self::Angry
    }
}

/// One entity the warden is angry at.
struct Suspect {
    entity: SharedEntity,
    anger: i32,
}

/// Vanilla `AngerManagement`.
///
/// Vanilla keeps the suspects in a list beside an anger map keyed by entity; Steel keeps
/// each suspect with its anger. Anger at entities that are not loaded is kept by UUID
/// until they load again.
pub struct AngerManagement {
    conversion_delay: i32,
    highest_anger: i32,
    suspects: Vec<Suspect>,
    anger_by_uuid: Vec<(Uuid, i32)>,
}

impl AngerManagement {
    /// Vanilla `CONVERSION_DELAY`: ticks between looking up the UUID-only suspects.
    pub const CONVERSION_DELAY: i32 = 2;
    /// Vanilla `MAX_ANGER`.
    pub const MAX_ANGER: i32 = 150;
    /// Vanilla `DEFAULT_ANGER_DECREASE`.
    const ANGER_DECREASE: i32 = 1;
    const NBT_SUSPECTS: &'static str = "suspects";
    const NBT_UUID: &'static str = "uuid";
    const NBT_ANGER: &'static str = "anger";

    /// Vanilla `new AngerManagement(filter, angerByUuid)`.
    #[must_use]
    pub fn new(anger_by_uuid: Vec<(Uuid, i32)>) -> Self {
        Self {
            conversion_delay: rand::random_range(0..=Self::CONVERSION_DELAY),
            highest_anger: 0,
            suspects: Vec::new(),
            anger_by_uuid,
        }
    }

    /// Vanilla `tick`: cools the anger at every suspect by one and forgets those whose
    /// anger runs out, are no longer valid, or are gone.
    pub fn tick(&mut self, world: &World, valid_entity: impl Fn(&dyn Entity) -> bool) {
        self.conversion_delay -= 1;
        if self.conversion_delay <= 0 {
            self.convert_from_uuids(world);
            self.conversion_delay = Self::CONVERSION_DELAY;
        }

        self.anger_by_uuid.retain_mut(|(_, anger)| {
            if *anger <= Self::ANGER_DECREASE {
                return false;
            }
            *anger -= Self::ANGER_DECREASE;
            true
        });

        let mut unloaded = Vec::new();
        self.suspects.retain_mut(|suspect| {
            let removal_reason = suspect.entity.removal_reason();
            if suspect.anger > Self::ANGER_DECREASE
                && valid_entity(suspect.entity.as_ref())
                && removal_reason.is_none()
            {
                suspect.anger -= Self::ANGER_DECREASE;
                return true;
            }
            if suspect.anger > Self::ANGER_DECREASE
                && matches!(
                    removal_reason,
                    Some(
                        RemovalReason::ChangedWorld
                            | RemovalReason::UnloadedToChunk
                            | RemovalReason::UnloadedWithPlayer
                    )
                )
            {
                unloaded.push((suspect.entity.uuid(), suspect.anger - Self::ANGER_DECREASE));
            }
            false
        });
        for (uuid, anger) in unloaded {
            self.put_uuid_anger(uuid, anger);
        }

        self.sort_and_update_highest_anger();
    }

    fn put_uuid_anger(&mut self, uuid: Uuid, anger: i32) {
        if let Some(entry) = self
            .anger_by_uuid
            .iter_mut()
            .find(|(seen, _)| *seen == uuid)
        {
            entry.1 = anger;
        } else {
            self.anger_by_uuid.push((uuid, anger));
        }
    }

    /// Vanilla `sortAndUpdateHighestAnger`. Vanilla's comparator records the highest anger
    /// it compares, which over a full sort is the highest anger of any suspect.
    fn sort_and_update_highest_anger(&mut self) {
        self.suspects.sort_by(|left, right| {
            let left_angry = AngerLevel::by_anger(left.anger).is_angry();
            let right_angry = AngerLevel::by_anger(right.anger).is_angry();
            right_angry
                .cmp(&left_angry)
                .then_with(|| Self::is_player(&right.entity).cmp(&Self::is_player(&left.entity)))
                .then_with(|| right.anger.cmp(&left.anger))
        });
        self.highest_anger = self
            .suspects
            .iter()
            .map(|suspect| suspect.anger)
            .max()
            .unwrap_or(0);
    }

    fn is_player(entity: &SharedEntity) -> bool {
        entity.entity_type() == &vanilla_entities::PLAYER
    }

    /// Vanilla `convertFromUuids`: turns the UUID-only suspects that are loaded now into
    /// suspects.
    fn convert_from_uuids(&mut self, world: &World) {
        let mut remaining = Vec::with_capacity(self.anger_by_uuid.len());
        for (uuid, anger) in mem::take(&mut self.anger_by_uuid) {
            if let Some(entity) = world.get_entity_by_uuid(&uuid) {
                self.suspects.push(Suspect { entity, anger });
            } else {
                remaining.push((uuid, anger));
            }
        }
        self.anger_by_uuid = remaining;
    }

    fn suspect_index(&self, entity: &dyn Entity) -> Option<usize> {
        let id = entity.id();
        self.suspects
            .iter()
            .position(|suspect| suspect.entity.id() == id)
    }

    /// Vanilla `increaseAnger`: returns the new anger at `entity`.
    pub fn increase_anger(&mut self, entity: &SharedEntity, increment: i32) -> i32 {
        let anger = if let Some(index) = self.suspect_index(entity.as_ref()) {
            let suspect = &mut self.suspects[index];
            suspect.anger = (suspect.anger + increment).min(Self::MAX_ANGER);
            suspect.anger
        } else {
            let uuid = entity.uuid();
            let serialized = self
                .anger_by_uuid
                .iter()
                .position(|(seen, _)| *seen == uuid)
                .map_or(0, |index| self.anger_by_uuid.remove(index).1);
            let anger = increment.min(Self::MAX_ANGER) + serialized;
            self.suspects.push(Suspect {
                entity: SharedEntity::clone(entity),
                anger,
            });
            anger
        };
        self.sort_and_update_highest_anger();
        anger
    }

    /// Vanilla `clearAnger`.
    pub fn clear_anger(&mut self, entity: &dyn Entity) {
        if let Some(index) = self.suspect_index(entity) {
            self.suspects.remove(index);
        }
        self.sort_and_update_highest_anger();
    }

    /// Vanilla `getActiveAnger`: the anger at `current_target`, or the highest anger when
    /// there is none.
    #[must_use]
    pub fn active_anger(&self, current_target: Option<&dyn Entity>) -> i32 {
        let Some(target) = current_target else {
            return self.highest_anger;
        };
        self.suspect_index(target)
            .map_or(0, |index| self.suspects[index].anger)
    }

    /// Vanilla `getActiveEntity`: the first suspect `filter` accepts, if it is living.
    #[must_use]
    pub fn active_entity(&self, filter: impl Fn(&dyn Entity) -> bool) -> Option<SharedEntity> {
        self.suspects
            .iter()
            .find(|suspect| filter(suspect.entity.as_ref()))
            .filter(|suspect| suspect.entity.as_living_entity().is_some())
            .map(|suspect| SharedEntity::clone(&suspect.entity))
    }

    /// Vanilla `AngerManagement.codec` encoding.
    #[must_use]
    pub fn save(&self) -> NbtCompound {
        let entries = self
            .suspects
            .iter()
            .map(|suspect| (suspect.entity.uuid(), suspect.anger))
            .chain(self.anger_by_uuid.iter().copied())
            .map(|(uuid, anger)| {
                let mut entry = NbtCompound::new();
                entry.insert(
                    Self::NBT_UUID,
                    NbtTag::IntArray(uuid.to_int_array().to_vec()),
                );
                entry.insert(Self::NBT_ANGER, NbtTag::Int(anger));
                entry
            })
            .collect();
        let mut nbt = NbtCompound::new();
        nbt.insert(Self::NBT_SUSPECTS, NbtTag::List(NbtList::Compound(entries)));
        nbt
    }

    /// Vanilla `AngerManagement.codec` decoding. Like vanilla's lenient field, one bad
    /// entry drops the whole suspect list.
    #[must_use]
    pub fn load(nbt: &NbtCompoundView<'_, '_>) -> Self {
        let anger_by_uuid = nbt
            .list(Self::NBT_SUSPECTS)
            .and_then(|list| list.compounds())
            .and_then(|entries| {
                entries
                    .into_iter()
                    .map(|entry| {
                        let uuid = Uuid::from_int_array(&entry.int_array(Self::NBT_UUID)?)?;
                        let anger = entry
                            .int_value(Self::NBT_ANGER)
                            .filter(|anger| *anger >= 0)?;
                        Some((uuid, anger))
                    })
                    .collect::<Option<Vec<_>>>()
            })
            .unwrap_or_default();
        Self::new(anger_by_uuid)
    }

    /// The suspects and their anger, in order.
    #[cfg(test)]
    pub(crate) fn suspects(&self) -> Vec<(i32, i32)> {
        self.suspects
            .iter()
            .map(|suspect| (suspect.entity.id(), suspect.anger))
            .collect()
    }

    /// The anger kept by UUID for suspects that are not loaded.
    #[cfg(test)]
    pub(crate) fn anger_by_uuid(&self) -> &[(Uuid, i32)] {
        &self.anger_by_uuid
    }
}

impl Default for AngerManagement {
    fn default() -> Self {
        Self::new(Vec::new())
    }
}

#[cfg(test)]
mod tests;
