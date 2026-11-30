//! Vanilla `Pufferfish`: a fish that puffs up near threats and stings what touches it.

use std::sync::{Arc, Weak};

use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_macros::entity_behavior;
use steel_protocol::packets::game::{CGameEvent, GameEventType};
use steel_registry::entity_data::EntityPose;
use steel_registry::entity_type::{EntityDimensions, EntityTypeRef};
use steel_registry::item_stack::ItemStack;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_entity_data::PufferfishEntityData;
use steel_registry::vanilla_entity_type_tags::EntityTypeTag;
use steel_registry::{
    REGISTRY, TaggedRegistryExt as _, sound_events, vanilla_damage_types, vanilla_items,
    vanilla_mob_effects,
};
use steel_utils::locks::SyncMutex;
use steel_utils::nbt::NbtValueInput as _;
use steel_utils::types::GameType;
use steel_utils::types::InteractionHand;
use steel_utils::{BlockPos, BlockStateId, Downcast as _, DowncastType, DowncastTypeKey};

use super::{FISH_PICKUP_SOUND, new_fish_living_and_mob_base};
use crate::behavior::InteractionResult;
use crate::entity::EntityEventSource as _;
use crate::entity::abstract_fish::FISH_MAX_SPAWN_CLUSTER_SIZE;
use crate::entity::ai::control::FishMoveControl;
use crate::entity::ai::goal::{Goal, GoalControls};
use crate::entity::ai::targeting::TargetingConditions;
use crate::entity::damage::DamageSource;
use crate::entity::{
    AbstractFish, Bucketable, Entity, EntityBase, EntityBaseLoad, EntitySyncedData, LivingEntity,
    LivingEntityBase, Mob, MobBase, MobEffectInstance, PathfinderMob, SharedEntity, SpawnRule,
    WATER_ANIMAL_AMBIENT_SOUND_INTERVAL, WaterAnimal, bucket_mob_pickup, check_surface_water_spawn,
    load_default_data_from_bucket_tag, save_default_data_to_bucket_tag, sync_dirty_mob_effects,
    water_creature_experience_reward,
};
use crate::physics::MoveResult;
use crate::player::Player;
use crate::world::{ServerLevelAccessor, World};

/// Vanilla `Pufferfish.STATE_SMALL`, `STATE_MID` and `STATE_FULL`.
pub const PUFF_STATE_SMALL: i32 = 0;
pub const PUFF_STATE_MID: i32 = 1;
pub const PUFF_STATE_FULL: i32 = 2;
const PUFF_STATE_TAG: &str = "PuffState";
/// Vanilla `getScale`: the size of each puff state, relative to the full one.
const SMALL_SCALE: f32 = 0.5;
const MID_SCALE: f32 = 0.7;
const FULL_SCALE: f32 = 1.0;
/// Vanilla `tick`: a puffing fish swells fully once its inflate counter passes this.
const FULL_INFLATE_TICKS: i32 = 40;
/// ...and shrinks back from full, then from mid, once its deflate timer passes these.
const DEFLATE_FROM_FULL_TICKS: i32 = 60;
const DEFLATE_FROM_MID_TICKS: i32 = 100;
const PUFF_GOAL_PRIORITY: i32 = 1;
/// Vanilla `PufferfishPuffGoal.canUse`: threats this close make the fish puff up.
const PUFF_THREAT_RANGE: f64 = 2.0;
/// Vanilla `aiStep`: a puffed fish stings mobs this close.
const STING_RANGE: f64 = 0.3;
/// A sting hurts `1 + puff state`...
const BASE_STING_DAMAGE: i32 = 1;
/// ...and poisons for this many ticks per puff state.
const POISON_TICKS_PER_PUFF_STATE: i32 = 60;
const STING_SOUND_VOLUME: f32 = 1.0;
const STING_SOUND_PITCH: f32 = 1.0;

/// Puff timing kept outside the synced puff state.
struct PuffTimers {
    inflate_counter: i32,
    deflate_timer: i32,
}

