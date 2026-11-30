//! Vanilla `TraderLlama`: the llamas wandering traders lead, which leave with them.

use std::sync::{Arc, Weak};

use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_macros::entity_behavior;
use steel_registry::data_components::vanilla_components::LLAMA_VARIANT;
use steel_registry::entity_type::{EntityDimensions, EntityTypeRef};
use steel_registry::item_stack::ItemStack;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_entity_data::TraderLlamaEntityData;
use steel_registry::vanilla_item_tags::ItemTag;
use steel_registry::{LlamaVariant, REGISTRY, TaggedRegistryExt, sound_events, vanilla_entities};
use steel_utils::locks::SyncMutex;
use steel_utils::nbt::NbtValueInput as _;
use steel_utils::random::legacy_random::LegacyRandom;
use steel_utils::types::InteractionHand;
use steel_utils::{BlockPos, BlockStateId, Downcast as _, DowncastType, DowncastTypeKey};

use super::llama::{
    BABY_PASSENGER, BABY_SCALE, FOLLOW_LEASH_SPEED, MAX_TEMPER, SPIT_UNCERTAINTY, STEP_VOLUME,
    llama_horse, new_llama_bases,
};
use super::{Llama, LlamaBase};
use crate::behavior::InteractionResult;
use crate::entity::abstract_horse::{abstract_horse_entity, baby_dimensions, runtime_random};
use crate::entity::ai::goal::{
    NearestAttackableTargetGoal, PanicGoal, TraderLlamaDefendWanderingTraderGoal,
};
use crate::entity::damage::DamageSource;
use crate::entity::entities::WanderingTraderEntity;
use crate::entity::leash::Leashable as _;
use crate::entity::{
    AbstractChestedHorse, AbstractHorse, AbstractHorseBase, AgeableMob, AgeableMobBase,
    AgeableMobGroupData, Animal, AnimalBase, ENTITIES, Entity, EntityBase, EntityBaseLoad,
    EntitySpawnReason, LivingEntity, LivingEntityBase, Mob, MobBase, RemovalReason, SharedEntity,
    SpawnGroupData, SpawnRule,
};
use crate::inventory::equipment::EquipmentSlot;
use crate::physics::MoveResult;
use crate::player::Player;
use crate::world::{DifficultyInstance, ServerLevelAccessor, World};

/// Vanilla `DEFAULT_DESPAWN_DELAY`: ticks before a lone trader llama leaves.
const DEFAULT_DESPAWN_DELAY: i32 = 47_999;

/// A trader llama.
#[entity_behavior(class = "TraderLlama", spawn_rule)]
pub struct TraderLlamaEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    ageable_base: AgeableMobBase,
    animal_base: AnimalBase,
    horse_base: AbstractHorseBase,
    llama_base: LlamaBase,
    despawn_delay: SyncMutex<i32>,
    entity_data: SyncMutex<TraderLlamaEntityData>,
}

// SAFETY: This key is owned by Steel and uniquely identifies `TraderLlamaEntity`.
unsafe impl DowncastType for TraderLlamaEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/trader_llama");
}

impl TraderLlamaEntity {
    /// Vanilla `SpawnPlacements` predicate: `Animal.checkAnimalSpawnRules`.
    pub(crate) const SPAWN_RULE: SpawnRule = |entity_type, level, spawn_reason, pos, random| {
        <Self as Animal>::check_animal_spawn_rules(entity_type, level, spawn_reason, pos, random)
    };

    /// Creates a new trader llama.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Creates a trader llama from saved base data.
    #[must_use]
    pub fn from_saved(entity_type: EntityTypeRef, load: EntityBaseLoad) -> Self {
        Self::new_with_base(
            EntityBase::from_load(load, entity_type.dimensions),
            entity_type,
        )
    }

