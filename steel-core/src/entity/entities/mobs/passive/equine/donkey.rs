//! Vanilla `Donkey`: a chested horse that breeds mules with horses.

use std::sync::{Arc, LazyLock, Weak};

use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_macros::entity_behavior;
use steel_registry::entity_type::{EntityDimensions, EntityTypeRef};
use steel_registry::item_stack::ItemStack;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_entity_data::DonkeyEntityData;
use steel_registry::{sound_events, vanilla_entities};
use steel_utils::locks::SyncMutex;
use steel_utils::random::Random;
use steel_utils::random::legacy_random::LegacyRandom;
use steel_utils::types::InteractionHand;
use steel_utils::{Downcast as _, DowncastType, DowncastTypeKey};

use super::HorseEntity;
use crate::behavior::InteractionResult;
use crate::entity::abstract_horse::{
    CHESTED_BABY_SCALE, JUMP_SOUND_VOLUME, PassengerAttachment, abstract_horse_entity,
    baby_dimensions, chested_baby_passenger, runtime_random,
};
use crate::entity::damage::DamageSource;
use crate::entity::{
    AbstractChestedHorse, AbstractHorse, AbstractHorseBase, AgeableMob, AgeableMobBase, Animal,
    AnimalBase, ENTITIES, Entity, EntityBase, EntityBaseLoad, LivingEntityBase, MobBase,
    SharedEntity, SpawnRule,
};
use crate::player::Player;
use crate::world::World;

static BABY_PASSENGER: PassengerAttachment =
    LazyLock::new(|| chested_baby_passenger(&vanilla_entities::DONKEY));

/// A donkey.
#[entity_behavior(class = "Donkey", spawn_rule)]
pub struct DonkeyEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    ageable_base: AgeableMobBase,
    animal_base: AnimalBase,
    horse_base: AbstractHorseBase,
    entity_data: SyncMutex<DonkeyEntityData>,
}

// SAFETY: This key is owned by Steel and uniquely identifies `DonkeyEntity`.
unsafe impl DowncastType for DonkeyEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/donkey");
}

impl DonkeyEntity {
    /// Vanilla `SpawnPlacements` predicate: `Animal.checkAnimalSpawnRules`.
    pub(crate) const SPAWN_RULE: SpawnRule = |entity_type, level, spawn_reason, pos, random| {
        <Self as Animal>::check_animal_spawn_rules(entity_type, level, spawn_reason, pos, random)
    };

    /// Creates a new donkey.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Creates a donkey from saved base data.
    #[must_use]
    pub fn from_saved(entity_type: EntityTypeRef, load: EntityBaseLoad) -> Self {
        Self::new_with_base(
            EntityBase::from_load(load, entity_type.dimensions),
            entity_type,
        )
    }

    fn new_with_base(base: EntityBase, entity_type: EntityTypeRef) -> Self {
        let horse_base = AbstractHorseBase::new();
        let living_base = horse_base.new_living_base(entity_type);
        let mob_base = MobBase::new();
        AnimalBase::initialize_pathfinding_malus(&mob_base);
        AbstractHorseBase::register_goals(&mob_base, true);
        AbstractHorseBase::add_behaviour_goals(&mob_base);
        let mut entity_data = DonkeyEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);
        Self {
            base,
            entity_type,
            living_base,
            mob_base,
            ageable_base: AgeableMobBase::new(),
            animal_base: AnimalBase::new(),
            horse_base,
            entity_data: SyncMutex::new(entity_data),
        }
    }

    /// Vanilla `Donkey.getBreedOffspring` with an explicit random source: a mule with a
    /// horse, otherwise a donkey.
    pub(crate) fn breed_offspring_with(
        &self,
        world: &Arc<World>,
        partner: &dyn AgeableMob,
        random: &mut impl Random,
    ) -> Option<SharedEntity> {
        let baby_type = if partner.downcast_ref::<HorseEntity>().is_some() {
            &vanilla_entities::MULE
        } else {
            &vanilla_entities::DONKEY
        };
        let baby = ENTITIES.create(baby_type, self.position(), Arc::downgrade(world))?;
        self.set_offspring_attributes(partner, baby.as_living_entity()?, random);
        Some(baby)
    }
}