/// A pufferfish.
#[entity_behavior(class = "Pufferfish", spawn_rule)]
pub struct PufferfishEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    entity_data: SyncMutex<PufferfishEntityData>,
    timers: SyncMutex<PuffTimers>,
}

// SAFETY: The owner-scoped type key uniquely identifies PufferfishEntity.
unsafe impl DowncastType for PufferfishEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/pufferfish");
}

impl PufferfishEntity {
    /// Vanilla `SpawnPlacements` predicate: `WaterAnimal.checkSurfaceWaterAnimalSpawnRules`.
    pub(crate) const SPAWN_RULE: SpawnRule =
        |_entity_type, level, _spawn_reason, pos, _random| check_surface_water_spawn(level, pos);

    /// Creates a new pufferfish.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Loads a saved pufferfish.
    #[must_use]
    pub fn from_saved(entity_type: EntityTypeRef, load: EntityBaseLoad) -> Self {
        Self::new_with_base(
            EntityBase::from_load(load, entity_type.dimensions),
            entity_type,
        )
    }

    fn new_with_base(base: EntityBase, entity_type: EntityTypeRef) -> Self {
        let (living_base, mob_base) = new_fish_living_and_mob_base(entity_type);
        <Self as AbstractFish>::register_fish_goals(&mob_base);
        mob_base
            .goal_selector()
            .lock()
            .add_goal(PUFF_GOAL_PRIORITY, PufferfishPuffGoal);
        let mut entity_data = PufferfishEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);
        let pufferfish = Self {
            base,
            entity_type,
            living_base,
            mob_base,
            entity_data: SyncMutex::new(entity_data),
            timers: SyncMutex::new(PuffTimers {
                inflate_counter: 0,
                deflate_timer: 0,
            }),
        };
        pufferfish.refresh_dimensions();
        pufferfish
    }

    /// How puffed up the fish is, from [`PUFF_STATE_SMALL`] to [`PUFF_STATE_FULL`].
    #[must_use]
    pub fn puff_state(&self) -> i32 {
        *self.entity_data.lock().puff_state.get()
    }

    /// Sets the puff state, refreshing the fish's size when it changes.
    pub fn set_puff_state(&self, state: i32) {
        let changed = {
            let mut entity_data = self.entity_data.lock();
            let changed = *entity_data.puff_state.get() != state;
            entity_data.puff_state.set(state);
            changed
        };
        if changed {
            // Vanilla `onSyncedDataUpdated(PUFF_STATE)`.
            self.refresh_dimensions();
        }
    }

    /// Vanilla `getScale`.
    const fn scale_for(state: i32) -> f32 {
        match state {
            PUFF_STATE_SMALL => SMALL_SCALE,
            PUFF_STATE_MID => MID_SCALE,
            _ => FULL_SCALE,
        }
    }

    /// Vanilla `TARGETING_CONDITIONS`: what the fish puffs up at and stings, everything
    /// but creative players and the types `not_scary_for_pufferfish` lists.
    fn targeting_conditions() -> TargetingConditions {
        TargetingConditions::for_non_combat()
            .ignore_invisibility_testing()
            .ignore_line_of_sight()
            .selector(|target, _world| {
                if target
                    .as_player()
                    .is_some_and(|player| player.game_mode() == GameType::Creative)
                {
                    return false;
                }
                !REGISTRY.entity_types.is_in_tag(
                    target.entity_type(),
                    &EntityTypeTag::NOT_SCARY_FOR_PUFFERFISH,
                )
            })
    }

    /// The start of vanilla `Pufferfish.tick`: a threatened fish swells in two steps and
    /// shrinks back in two once the threat is gone.
    fn tick_puffing(&self) {
        if !LivingEntity::is_alive(self) || !self.is_effective_ai() {
            return;
        }
        let state = self.puff_state();
        let mut timers = self.timers.lock();
        if timers.inflate_counter > 0 {
            if state == PUFF_STATE_SMALL {
                self.make_sound(Some(&sound_events::ENTITY_PUFFER_FISH_BLOW_UP));
                self.set_puff_state(PUFF_STATE_MID);
            } else if timers.inflate_counter > FULL_INFLATE_TICKS && state == PUFF_STATE_MID {
                self.make_sound(Some(&sound_events::ENTITY_PUFFER_FISH_BLOW_UP));
                self.set_puff_state(PUFF_STATE_FULL);
            }
            timers.inflate_counter += 1;
        } else if state != PUFF_STATE_SMALL {
            if timers.deflate_timer > DEFLATE_FROM_FULL_TICKS && state == PUFF_STATE_FULL {
                self.make_sound(Some(&sound_events::ENTITY_PUFFER_FISH_BLOW_OUT));
                self.set_puff_state(PUFF_STATE_MID);
            } else if timers.deflate_timer > DEFLATE_FROM_MID_TICKS && state == PUFF_STATE_MID {
                self.make_sound(Some(&sound_events::ENTITY_PUFFER_FISH_BLOW_OUT));
                self.set_puff_state(PUFF_STATE_SMALL);
            }
            timers.deflate_timer += 1;
        }
    }

    /// The end of vanilla `Pufferfish.aiStep`: a puffed fish stings the mobs it touches.
    fn sting_nearby_mobs(&self, this: &SharedEntity) {
        if !LivingEntity::is_alive(self) || self.puff_state() <= PUFF_STATE_SMALL {
            return;
        }
        let Some(world) = self.level() else {
            return;
        };
        let conditions = Self::targeting_conditions();
        let targeter: &dyn LivingEntity = self;
        let mobs = world.get_entities_of_class_matching(
            &self.bounding_box().inflate(STING_RANGE),
            |entity| {
                entity.is_mob()
                    && entity
                        .as_living_entity()
                        .is_some_and(|mob| conditions.test(&world, Some(targeter), mob))
            },
        );
        for mob in mobs {
            if mob.is_alive() {
                self.touch(&world, this, &mob);
            }
        }
    }

    /// Vanilla `touch`: stings `mob` as `this`, poisoning it when the sting hurts.
    fn touch(&self, world: &World, this: &SharedEntity, mob: &SharedEntity) {
        // TODO: Also require vanilla `doTeamsAllowDamage(mob)` once entities have teams.
        let puff_state = self.puff_state();
        let damage = DamageSource::direct(&vanilla_damage_types::MOB_ATTACK, Arc::clone(this));
        if !mob.hurt(world, &damage, (BASE_STING_DAMAGE + puff_state) as f32) {
            return;
        }
        if let Some(living) = mob.as_living_entity() {
            living.add_mob_effect_with_source(Self::sting_poison(puff_state), Some(this.as_ref()));
        }
        self.play_sound(
            &sound_events::ENTITY_PUFFER_FISH_STING,
            STING_SOUND_VOLUME,
            STING_SOUND_PITCH,
        );
    }

    fn sting_poison(puff_state: i32) -> MobEffectInstance {
        MobEffectInstance::with_duration(
            vanilla_mob_effects::POISON,
            POISON_TICKS_PER_PUFF_STATE * puff_state,
            0,
        )
    }
}

