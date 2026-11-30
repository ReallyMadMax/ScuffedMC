//! Vanilla `ZombieHorse`: the undead horse zombies ride, which despawns like a monster.

use std::sync::{Arc, LazyLock, Weak};

use glam::DVec3;
use steel_macros::entity_behavior;
use steel_registry::entity_type::{EntityAttachmentPoint, EntityDimensions, EntityTypeRef};
use steel_registry::item_stack::ItemStack;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_entity_data::ZombieHorseEntityData;
use steel_registry::vanilla_item_tags::ItemTag;
use steel_registry::{
    REGISTRY, TaggedRegistryExt, sound_events, vanilla_attributes, vanilla_entities,
};
use steel_utils::locks::SyncMutex;
use steel_utils::random::Random;
use steel_utils::random::legacy_random::LegacyRandom;
use steel_utils::types::InteractionHand;
use steel_utils::{DowncastType, DowncastTypeKey};

use crate::behavior::InteractionResult;
use crate::entity::abstract_horse::{
    BABY_SCALE, PassengerAttachment, abstract_horse_entity, baby_dimensions,
};
use crate::entity::ai::goal::{FloatGoal, TemptGoal};
use crate::entity::damage::DamageSource;
use crate::entity::{
    AbstractHorse, AbstractHorseBase, AgeableMob, AgeableMobBase, AnimalBase, ENTITIES, Entity,
    EntityBase, EntityBaseLoad, EntitySpawnReason, LivingEntity, LivingEntityBase, Mob, MobBase,
    SharedEntity, SpawnGroupData, SpawnRule, is_dark_enough_to_spawn,
};
use crate::inventory::equipment::EquipmentSlot;
use crate::player::Player;
use crate::world::{DifficultyInstance, ServerLevelAccessor, World};

/// Vanilla `BABY_DIMENSIONS`: the passenger sits this far below the adult's height.
const BABY_PASSENGER_DROP: f32 = 0.25;
/// Vanilla `ZombieHorse.chargeSpeedModifier`.
const CHARGE_SPEED_MODIFIER: f32 = 1.4;
/// Vanilla `BASE_JUMP_STRENGTH`.
const BASE_JUMP_STRENGTH: f64 = 0.5;
/// Vanilla `PER_RANDOM_JUMP_STRENGTH`.
const PER_RANDOM_JUMP_STRENGTH: f64 = 0.066_666_666_666_666_67;
/// Vanilla `BASE_SPEED`.
const BASE_SPEED: f64 = 9.0;
/// Vanilla `PER_RANDOM_SPEED`.
const PER_RANDOM_SPEED: f64 = 1.0;
/// Vanilla `SPEED_FACTOR`, a float the speed sum is divided by.
const SPEED_FACTOR: f32 = 42.16;

static BABY_PASSENGER: PassengerAttachment = LazyLock::new(|| {
    [EntityAttachmentPoint::new(
        0.0,
        f64::from(vanilla_entities::ZOMBIE_HORSE.dimensions.height - BABY_PASSENGER_DROP),
        0.0,
    )]
});

/// A zombie horse.
#[entity_behavior(class = "ZombieHorse", spawn_rule)]
pub struct ZombieHorseEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    ageable_base: AgeableMobBase,
    animal_base: AnimalBase,
    horse_base: AbstractHorseBase,
    entity_data: SyncMutex<ZombieHorseEntityData>,
}

// SAFETY: This key is owned by Steel and uniquely identifies `ZombieHorseEntity`.
unsafe impl DowncastType for ZombieHorseEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/zombie_horse");
}

impl ZombieHorseEntity {
    /// Vanilla `SpawnPlacements` predicate: `Monster.checkMonsterSpawnRules`, which
    /// needs darkness unless the reason ignores light, and a valid surface.
    pub(crate) const SPAWN_RULE: SpawnRule = |entity_type, level, spawn_reason, pos, random| {
        (spawn_reason.ignores_light_requirements() || is_dark_enough_to_spawn(level, pos, random))
            && <Self as Mob>::check_mob_spawn_rules(entity_type, level, spawn_reason, pos)
    };

    /// Creates a new zombie horse.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Creates a zombie horse from saved base data.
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
        {
            // Vanilla `ZombieHorse.addBehaviourGoals`.
            let mut goal_selector = mob_base.goal_selector().lock();
            goal_selector.add_goal(0, FloatGoal::new(&mob_base));
            goal_selector.add_goal(3, TemptGoal::new(1.25, Self::is_zombie_horse_food, false));
        }
        let mut entity_data = ZombieHorseEntityData::new();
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

    fn is_zombie_horse_food(item_stack: &ItemStack) -> bool {
        REGISTRY
            .items
            .is_in_tag(item_stack.item(), &ItemTag::ZOMBIE_HORSE_FOOD)
    }

