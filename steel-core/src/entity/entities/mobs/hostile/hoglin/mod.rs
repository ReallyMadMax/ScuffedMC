//! Vanilla `Hoglin`: a hostile, breedable Nether beast that zombifies outside the Nether.

mod ai;
pub(crate) mod base;
mod sensor;

use std::sync::Weak;

use ai::HoglinAi;
use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_macros::entity_behavior;
use steel_protocol::packets::game::SoundSource;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::entity_type::{EntityDimensions, EntityTypeRef};
use steel_registry::item_stack::ItemStack;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_entity_data::HoglinEntityData;
use steel_registry::vanilla_item_tags::ItemTag;
use steel_registry::{
    sound_events, vanilla_attributes, vanilla_blocks, vanilla_entities, vanilla_mob_effects,
};
use steel_utils::entity_events::EntityStatus;
use steel_utils::locks::SyncMutex;
use steel_utils::nbt::NbtValueInput as _;
use steel_utils::random::RandomSource;
use steel_utils::types::InteractionHand;
use steel_utils::{BlockPos, BlockStateId, DowncastType, DowncastTypeKey};

use crate::behavior::InteractionResult;
use crate::entity::ai::brain::BrainProvider;
use crate::entity::ai::brain::memory;
use crate::entity::ai::brain::sensing::SensorType;
use crate::entity::damage::DamageSource;
use crate::entity::{
    AgeableMob, AgeableMobBase, Animal, AnimalBase, ConversionParams, DefaultEntityPush, Enemy,
    Entity, EntityBase, EntityBaseLoad, EntityPose, EntitySpawnReason, EntitySyncedData,
    LivingEntity, LivingEntityBase, LivingEntitySyncedData, Mob, MobBase, MobEffectInstance,
    PathfinderMob, SharedEntity, SpawnGroupData, SpawnRule, sync_dirty_mob_effects,
};
use crate::physics::MoveResult;
use crate::player::Player;
use crate::world::{DifficultyInstance, LevelReader, ServerLevelAccessor, World};

const XP_REWARD: i32 = 5;
const BABY_XP_REWARD: i32 = 3;
/// Vanilla `CONVERSION_TIME`: ticks outside the Nether before it zombifies.
pub const CONVERSION_TIME: i32 = 300;
/// Vanilla `finishConversion`: the new zoglin is nauseous for ten seconds.
const CONVERSION_NAUSEA_TICKS: i32 = 200;
const STEP_VOLUME: f32 = 0.15;
const STEP_PITCH: f32 = 1.0;
/// Vanilla `getWalkTargetValue`.
const REPELLENT_WALK_VALUE: f32 = -1.0;
const CRIMSON_NYLIUM_WALK_VALUE: f32 = 10.0;
const IMMUNE_TO_ZOMBIFICATION_TAG: &str = "IsImmuneToZombification";
const TIME_IN_OVERWORLD_TAG: &str = "TimeInOverworld";
const CANNOT_BE_HUNTED_TAG: &str = "CannotBeHunted";

static BRAIN_SENSORS: [SensorType<HoglinEntity>; 4] = [
    SensorType::nearest_living_entities(),
    SensorType::nearest_players(),
    SensorType::nearest_adult(),
    sensor::hoglin_specific_sensor(),
];
static BRAIN_PROVIDER: BrainProvider<HoglinEntity> =
    BrainProvider::new(&BRAIN_SENSORS, HoglinAi::activities);

/// The hoglin's unsynced state.
#[derive(Default)]
struct HoglinState {
    attack_animation_remaining_ticks: i32,
    time_in_overworld: i32,
    cannot_be_hunted: bool,
}

/// A hoglin.
#[entity_behavior(class = "Hoglin", spawn_rule)]
pub struct HoglinEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    ageable_base: AgeableMobBase,
    animal_base: AnimalBase,
    entity_data: SyncMutex<HoglinEntityData>,
    state: SyncMutex<HoglinState>,
}

// SAFETY: The owner-scoped type key uniquely identifies HoglinEntity.
unsafe impl DowncastType for HoglinEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/hoglin");
}

impl HoglinEntity {
    pub(crate) const SPAWN_RULE: SpawnRule = Self::check_hoglin_spawn_rules;

    /// Creates a new hoglin.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Loads a saved hoglin.
    #[must_use]
    pub fn from_saved(entity_type: EntityTypeRef, load: EntityBaseLoad) -> Self {
        Self::new_with_base(
            EntityBase::from_load(load, entity_type.dimensions),
            entity_type,
        )
    }

