//! Vanilla `Horse`: coats and markings, horse armor, and breeding with horses and
//! donkeys.

use std::sync::{Arc, LazyLock, Weak};

use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_macros::entity_behavior;
use steel_registry::data_components::vanilla_components::HORSE_VARIANT;
use steel_registry::entity_type::{EntityAttachmentPoint, EntityDimensions, EntityTypeRef};
use steel_registry::item_stack::ItemStack;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::sound_types::SoundType;
use steel_registry::vanilla_entity_data::HorseEntityData;
use steel_registry::{HorseVariant, sound_events, vanilla_attributes, vanilla_entities};
use steel_utils::locks::SyncMutex;
use steel_utils::nbt::NbtValueInput as _;
use steel_utils::random::Random;
use steel_utils::random::legacy_random::LegacyRandom;
use steel_utils::types::InteractionHand;
use steel_utils::{Downcast as _, DowncastType, DowncastTypeKey};

use super::{DonkeyEntity, Markings};
use crate::behavior::InteractionResult;
use crate::entity::abstract_horse::{
    BABY_SCALE, PassengerAttachment, abstract_horse_entity, baby_dimensions,
    generate_jump_strength, generate_max_health, generate_speed, runtime_random,
};
use crate::entity::damage::DamageSource;
use crate::entity::{
    AbstractHorse, AbstractHorseBase, AgeableMob, AgeableMobBase, AgeableMobGroupData, Animal,
    AnimalBase, ENTITIES, Entity, EntityBase, EntityBaseLoad, EntitySpawnReason, LivingEntity,
    LivingEntityBase, MobBase, SharedEntity, SpawnGroupData, SpawnRule,
};
use crate::inventory::equipment::EquipmentSlot;
use crate::player::Player;
use crate::world::{DifficultyInstance, ServerLevelAccessor, World};

/// Vanilla `BABY_DIMENSIONS`: the passenger sits this far below the adult's height.
const BABY_PASSENGER_DROP: f32 = 0.125;
/// Vanilla `playGallopSound`: a gallop breathes one time in this many.
const GALLOP_BREATHE_CHANCE: i32 = 10;
/// Vanilla `playGallopSound`: the breath's share of the block's volume.
const GALLOP_BREATHE_VOLUME_SCALE: f32 = 0.6;
/// Vanilla `getBreedOffspring`: rolls out of this many pick the coat...
const COAT_ROLLS: i32 = 9;
/// ...the first this many take this parent's coat, the next as many the partner's...
const COAT_PARENT_ROLLS: i32 = 4;
/// Vanilla `getBreedOffspring`: rolls out of this many pick the markings...
const MARKINGS_ROLLS: i32 = 5;
/// ...the first this many take this parent's markings, the next as many the partner's.
const MARKINGS_PARENT_ROLLS: i32 = 2;
/// The low byte of the packed variant holds the coat, the next one the markings.
const COAT_MASK: i32 = 0xFF;
const MARKINGS_SHIFT: i32 = 8;
const MARKINGS_MASK: i32 = 0xFF00;

static BABY_PASSENGER: PassengerAttachment = LazyLock::new(|| {
    [EntityAttachmentPoint::new(
        0.0,
        f64::from(vanilla_entities::HORSE.dimensions.height - BABY_PASSENGER_DROP),
        0.0,
    )]
});

/// Vanilla `Horse.HorseGroupData`: a spawn group shares one coat.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HorseGroupData {
    ageable: AgeableMobGroupData,
    variant: HorseVariant,
}

impl HorseGroupData {
    const fn new(variant: HorseVariant) -> Self {
        Self {
            ageable: AgeableMobGroupData::with_should_spawn_baby(true),
            variant,
        }
    }

    /// The group's shared coat.
    #[must_use]
    pub const fn variant(&self) -> HorseVariant {
        self.variant
    }

    /// The group's ageable part.
    pub(crate) const fn ageable_mut(&mut self) -> &mut AgeableMobGroupData {
        &mut self.ageable
    }
}

/// A horse.
#[entity_behavior(class = "Horse", spawn_rule)]
pub struct HorseEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    ageable_base: AgeableMobBase,
    animal_base: AnimalBase,
    horse_base: AbstractHorseBase,
    entity_data: SyncMutex<HorseEntityData>,
}

// SAFETY: This key is owned by Steel and uniquely identifies `HorseEntity`.
unsafe impl DowncastType for HorseEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/horse");
}

impl HorseEntity {
    /// Vanilla `SpawnPlacements` predicate: `Animal.checkAnimalSpawnRules`.
    pub(crate) const SPAWN_RULE: SpawnRule = |entity_type, level, spawn_reason, pos, random| {
        <Self as Animal>::check_animal_spawn_rules(entity_type, level, spawn_reason, pos, random)
    };