impl AbstractChestedHorse for DonkeyEntity {
    fn has_chest(&self) -> bool {
        *self
            .entity_data
            .lock()
            .abstract_chested_horse()
            .id_chest
            .get()
    }

    fn set_chest(&self, chest: bool) {
        self.entity_data
            .lock()
            .abstract_chested_horse_mut()
            .id_chest
            .set(chest);
    }
}

impl AbstractHorse for DonkeyEntity {
    fn abstract_horse_base(&self) -> &AbstractHorseBase {
        &self.horse_base
    }

    fn horse_flags(&self) -> i8 {
        *self.entity_data.lock().abstract_horse().id_flags.get()
    }

    fn set_horse_flags(&self, flags: i8) {
        self.entity_data
            .lock()
            .abstract_horse_mut()
            .id_flags
            .set(flags);
    }

    fn horse_baby_dimensions(&self) -> EntityDimensions {
        baby_dimensions(self.entity_type, &*BABY_PASSENGER, CHESTED_BABY_SCALE)
    }

    fn can_gallop(&self) -> bool {
        false
    }

    fn inventory_columns(&self) -> usize {
        self.chested_inventory_columns()
    }

    fn horse_hurt_sound(&self, _source: &DamageSource) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_DONKEY_HURT)
    }

    fn horse_death_sound(&self) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_DONKEY_DEATH)
    }

    fn horse_ambient_sound(&self) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_DONKEY_AMBIENT)
    }

    fn eating_sound(&self) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_DONKEY_EAT)
    }

    fn angry_sound(&self) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_DONKEY_ANGRY)
    }

    fn play_jump_sound(&self) {
        self.play_sound(&sound_events::ENTITY_DONKEY_JUMP, JUMP_SOUND_VOLUME, 1.0);
    }

    fn randomize_attributes(&self, random: &mut LegacyRandom) {
        self.randomize_chested_attributes(random);
    }

    fn try_equip_chest(
        &self,
        player: &Player,
        hand: InteractionHand,
        item_stack: &ItemStack,
    ) -> bool {
        self.try_equip_chest_chested(player, hand, item_stack)
    }

    fn horse_mob_interact(&self, player: &Player, hand: InteractionHand) -> InteractionResult {
        self.tameable_horse_mob_interact(player, hand, true)
    }

    /// Vanilla `Donkey.canMate`: with another donkey or a horse, both ready to parent.
    fn horse_can_mate(&self, partner: &dyn Animal) -> bool {
        if partner.id() == self.id() {
            return false;
        }
        let partner_donkey = partner
            .downcast_ref::<Self>()
            .map(|donkey| donkey as &dyn AbstractHorse);
        let partner_horse = partner
            .downcast_ref::<HorseEntity>()
            .map(|horse| horse as &dyn AbstractHorse);
        partner_donkey
            .or(partner_horse)
            .is_some_and(|partner| self.can_parent() && partner.can_parent())
    }

    fn horse_breed_offspring(
        &self,
        world: &Arc<World>,
        partner: &dyn AgeableMob,
    ) -> Option<SharedEntity> {
        self.breed_offspring_with(world, partner, &mut runtime_random())
    }

    fn drop_horse_equipment(&self) {
        self.drop_chested_equipment();
    }

    fn save_horse(&self, nbt: &mut NbtCompound) {
        self.save_chested_horse(nbt);
    }

    fn load_horse(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.load_chested_horse(nbt);
    }
}

abstract_horse_entity! {
    DonkeyEntity;
    entity {}
    living {}
    ageable {}
    animal {}
    mob {}
    pathfinder {}
}