    fn new_with_base(base: EntityBase, entity_type: EntityTypeRef) -> Self {
        let living_base = LivingEntityBase::new(entity_type);
        let mob_base = MobBase::new();
        AnimalBase::initialize_pathfinding_malus(&mob_base);
        mob_base.set_xp_reward(XP_REWARD);
        let mut entity_data = HoglinEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);
        let hoglin = Self {
            base,
            entity_type,
            living_base,
            mob_base,
            ageable_base: AgeableMobBase::new(),
            animal_base: AnimalBase::new(),
            entity_data: SyncMutex::new(entity_data),
            state: SyncMutex::new(HoglinState::default()),
        };
        BRAIN_PROVIDER.make_brain(hoglin.living_base.brain());
        hoglin
    }

    /// Vanilla `checkHoglinSpawnRules`: anywhere but on nether wart blocks.
    fn check_hoglin_spawn_rules(
        _entity_type: EntityTypeRef,
        level: &dyn ServerLevelAccessor,
        _spawn_reason: EntitySpawnReason,
        pos: BlockPos,
        _random: &mut RandomSource,
    ) -> bool {
        level.get_block_state(pos.below()).get_block() != &vanilla_blocks::NETHER_WART_BLOCK
    }

    /// Vanilla `isAdult`.
    #[must_use]
    pub fn is_adult(&self) -> bool {
        !AgeableMob::is_baby(self)
    }

    /// Vanilla `isImmuneToZombification`.
    #[must_use]
    pub fn is_immune_to_zombification(&self) -> bool {
        *self.entity_data.lock().immune_to_zombification.get()
    }

    /// Vanilla `setImmuneToZombification`.
    pub fn set_immune_to_zombification(&self, immune: bool) {
        self.entity_data.lock().immune_to_zombification.set(immune);
    }

    /// Vanilla `isConverting`: outside the Nether, unless immune or without AI.
    #[must_use]
    pub fn is_converting(&self) -> bool {
        !self.is_immune_to_zombification()
            && !self.is_no_ai()
            && self
                .level()
                .is_some_and(|world| world.piglins_zombify(self.position()))
    }

    /// Vanilla `canBeHunted`: adults that were not bred to be left alone.
    #[must_use]
    pub fn can_be_hunted(&self) -> bool {
        self.is_adult() && !self.state.lock().cannot_be_hunted
    }

    /// Vanilla `getAttackAnimationRemainingTicks`.
    #[must_use]
    pub fn attack_animation_remaining_ticks(&self) -> i32 {
        self.state.lock().attack_animation_remaining_ticks
    }

    /// Vanilla `setTimeInOverworld`.
    pub fn set_time_in_overworld(&self, time_in_overworld: i32) {
        self.state.lock().time_in_overworld = time_in_overworld;
    }

    /// Vanilla `customServerAiStep`'s zombification countdown.
    fn tick_conversion(&self) {
        if !self.is_converting() {
            self.state.lock().time_in_overworld = 0;
            return;
        }
        let converted = {
            let mut state = self.state.lock();
            state.time_in_overworld += 1;
            state.time_in_overworld > CONVERSION_TIME
        };
        if converted {
            self.make_sound(Some(&sound_events::ENTITY_HOGLIN_CONVERTED_TO_ZOMBIFIED));
            self.finish_conversion();
        }
    }

    /// Vanilla `finishConversion`: becomes a nauseous zoglin with its gear.
    fn finish_conversion(&self) {
        let finalize = |zoglin: &dyn Mob| {
            let _ = zoglin.add_mob_effect(MobEffectInstance::with_duration(
                vanilla_mob_effects::NAUSEA,
                CONVERSION_NAUSEA_TICKS,
                0,
            ));
        };
        let _ = self.convert_to(
            &vanilla_entities::ZOGLIN,
            ConversionParams::single(true, false),
            Some(&finalize),
        );
    }
}

impl Enemy for HoglinEntity {}

impl DefaultEntityPush for HoglinEntity {}

impl Entity for HoglinEntity {
    fn as_default_entity_push(&self) -> Option<&dyn DefaultEntityPush> {
        Some(self)
    }

    fn base(&self) -> &EntityBase {
        &self.base
    }

    fn entity_type(&self) -> EntityTypeRef {
        self.entity_type
    }

    fn base_tick(&self) {
        Mob::base_tick_mob(self);
    }

    fn dimensions_for_pose(&self, _pose: EntityPose) -> EntityDimensions {
        let scale = LivingEntity::get_scale(self);
        if AgeableMob::is_baby(self) {
            base::BABY_DIMENSIONS.scale(scale)
        } else {
            self.entity_type.dimensions.scale(scale)
        }
    }

    fn synced_data(&self) -> Option<&dyn EntitySyncedData> {
        Some(&self.entity_data)
    }