    /// Creates a new horse.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Creates a horse from saved base data.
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
        let mut entity_data = HorseEntityData::new();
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

    fn type_variant(&self) -> i32 {
        *self.entity_data.lock().id_type_variant.get()
    }

    fn set_type_variant(&self, packed: i32) {
        self.entity_data.lock().id_type_variant.set(packed);
    }

    /// The horse's coat.
    #[must_use]
    pub fn variant(&self) -> HorseVariant {
        HorseVariant::by_id(self.type_variant() & COAT_MASK)
    }

    /// Changes the coat, keeping the markings.
    pub fn set_variant(&self, variant: HorseVariant) {
        self.set_type_variant(variant.id() & COAT_MASK | self.type_variant() & !COAT_MASK);
    }

    /// The horse's markings.
    #[must_use]
    pub fn markings(&self) -> Markings {
        Markings::by_id((self.type_variant() & MARKINGS_MASK) >> MARKINGS_SHIFT)
    }

    /// Sets the coat and markings together (vanilla `setVariantAndMarkings`).
    pub fn set_variant_and_markings(&self, variant: HorseVariant, markings: Markings) {
        self.set_type_variant(
            variant.id() & COAT_MASK | markings.id() << MARKINGS_SHIFT & MARKINGS_MASK,
        );
    }

    /// Vanilla `Horse.getBreedOffspring` for a horse partner: the foal takes a parent's
    /// coat or markings, or rarely a random one.
    fn pick_foal_looks(
        &self,
        partner: &Self,
        random: &mut impl Random,
    ) -> (HorseVariant, Markings) {
        let coat_roll = random.next_i32_bounded(COAT_ROLLS);
        let variant = if coat_roll < COAT_PARENT_ROLLS {
            self.variant()
        } else if coat_roll < COAT_PARENT_ROLLS * 2 {
            partner.variant()
        } else {
            HorseVariant::VALUES
                [random.next_i32_bounded(HorseVariant::VALUES.len() as i32) as usize]
        };
        let markings_roll = random.next_i32_bounded(MARKINGS_ROLLS);
        let markings = if markings_roll < MARKINGS_PARENT_ROLLS {
            self.markings()
        } else if markings_roll < MARKINGS_PARENT_ROLLS * 2 {
            partner.markings()
        } else {
            Markings::VALUES[random.next_i32_bounded(Markings::VALUES.len() as i32) as usize]
        };
        (variant, markings)
    }

    /// Vanilla `Horse.getBreedOffspring` with an explicit random source.
    pub(crate) fn breed_offspring_with(
        &self,
        world: &Arc<World>,
        partner: &dyn AgeableMob,
        random: &mut impl Random,
    ) -> Option<SharedEntity> {
        if partner.downcast_ref::<DonkeyEntity>().is_some() {
            let baby = ENTITIES.create(
                &vanilla_entities::MULE,
                self.position(),
                Arc::downgrade(world),
            )?;
            self.set_offspring_attributes(partner, baby.as_living_entity()?, random);
            return Some(baby);
        }
        let partner_horse = partner.downcast_ref::<Self>()?;
        let baby = ENTITIES.create(
            &vanilla_entities::HORSE,
            self.position(),
            Arc::downgrade(world),
        )?;
        let (variant, markings) = self.pick_foal_looks(partner_horse, random);
        baby.downcast_ref::<Self>()?
            .set_variant_and_markings(variant, markings);
        self.set_offspring_attributes(partner, baby.as_living_entity()?, random);
        Some(baby)
    }

    fn breathe_sound(&self) -> SoundEventRef {
        self.baby_or(
            &sound_events::ENTITY_BABY_HORSE_BREATHE,
            &sound_events::ENTITY_HORSE_BREATHE,
        )
    }

    fn baby_or(&self, baby: SoundEventRef, adult: SoundEventRef) -> SoundEventRef {
        if AgeableMob::is_baby(self) {
            baby
        } else {
            adult
        }
    }
}