    /// Vanilla `generateZombieHorseJumpStrength`.
    fn generate_jump_strength(random: &mut impl Random) -> f64 {
        BASE_JUMP_STRENGTH
            + random.next_f64() * PER_RANDOM_JUMP_STRENGTH
            + random.next_f64() * PER_RANDOM_JUMP_STRENGTH
            + random.next_f64() * PER_RANDOM_JUMP_STRENGTH
    }

    /// Vanilla `generateZombieHorseSpeed`.
    fn generate_speed(random: &mut impl Random) -> f64 {
        (BASE_SPEED
            + random.next_f64() * PER_RANDOM_SPEED
            + random.next_f64() * PER_RANDOM_SPEED
            + random.next_f64() * PER_RANDOM_SPEED)
            / f64::from(SPEED_FACTOR)
    }
}

impl AbstractHorse for ZombieHorseEntity {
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
        Some(&sound_events::ENTITY_ZOMBIE_HORSE_HURT)
    }

    fn horse_death_sound(&self) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_ZOMBIE_HORSE_DEATH)
    }

    fn horse_ambient_sound(&self) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_ZOMBIE_HORSE_AMBIENT)
    }

    fn eating_sound(&self) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_ZOMBIE_HORSE_EAT)
    }

    fn angry_sound(&self) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_ZOMBIE_HORSE_ANGRY)
    }

    /// Vanilla `ZombieHorse.isMobControlled`: a mob riding first steers it.
    fn is_mob_controlled(&self) -> bool {
        self.first_passenger()
            .is_some_and(|passenger| passenger.is_mob())
    }

    fn randomize_attributes(&self, random: &mut LegacyRandom) {
        let jump = Self::generate_jump_strength(random);
        let speed = Self::generate_speed(random);
        let mut attributes = self.attributes().lock();
        attributes.set_base_value(vanilla_attributes::JUMP_STRENGTH, jump);
        attributes.set_base_value(vanilla_attributes::MOVEMENT_SPEED, speed);
    }

    /// Vanilla `ZombieHorse.canUseSlot`: every slot.
    fn horse_can_use_slot(&self, _slot: EquipmentSlot) -> bool {
        true
    }

    /// Vanilla `ZombieHorse.canAgeUp`: zombie foals stay foals.
    fn horse_can_age_up(&self) -> bool {
        false
    }

    /// Vanilla `ZombieHorse.canFallInLove`: zombie horses never breed.
    fn horse_can_fall_in_love(&self) -> bool {
        false
    }

    fn horse_is_food(&self, item_stack: &ItemStack) -> bool {
        Self::is_zombie_horse_food(item_stack)
    }

    /// Vanilla `ZombieHorse.mobInteract`: the horse interaction without the golden
    /// dandelion pass-through.
    fn horse_mob_interact(&self, player: &Player, hand: InteractionHand) -> InteractionResult {
        self.tameable_horse_mob_interact(player, hand, false)
    }

    fn horse_breed_offspring(
        &self,
        world: &Arc<World>,
        _partner: &dyn AgeableMob,
    ) -> Option<SharedEntity> {
        ENTITIES.create(
            &vanilla_entities::ZOMBIE_HORSE,
            self.position(),
            Arc::downgrade(world),
        )
    }

    fn finalize_horse_spawn(
        &self,
        level: &dyn ServerLevelAccessor,
        difficulty: DifficultyInstance,
        spawn_reason: EntitySpawnReason,
        group_data: Option<SpawnGroupData>,
    ) -> Option<SpawnGroupData> {
        // TODO(zombie): Vanilla `ZombieHorse.finalizeSpawn` has naturally spawned zombie
        // horses carry a zombie jockey (finalized as the same reason, holding an iron
        // spear, snapped to the horse's position and yaw) that rides it.
        self.finalize_spawn_abstract_horse(level, difficulty, spawn_reason, group_data)
    }

    /// Vanilla `ZombieHorse.removeWhenFarAway`: always, like a monster.
    fn horse_remove_when_far_away(&self, _dist_sqr: f64) -> bool {
        true
    }

    /// Vanilla `ZombieHorse.canBeLeashed`.
    fn horse_can_be_leashed(&self) -> bool {
        self.is_tamed() || !self.is_mob_controlled()
    }
}

abstract_horse_entity! {
    ZombieHorseEntity;
    entity {
        /// Vanilla `ZombieHorse.interact`: any interaction keeps it from despawning.
        fn interact(
            &self,
            player: &Player,
            hand: InteractionHand,
            location: DVec3,
        ) -> InteractionResult {
            self.set_persistence_required();
            self.interact_mob(player, hand, location)
        }
    }
    living {}
    ageable {}
    animal {}
    mob {
        /// Vanilla `ZombieHorse.sunProtectionSlot`: its armor shades it.
        fn sun_protection_slot(&self) -> EquipmentSlot {
            EquipmentSlot::Body
        }

        /// Spear charges of a zombie horse's rider run faster.
        fn charge_speed_modifier(&self) -> f32 {
            CHARGE_SPEED_MODIFIER
        }
    }
    pathfinder {}
}