impl Entity for PufferfishEntity {
    fn base(&self) -> &EntityBase {
        &self.base
    }

    fn entity_type(&self) -> EntityTypeRef {
        self.entity_type
    }

    fn tick(self: Arc<Self>) {
        self.tick_puffing();
        let entity: SharedEntity = Arc::<Self>::clone(&self);
        self.tick_living_entity(&entity);
    }

    /// Vanilla `Pufferfish.playerTouch`: a puffed fish stings players that touch it.
    fn player_touch(self: Arc<Self>, player: &Arc<Player>) {
        // TODO: Also require vanilla `doTeamsAllowDamage(player)` once entities have teams.
        let puff_state = self.puff_state();
        if puff_state <= PUFF_STATE_SMALL {
            return;
        }
        let Some(world) = self.level() else {
            return;
        };
        let this: SharedEntity = Arc::<Self>::clone(&self);
        let damage = DamageSource::direct(&vanilla_damage_types::MOB_ATTACK, Arc::clone(&this));
        if !player.hurt(&world, &damage, (BASE_STING_DAMAGE + puff_state) as f32) {
            return;
        }
        if !self.is_silent() {
            player.send_packet(CGameEvent {
                event: GameEventType::PufferFishSting,
                data: 0.0,
            });
        }
        player.add_mob_effect_with_source(Self::sting_poison(puff_state), Some(this.as_ref()));
    }