    fn new_with_base(base: EntityBase, entity_type: EntityTypeRef) -> Self {
        let (horse_base, living_base, mob_base) = new_llama_bases(entity_type);
        // Vanilla `TraderLlama.registerGoals`, after the llama's.
        mob_base
            .goal_selector()
            .lock()
            .add_goal(1, PanicGoal::new(2.0));
        mob_base
            .target_selector()
            .lock()
            .add_goal(1, TraderLlamaDefendWanderingTraderGoal::new());
        mob_base.target_selector().lock().add_goal(
            2,
            NearestAttackableTargetGoal::new(true, |target, _| {
                target.as_zombie().is_some()
                    && target.entity_type() != &vanilla_entities::ZOMBIFIED_PIGLIN
            }),
        );
        // TODO(illager): Vanilla adds a `NearestAttackableTargetGoal<AbstractIllager>`
        // (must see) at target priority 2.
        let mut entity_data = TraderLlamaEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);
        Self {
            base,
            entity_type,
            living_base,
            mob_base,
            ageable_base: AgeableMobBase::new(),
            animal_base: AnimalBase::new(),
            horse_base,
            llama_base: LlamaBase::default(),
            despawn_delay: SyncMutex::new(DEFAULT_DESPAWN_DELAY),
            entity_data: SyncMutex::new(entity_data),
        }
    }

    /// Ticks left before this trader llama leaves.
    #[must_use]
    pub fn despawn_delay(&self) -> i32 {
        *self.despawn_delay.lock()
    }

    /// Vanilla `setDespawnDelay`.
    pub fn set_despawn_delay(&self, despawn_delay: i32) {
        *self.despawn_delay.lock() = despawn_delay;
    }

    /// Vanilla `canDespawn`: untamed, unkept, free (or led only by its trader) and not
    /// carrying exactly one player.
    fn can_despawn(&self) -> bool {
        !self.is_tamed()
            && !self.is_leashed_to_something_other_than_the_wandering_trader()
            && !self.has_exactly_one_player_passenger()
            && !self.is_age_locked()
            && !self.is_persistence_required()
    }

    /// Vanilla `isLeashedToWanderingTrader`: the trader leading it, if one does.
    fn leading_wandering_trader(&self) -> Option<SharedEntity> {
        self.leash_holder()
            .filter(|holder| holder.downcast_ref::<WanderingTraderEntity>().is_some())
    }

    /// Vanilla `isLeashedToSomethingOtherThanTheWanderingTrader`.
    fn is_leashed_to_something_other_than_the_wandering_trader(&self) -> bool {
        self.is_leashed() && self.leading_wandering_trader().is_none()
    }

    /// Vanilla `maybeDespawn`: counts down (along with its trader, if led by one) and
    /// leaves when the time is up.
    fn maybe_despawn(&self) {
        if !self.can_despawn() {
            return;
        }
        let despawn_delay = self
            .leading_wandering_trader()
            .and_then(|holder| {
                holder
                    .downcast_ref::<WanderingTraderEntity>()
                    .map(WanderingTraderEntity::despawn_delay)
            })
            .unwrap_or_else(|| self.despawn_delay())
            - 1;
        self.set_despawn_delay(despawn_delay);
        if despawn_delay <= 0 {
            self.remove_leash();
            self.set_removed(RemovalReason::Discarded);
        }
    }
}

impl Llama for TraderLlamaEntity {
    fn llama_base(&self) -> &LlamaBase {
        &self.llama_base
    }

    fn strength(&self) -> i32 {
        *self.entity_data.lock().llama().strength.get()
    }

    fn set_synced_strength(&self, strength: i32) {
        self.entity_data.lock().llama_mut().strength.set(strength);
    }

    fn variant(&self) -> LlamaVariant {
        LlamaVariant::by_id(*self.entity_data.lock().llama().variant.get())
    }

    fn set_variant(&self, variant: LlamaVariant) {
        self.entity_data
            .lock()
            .llama_mut()
            .variant
            .set(variant.id());
    }

    fn is_trader_llama(&self) -> bool {
        true
    }

    /// Vanilla `TraderLlama.makeNewLlama`: a trader llama that stays.
    fn make_new_llama(&self, world: &Arc<World>) -> Option<SharedEntity> {
        let baby = ENTITIES.create(
            &vanilla_entities::TRADER_LLAMA,
            self.position(),
            Arc::downgrade(world),
        )?;
        if let Some(mob) = baby.as_mob() {
            mob.set_persistence_required();
        }
        Some(baby)
    }
}

llama_horse!(TraderLlamaEntity {
    /// Vanilla `TraderLlama.doPlayerRide`.
    fn do_player_ride(&self, player: &Player) {
        if self.leading_wandering_trader().is_some() {
            return;
        }
        self.set_eating(false);
        self.clear_standing();
        player.set_rotation(self.rotation());
        if let Some(vehicle) = self.level().and_then(|world| world.get_entity_by_id(self.id())) {
            player.start_riding(&vehicle);
        }
    }

    /// Vanilla `TraderLlama.aiStep`: also counts down to leaving.
    fn ai_step_horse(&self, entity: &SharedEntity) -> Option<MoveResult> {
        let result = Mob::mob_ai_step(self, entity);
        AgeableMob::tick_ageable_mob(self);
        Animal::tick_animal_love(self);
        self.ai_step_abstract_horse();
        self.maybe_despawn();
        result
    }

    /// Vanilla `TraderLlama.finalizeSpawn`: event spawns are adults, and a lone spawn's
    /// group never has babies.
    fn finalize_horse_spawn(
        &self,
        level: &dyn ServerLevelAccessor,
        difficulty: DifficultyInstance,
        spawn_reason: EntitySpawnReason,
        group_data: Option<SpawnGroupData>,
    ) -> Option<SpawnGroupData> {
        if spawn_reason == EntitySpawnReason::Event {
            self.set_age(0);
        }
        let group_data = group_data.unwrap_or(SpawnGroupData::AgeableMob(
            AgeableMobGroupData::with_should_spawn_baby(false),
        ));
        self.finalize_llama_spawn(level, difficulty, spawn_reason, Some(group_data))
    }

    fn save_horse(&self, nbt: &mut NbtCompound) {
        self.save_llama(nbt);
        nbt.insert("DespawnDelay", self.despawn_delay());
    }

    fn load_horse(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.load_llama(nbt);
        self.set_despawn_delay(nbt.int_value("DespawnDelay").unwrap_or(DEFAULT_DESPAWN_DELAY));
    }
});

abstract_horse_entity! {
    TraderLlamaEntity;
    entity {}
    living {}
    ageable {}
    animal {}
    mob {}
    pathfinder {}
}