impl AbstractHorse for HorseEntity {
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
        baby_dimensions(self.entity_type, &*BABY_PASSENGER, BABY_SCALE)
    }

    fn horse_hurt_sound(&self, _source: &DamageSource) -> Option<SoundEventRef> {
        Some(self.baby_or(
            &sound_events::ENTITY_BABY_HORSE_HURT,
            &sound_events::ENTITY_HORSE_HURT,
        ))
    }

    fn horse_death_sound(&self) -> Option<SoundEventRef> {
        Some(self.baby_or(
            &sound_events::ENTITY_BABY_HORSE_DEATH,
            &sound_events::ENTITY_HORSE_DEATH,
        ))
    }

    fn horse_ambient_sound(&self) -> Option<SoundEventRef> {
        Some(self.baby_or(
            &sound_events::ENTITY_BABY_HORSE_AMBIENT,
            &sound_events::ENTITY_HORSE_AMBIENT,
        ))
    }

    fn eating_sound(&self) -> Option<SoundEventRef> {
        Some(self.baby_or(
            &sound_events::ENTITY_BABY_HORSE_EAT,
            &sound_events::ENTITY_HORSE_EAT,
        ))
    }

    fn angry_sound(&self) -> Option<SoundEventRef> {
        Some(self.baby_or(
            &sound_events::ENTITY_BABY_HORSE_ANGRY,
            &sound_events::ENTITY_HORSE_ANGRY,
        ))
    }

    fn play_gallop_sound(&self, sound_type: &SoundType) {
        self.play_gallop_step(sound_type);
        if rand::random_range(0..GALLOP_BREATHE_CHANCE) == 0 {
            self.play_sound(
                self.breathe_sound(),
                sound_type.volume * GALLOP_BREATHE_VOLUME_SCALE,
                sound_type.pitch,
            );
        }
    }

    fn randomize_attributes(&self, random: &mut LegacyRandom) {
        let mut attributes = self.attributes().lock();
        attributes.set_base_value(
            vanilla_attributes::MAX_HEALTH,
            f64::from(generate_max_health(random)),
        );
        attributes.set_base_value(vanilla_attributes::MOVEMENT_SPEED, generate_speed(random));
        attributes.set_base_value(
            vanilla_attributes::JUMP_STRENGTH,
            generate_jump_strength(random),
        );
    }

    /// Vanilla `Horse.canUseSlot`: every slot, saddle included.
    fn horse_can_use_slot(&self, _slot: EquipmentSlot) -> bool {
        true
    }

    fn horse_mob_interact(&self, player: &Player, hand: InteractionHand) -> InteractionResult {
        self.tameable_horse_mob_interact(player, hand, true)
    }

    /// Vanilla `Horse.canMate`: with another horse or a donkey, both ready to parent.
    fn horse_can_mate(&self, partner: &dyn Animal) -> bool {
        if partner.id() == self.id() {
            return false;
        }
        let partner_horse = partner
            .downcast_ref::<Self>()
            .map(|horse| horse as &dyn AbstractHorse);
        let partner_donkey = partner
            .downcast_ref::<DonkeyEntity>()
            .map(|donkey| donkey as &dyn AbstractHorse);
        partner_horse
            .or(partner_donkey)
            .is_some_and(|partner| self.can_parent() && partner.can_parent())
    }

    fn horse_breed_offspring(
        &self,
        world: &Arc<World>,
        partner: &dyn AgeableMob,
    ) -> Option<SharedEntity> {
        self.breed_offspring_with(world, partner, &mut runtime_random())
    }

    fn finalize_horse_spawn(
        &self,
        level: &dyn ServerLevelAccessor,
        difficulty: DifficultyInstance,
        spawn_reason: EntitySpawnReason,
        group_data: Option<SpawnGroupData>,
    ) -> Option<SpawnGroupData> {
        let mut random = runtime_random();
        let group_data = match group_data {
            Some(SpawnGroupData::Horse(group)) => group,
            _ => HorseGroupData::new(
                HorseVariant::VALUES
                    [random.next_i32_bounded(HorseVariant::VALUES.len() as i32) as usize],
            ),
        };
        let markings =
            Markings::VALUES[random.next_i32_bounded(Markings::VALUES.len() as i32) as usize];
        self.set_variant_and_markings(group_data.variant(), markings);
        self.finalize_spawn_abstract_horse(
            level,
            difficulty,
            spawn_reason,
            Some(SpawnGroupData::Horse(group_data)),
        )
    }

    fn apply_horse_item_components(&self, item_stack: &ItemStack) {
        if let Some(variant) = item_stack.get(HORSE_VARIANT) {
            self.set_variant(*variant);
        }
    }

    fn save_horse(&self, nbt: &mut NbtCompound) {
        self.save_abstract_horse(nbt);
        nbt.insert("Variant", self.type_variant());
    }

    fn load_horse(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.load_abstract_horse(nbt);
        self.set_type_variant(nbt.int_value("Variant").unwrap_or(0));
    }
}

abstract_horse_entity! {
    HorseEntity;
    entity {}
    living {
        /// Vanilla `Horse.hurtArmor`: hits wear the horse armor.
        fn hurt_armor(&self, source: &DamageSource, damage: f32) {
            self.do_hurt_equipment(source, damage, &[EquipmentSlot::Body]);
        }
    }
    ageable {}
    animal {}
    mob {}
    pathfinder {}
}