    fn dimensions_for_pose(&self, _pose: EntityPose) -> EntityDimensions {
        let dimensions = self.entity_type.dimensions;
        if self.entity_type.fixed {
            return dimensions;
        }
        dimensions
            .scale(Self::scale_for(self.puff_state()))
            .scale(LivingEntity::get_scale(self))
    }

    fn base_tick(&self) {
        let air_supply = self.air_supply();
        Mob::base_tick_mob(self);
        self.handle_water_animal_air_supply(air_supply);
    }

    fn synced_data(&self) -> Option<&dyn EntitySyncedData> {
        Some(&self.entity_data)
    }

    fn update_data_before_sync(&self) {
        sync_dirty_mob_effects(&self.living_base, &self.entity_data);
    }

    fn swim_sound(&self) -> SoundEventRef {
        &sound_events::ENTITY_FISH_SWIM
    }

    fn play_step_sound(&self, _pos: BlockPos, _block_state: BlockStateId) {}

    fn save_additional(&self, nbt: &mut NbtCompound) {
        self.save_fish(nbt);
        nbt.insert(PUFF_STATE_TAG, self.puff_state());
    }

    fn load_additional(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.load_fish(nbt);
        self.set_puff_state(
            nbt.int_value(PUFF_STATE_TAG)
                .unwrap_or(PUFF_STATE_SMALL)
                .min(PUFF_STATE_FULL),
        );
    }
}

impl LivingEntity for PufferfishEntity {
    fn living_base(&self) -> &LivingEntityBase {
        &self.living_base
    }

    fn get_health(&self) -> f32 {
        *self.entity_data.lock().living_entity().health.get()
    }

    fn set_health(&self, health: f32) {
        let max_health = self.get_max_health();
        self.entity_data
            .lock()
            .living_entity_mut()
            .health
            .set(health.clamp(0.0, max_health));
    }

    fn hurt_sound(&self, _source: &DamageSource) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_PUFFER_FISH_HURT)
    }

    fn death_sound(&self) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_PUFFER_FISH_DEATH)
    }

    fn base_experience_reward(&self) -> i32 {
        water_creature_experience_reward()
    }

    fn travel_in_water(
        &self,
        entity: &SharedEntity,
        input: DVec3,
        _base_gravity: f64,
        _is_falling: bool,
        _old_y: f64,
    ) -> Option<MoveResult> {
        self.fish_travel_in_water(entity, input)
    }

    fn server_ai_step(&self, entity: &SharedEntity) {
        Mob::mob_server_ai_step(self, entity);
    }

    fn ai_step(&self, entity: &SharedEntity) -> Option<MoveResult> {
        self.flop_on_land();
        let result = Mob::mob_ai_step(self, entity);
        self.sting_nearby_mobs(entity);
        result
    }
}

impl Mob for PufferfishEntity {
    fn mob_base(&self) -> &MobBase {
        &self.mob_base
    }

    fn mob_flags(&self) -> i8 {
        *self.entity_data.lock().mob().mob_flags.get()
    }

    fn set_mob_flags(&self, flags: i8) {
        self.entity_data.lock().mob_mut().mob_flags.set(flags);
    }