    fn update_data_before_sync(&self) {
        sync_dirty_mob_effects(&self.living_base, &self.entity_data);
    }

    fn sound_source(&self) -> SoundSource {
        SoundSource::Hostile
    }

    fn swim_sound(&self) -> SoundEventRef {
        &sound_events::ENTITY_HOSTILE_SWIM
    }

    fn swim_splash_sound(&self) -> SoundEventRef {
        &sound_events::ENTITY_HOSTILE_SPLASH
    }

    fn play_step_sound(&self, _pos: BlockPos, _block_state: BlockStateId) {
        self.play_sound(&sound_events::ENTITY_HOGLIN_STEP, STEP_VOLUME, STEP_PITCH);
    }

    fn save_additional(&self, nbt: &mut NbtCompound) {
        self.save_mob(nbt);
        self.save_ageable_mob(nbt);
        self.save_animal(nbt);
        let state = self.state.lock();
        nbt.insert(
            IMMUNE_TO_ZOMBIFICATION_TAG,
            self.is_immune_to_zombification(),
        );
        nbt.insert(TIME_IN_OVERWORLD_TAG, state.time_in_overworld);
        nbt.insert(CANNOT_BE_HUNTED_TAG, state.cannot_be_hunted);
    }

    fn load_additional(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.load_mob(nbt);
        self.load_ageable_mob(nbt);
        self.load_animal(nbt);
        let flag = |name: &str| nbt.byte_value(name).is_some_and(|value| value != 0);
        self.set_immune_to_zombification(flag(IMMUNE_TO_ZOMBIFICATION_TAG));
        let mut state = self.state.lock();
        state.time_in_overworld = nbt.int_value(TIME_IN_OVERWORLD_TAG).unwrap_or(0);
        state.cannot_be_hunted = flag(CANNOT_BE_HUNTED_TAG);
    }
}

impl LivingEntity for HoglinEntity {
    fn living_base(&self) -> &LivingEntityBase {
        &self.living_base
    }

    fn living_synced_data(&self) -> Option<&dyn LivingEntitySyncedData> {
        Some(&self.entity_data)
    }

    fn get_health(&self) -> f32 {
        *self.entity_data.lock().living_entity().health.get()
    }

    fn set_health(&self, health: f32) {
        let clamped = health.clamp(0.0, self.get_max_health());
        self.entity_data
            .lock()
            .living_entity_mut()
            .health
            .set(clamped);
    }

    /// Vanilla `hurtServer`: a hit by a living attacker stirs the herd.
    fn hurt_server(&self, world: &World, source: &DamageSource, amount: f32) -> bool {
        let was_hurt = self.default_hurt_server(world, source, amount);
        if was_hurt
            && let Some(attacker) = source.causing_entity()
            && attacker.as_living_entity().is_some()
        {
            HoglinAi::was_hurt_by(world, self, attacker);
        }
        was_hurt
    }

    /// Vanilla `blockedByItem`: an adult still tosses a blocking defender.
    fn blocked_by_item(
        &self,
        defender: &dyn LivingEntity,
        _source: &DamageSource,
        _damage: f32,
        _fully_blocked: bool,
    ) {
        if self.is_adult() {
            base::throw_target(self, defender);
        }
    }

    fn hurt_sound(&self, _source: &DamageSource) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_HOGLIN_HURT)
    }

    fn death_sound(&self) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_HOGLIN_DEATH)
    }

    fn should_drop_experience(&self) -> bool {
        true
    }

    fn base_experience_reward(&self) -> i32 {
        self.xp_reward()
    }

    fn server_ai_step(&self, entity: &SharedEntity) {
        Mob::mob_server_ai_step(self, entity);
    }

    fn ai_step(&self, entity: &SharedEntity) -> Option<MoveResult> {
        {
            let mut state = self.state.lock();
            if state.attack_animation_remaining_ticks > 0 {
                state.attack_animation_remaining_ticks -= 1;
            }
        }
        let result = Mob::mob_ai_step(self, entity);
        AgeableMob::tick_ageable_mob(self);
        Animal::tick_animal_love(self);
        result
    }
}

impl AgeableMob for HoglinEntity {
    fn ageable_base(&self) -> &AgeableMobBase {
        &self.ageable_base
    }

    fn is_age_locked(&self) -> bool {
        *self.entity_data.lock().ageable_mob().age_locked.get()
    }

    fn set_age_locked(&self, age_locked: bool) {
        self.entity_data
            .lock()
            .ageable_mob_mut()
            .age_locked
            .set(age_locked);
    }

    fn set_synced_baby(&self, baby: bool) {
        self.entity_data.lock().ageable_mob_mut().baby.set(baby);
    }