    fn tick_goal_selectors(&self, entity: &SharedEntity) {
        PathfinderMob::tick_pathfinder_goal_selectors(self, entity);
    }

    fn tick_path_navigation(&self) {
        PathfinderMob::tick_pathfinder_path_navigation(self);
    }

    fn tick_move_control(&self) {
        FishMoveControl::tick(self);
    }

    fn ambient_sound(&self) -> Option<SoundEventRef> {
        None
    }

    fn ambient_sound_interval(&self) -> i32 {
        WATER_ANIMAL_AMBIENT_SOUND_INTERVAL
    }

    /// Vanilla `WaterAnimal.checkSpawnObstruction`: only entities obstruct, not liquids.
    fn check_spawn_obstruction(&self, level: &dyn ServerLevelAccessor) -> bool {
        level.is_unobstructed(self.as_entity_event_source())
    }

    fn mob_can_be_leashed(&self) -> bool {
        false
    }

    fn requires_custom_persistence(&self) -> bool {
        self.fish_requires_custom_persistence()
    }

    fn remove_when_far_away(&self, _dist_sqr: f64) -> bool {
        self.fish_remove_when_far_away()
    }

    fn max_spawn_cluster_size(&self) -> i32 {
        FISH_MAX_SPAWN_CLUSTER_SIZE
    }

    fn mob_interact(&self, player: &Player, hand: InteractionHand) -> InteractionResult {
        bucket_mob_pickup(player, hand, self).unwrap_or(InteractionResult::Pass)
    }
}

impl PathfinderMob for PufferfishEntity {}

impl WaterAnimal for PufferfishEntity {}

impl Bucketable for PufferfishEntity {
    fn from_bucket(&self) -> bool {
        *self.entity_data.lock().abstract_fish.from_bucket.get()
    }

    fn set_from_bucket(&self, from_bucket: bool) {
        self.entity_data
            .lock()
            .abstract_fish
            .from_bucket
            .set(from_bucket);
    }

    fn save_to_bucket_tag(&self, bucket: &mut ItemStack) {
        save_default_data_to_bucket_tag(self, bucket);
    }

    fn load_from_bucket_tag(&self, tag: &NbtCompound) {
        load_default_data_from_bucket_tag(self, tag);
    }

    fn bucket_item_stack(&self) -> ItemStack {
        ItemStack::new(&vanilla_items::PUFFERFISH_BUCKET)
    }

    fn pickup_sound(&self) -> SoundEventRef {
        FISH_PICKUP_SOUND
    }
}

impl AbstractFish for PufferfishEntity {
    fn flop_sound(&self) -> SoundEventRef {
        &sound_events::ENTITY_PUFFER_FISH_FLOP
    }
}

/// Vanilla `Pufferfish.PufferfishPuffGoal`: puffs up while a threat is near.
struct PufferfishPuffGoal;

impl PufferfishPuffGoal {
    fn pufferfish(mob: &dyn PathfinderMob) -> Option<&PufferfishEntity> {
        mob.downcast_ref::<PufferfishEntity>()
    }
}

impl Goal for PufferfishPuffGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::EMPTY
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        let Some(world) = mob.level() else {
            return false;
        };
        let Some(targeter) = mob.as_living_entity() else {
            return false;
        };
        let conditions = PufferfishEntity::targeting_conditions();
        !world
            .get_entities_of_class_matching(
                &mob.bounding_box().inflate(PUFF_THREAT_RANGE),
                |entity| {
                    entity
                        .as_living_entity()
                        .is_some_and(|target| conditions.test(&world, Some(targeter), target))
                },
            )
            .is_empty()
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        if let Some(pufferfish) = Self::pufferfish(mob) {
            let mut timers = pufferfish.timers.lock();
            timers.inflate_counter = 1;
            timers.deflate_timer = 0;
        }
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        if let Some(pufferfish) = Self::pufferfish(mob) {
            pufferfish.timers.lock().inflate_counter = 0;
        }
    }
}