    /// Vanilla `ageBoundaryReached`: babies are worth less and barely hurt.
    fn age_boundary_changed(&self, baby: bool) {
        self.refresh_dimensions();
        let (xp, damage) = if baby {
            (BABY_XP_REWARD, base::BABY_ATTACK_DAMAGE)
        } else {
            (XP_REWARD, base::ADULT_ATTACK_DAMAGE)
        };
        self.set_xp_reward(xp);
        self.attributes()
            .lock()
            .set_base_value(vanilla_attributes::ATTACK_DAMAGE, damage);
    }

    /// Vanilla `getBreedOffspring`: bred piglets stay.
    fn initialize_breed_offspring(&self, _partner: &dyn AgeableMob, offspring: &dyn AgeableMob) {
        if let Some(mob) = offspring.as_mob() {
            mob.set_persistence_required();
        }
    }
}

impl Animal for HoglinEntity {
    fn animal_base(&self) -> &AnimalBase {
        &self.animal_base
    }

    fn is_food(&self, item_stack: &ItemStack) -> bool {
        item_stack.item().has_tag(&ItemTag::HOGLIN_FOOD)
    }

    /// Vanilla `canFallInLove`: not while pacified.
    fn can_fall_in_love(&self) -> bool {
        !HoglinAi::is_pacified(self) && !self.is_in_love()
    }
}

impl Mob for HoglinEntity {
    fn mob_base(&self) -> &MobBase {
        &self.mob_base
    }

    fn mob_flags(&self) -> i8 {
        *self.entity_data.lock().mob().mob_flags.get()
    }

    fn set_mob_flags(&self, flags: i8) {
        self.entity_data.lock().mob_mut().mob_flags.set(flags);
    }

    fn tick_path_navigation(&self) {
        PathfinderMob::tick_pathfinder_path_navigation(self);
    }

    /// Vanilla `getTarget`: the brain's attack target.
    fn target(&self) -> Option<SharedEntity> {
        self.living_base
            .brain()
            .get_memory(&memory::ATTACK_TARGET)
            .map(|target| SharedEntity::clone(target.entity()))
    }

    fn custom_server_ai_step(&self, entity: &SharedEntity) {
        if let Some(world) = self.level() {
            self.living_base.brain().tick(&world, entity);
        }
        HoglinAi::update_activity(self);
        self.tick_conversion();
    }

    /// Vanilla `doHurtTarget`: a toss, and the herd joins in.
    fn do_hurt_target(&self, entity: &SharedEntity, world: &World, target: &SharedEntity) -> bool {
        if target.as_living_entity().is_none() {
            return false;
        }
        self.state.lock().attack_animation_remaining_ticks = base::ATTACK_ANIMATION_DURATION;
        self.broadcast_entity_event(EntityStatus::StartAttacking);
        self.make_sound(Some(&sound_events::ENTITY_HOGLIN_ATTACK));
        HoglinAi::on_hit_target(self, target);
        base::hurt_and_throw_target(world, self, entity, target)
    }

    fn ambient_sound(&self) -> Option<SoundEventRef> {
        HoglinAi::sound_for_current_activity(self)
    }

    fn remove_when_far_away(&self, _dist_sqr: f64) -> bool {
        true
    }

    fn mob_can_be_leashed(&self) -> bool {
        true
    }

    fn finalize_spawn(
        &self,
        level: &dyn ServerLevelAccessor,
        difficulty: DifficultyInstance,
        spawn_reason: EntitySpawnReason,
        group_data: Option<SpawnGroupData>,
    ) -> Option<SpawnGroupData> {
        if rand::random::<f32>() < base::PROBABILITY_OF_SPAWNING_AS_BABY {
            self.set_baby(true);
        }
        self.finalize_spawn_ageable_mob(level, difficulty, spawn_reason, group_data)
    }

    /// Vanilla `mobInteract`: a fed hoglin stays.
    fn mob_interact(&self, player: &Player, hand: InteractionHand) -> InteractionResult {
        let result = Animal::mob_interact_animal(self, player, hand);
        if result.consumes_action() {
            self.set_persistence_required();
        }
        result
    }
}

impl PathfinderMob for HoglinEntity {
    /// Vanilla `getWalkTargetValue`: away from repellents, toward crimson nylium.
    fn get_walk_target_value_in(&self, pos: BlockPos, level: &dyn LevelReader) -> f32 {
        if HoglinAi::is_pos_near_nearest_repellent(self, pos) {
            REPELLENT_WALK_VALUE
        } else if level.get_block_state(pos.below()).get_block() == &vanilla_blocks::CRIMSON_NYLIUM
        {
            CRIMSON_NYLIUM_WALK_VALUE
        } else {
            0.0
        }
    }
}

#[cfg(test)]
mod tests;
