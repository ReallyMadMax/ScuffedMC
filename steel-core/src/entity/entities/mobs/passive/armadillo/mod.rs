//! Vanilla `Armadillo`: a savanna and badlands animal that rolls up when threatened and
//! sheds scutes, which brushing also yields.
//!
//! The synced [`ArmadilloState`] tracks the shell: rolling up, curled up (`scared`) and
//! unrolling. Its brain curls up while danger is fresh and unrolls once it fades.

mod ai;
mod ball_up;
#[cfg(test)]
mod tests;

use std::sync::{Arc, Weak};

use ai::ArmadilloAi;
use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_macros::entity_behavior;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::entity_data::ArmadilloState;
use steel_registry::entity_type::{EntityDimensions, EntityTypeRef};
use steel_registry::item_stack::ItemStack;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_block_tags::BlockTag;
use steel_registry::vanilla_damage_type_tags::DamageTypeTag;
use steel_registry::vanilla_entity_data::ArmadilloEntityData;
use steel_registry::vanilla_entity_type_tags::EntityTypeTag;
use steel_registry::vanilla_item_tags::ItemTag;
use steel_registry::{
    REGISTRY, TaggedRegistryExt as _, sound_events, vanilla_game_events, vanilla_items,
};
use steel_utils::locks::SyncMutex;
use steel_utils::types::InteractionHand;
use steel_utils::{BlockPos, BlockStateId, DowncastType, DowncastTypeKey, Identifier};

use crate::behavior::InteractionResult;
use crate::entity::ai::brain::BrainProvider;
use crate::entity::ai::brain::memory;
use crate::entity::ai::brain::sensing::{MobSensor, Sensor, SensorType};
use crate::entity::damage::DamageSource;
use crate::entity::leash::Leashable as _;
use crate::entity::{
    AgeableMob, AgeableMobBase, Animal, AnimalBase, DefaultEntityPush, Entity, EntityBase,
    EntityBaseLoad, EntityPose, EntitySpawnReason, EntitySyncedData, LivingEntity,
    LivingEntityBase, Mob, MobBase, PathfinderMob, SharedEntity, SpawnGroupData, SpawnRule,
    sync_dirty_mob_effects,
};
use crate::loot::vanilla_loot_tables;
use crate::physics::MoveResult;
use crate::player::Player;
use crate::world::{DifficultyInstance, ServerLevelAccessor, World};

const STATE_TAG: &str = "state";
const SCUTE_TIME_TAG: &str = "scute_time";
/// Vanilla `Armadillo.BABY_SCALE`.
const BABY_SCALE: f32 = 0.6;
/// Vanilla `BABY_DIMENSIONS`' eye height.
const BABY_EYE_HEIGHT: f32 = 0.218_75;
/// Vanilla `getMaxHeadYRot` of an armadillo that is not curled up, in degrees.
const MAX_HEAD_Y_ROT: f32 = 32.0;
/// Vanilla `getMaxHeadYRot` of a curled-up armadillo, in degrees.
const SCARED_MAX_HEAD_Y_ROT: f32 = 0.0;
/// Vanilla `isScaredBy` checks this far around the armadillo's box, in blocks.
const SCARE_DISTANCE_HORIZONTAL: f64 = 7.0;
const SCARE_DISTANCE_VERTICAL: f64 = 2.0;
/// Vanilla `SensorType.ARMADILLO_SCARE_DETECTED` scans this often, in ticks.
const SCARE_SENSOR_SCAN_RATE: i32 = 5;
/// Vanilla `SCARE_CHECK_INTERVAL`: danger is remembered this long, in ticks, by the
/// scare sensor and after an attack alike.
const DANGER_MEMORY_TICKS: i64 = 80;
/// Vanilla `TimeUtil.SECONDS_PER_MINUTE`.
const SECONDS_PER_MINUTE: i32 = 60;
/// Vanilla `pickNextScuteDropTime`: scutes drop five to ten minutes apart, in ticks.
const MIN_SCUTE_DROP_TIME: i32 = 5 * SECONDS_PER_MINUTE * steel_utils::TICKS_PER_SECOND;
const SCUTE_DROP_TIME_SPREAD: i32 = 5 * SECONDS_PER_MINUTE * steel_utils::TICKS_PER_SECOND;
/// Vanilla `hurtServer`: a curled-up armadillo takes `(damage - 1) / 2`.
const SCARED_DAMAGE_OFFSET: f32 = 1.0;
const SCARED_DAMAGE_DIVISOR: f32 = 2.0;
/// Vanilla `mobInteract`: brushing a scute off wears the brush this much.
const BRUSH_DAMAGE: i32 = 16;
const STEP_VOLUME: f32 = 0.15;
const SOUND_VOLUME: f32 = 1.0;
const SOUND_PITCH: f32 = 1.0;
/// Vanilla's scute-drop pitch spread around one.
const SCUTE_DROP_PITCH_SPREAD: f32 = 0.2;

static BRAIN_SENSORS: [SensorType<ArmadilloEntity>; 5] = [
    SensorType::nearest_living_entities(),
    SensorType::hurt_by(),
    SensorType::food_temptations(),
    SensorType::nearest_adult(),
    ARMADILLO_SCARE_DETECTED,
];
static BRAIN_PROVIDER: BrainProvider<ArmadilloEntity> =
    BrainProvider::new(&BRAIN_SENSORS, ArmadilloAi::activities);

/// Vanilla `SensorType.ARMADILLO_SCARE_DETECTED`: remembers danger while the armadillo
/// could stay rolled up.
const ARMADILLO_SCARE_DETECTED: SensorType<ArmadilloEntity> = SensorType::new(
    Identifier::vanilla_static("armadillo_scare_detected"),
    ArmadilloEntity::create_scare_sensor,
);

/// The armadillo's server-side counters.
struct ArmadilloTimers {
    /// Vanilla `inStateTicks`: ticks since the state last changed.
    in_state_ticks: i64,
    /// Vanilla `scuteTime`: ticks until the next scute drops.
    scute_time: i32,
}

/// An armadillo.
#[entity_behavior(class = "Armadillo", spawn_rule)]
pub struct ArmadilloEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    ageable_base: AgeableMobBase,
    animal_base: AnimalBase,
    entity_data: SyncMutex<ArmadilloEntityData>,
    timers: SyncMutex<ArmadilloTimers>,
}

// SAFETY: The owner-scoped type key uniquely identifies ArmadilloEntity.
unsafe impl DowncastType for ArmadilloEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/armadillo");
}

impl ArmadilloEntity {
    /// Vanilla `Armadillo.checkArmadilloSpawnRules`: on lit savanna or badlands ground.
    pub(crate) const SPAWN_RULE: SpawnRule = |_entity_type, level, _spawn_reason, pos, _random| {
        level
            .get_block_state(pos.below())
            .get_block()
            .has_tag(&BlockTag::ARMADILLO_SPAWNABLE_ON)
            && <Self as Animal>::is_bright_enough_to_spawn(level, pos)
    };

    /// Creates a new armadillo.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Loads a saved armadillo.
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
        mob_base.navigation().lock().set_can_float(true);
        let mut entity_data = ArmadilloEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);

        let armadillo = Self {
            base,
            entity_type,
            living_base,
            mob_base,
            ageable_base: AgeableMobBase::new(),
            animal_base: AnimalBase::new(),
            entity_data: SyncMutex::new(entity_data),
            timers: SyncMutex::new(ArmadilloTimers {
                in_state_ticks: 0,
                scute_time: Self::pick_next_scute_drop_time(),
            }),
        };
        BRAIN_PROVIDER.make_brain(armadillo.living_base.brain());
        armadillo
    }

    fn create_scare_sensor() -> Box<dyn Sensor<Self>> {
        Box::new(MobSensor::new(
            SCARE_SENSOR_SCAN_RATE,
            Self::is_scared_by,
            Self::can_stay_rolled_up,
            &memory::DANGER_DETECTED_RECENTLY,
            DANGER_MEMORY_TICKS,
        ))
    }

    fn pick_next_scute_drop_time() -> i32 {
        rand::random_range(0..SCUTE_DROP_TIME_SPREAD) + MIN_SCUTE_DROP_TIME
    }

    /// What the shell is doing.
    #[must_use]
    pub fn state(&self) -> ArmadilloState {
        *self.entity_data.lock().armadillo_state.get()
    }

    /// Sets the shell's state; a change restarts the state's tick count, as vanilla's
    /// `onSyncedDataUpdated` does.
    pub fn switch_to_state(&self, state: ArmadilloState) {
        let changed = {
            let mut entity_data = self.entity_data.lock();
            let changed = *entity_data.armadillo_state.get() != state;
            entity_data.armadillo_state.set(state);
            changed
        };
        if changed {
            self.timers.lock().in_state_ticks = 0;
        }
    }

    /// Whether the armadillo is curled up or curling, in any state but idle.
    // TODO: Spiders flee armadillos that are not scared (vanilla `Spider.registerGoals`'
    // `AvoidEntityGoal`), once spiders exist.
    #[must_use]
    pub fn is_scared(&self) -> bool {
        self.state() != ArmadilloState::Idle
    }

    /// Whether the rolling-up animation has finished.
    #[must_use]
    pub fn should_switch_to_scared_state(&self) -> bool {
        self.state() == ArmadilloState::Rolling
            && self.timers.lock().in_state_ticks
                > i64::from(ArmadilloState::Rolling.animation_duration())
    }

    /// Whether `entity` scares the armadillo: close by, and undead, its last attacker
    /// or a sprinting or riding player.
    #[must_use]
    pub fn is_scared_by(&self, entity: &dyn LivingEntity) -> bool {
        let scare_area = self.bounding_box().inflate_xyz(
            SCARE_DISTANCE_HORIZONTAL,
            SCARE_DISTANCE_VERTICAL,
            SCARE_DISTANCE_HORIZONTAL,
        );
        if !scare_area.intersects(entity.bounding_box()) {
            return false;
        }
        if REGISTRY
            .entity_types
            .is_in_tag(entity.entity_type(), &EntityTypeTag::UNDEAD)
        {
            return true;
        }
        if self
            .last_hurt_by_mob()
            .is_some_and(|attacker| attacker.id() == entity.id())
        {
            return true;
        }
        entity.as_player().is_some_and(|player| {
            !player.is_spectator() && (player.is_sprinting() || player.is_passenger())
        })
    }

    /// Whether the armadillo may stay curled up: not panicking, swimming, leashed,
    /// riding or ridden.
    #[must_use]
    pub fn can_stay_rolled_up(&self) -> bool {
        !self.is_panicking()
            && !self.is_in_liquid()
            && !self.is_leashed()
            && !self.is_passenger()
            && !self.is_vehicle()
    }

    /// Curls up, stopping in place and forgetting love.
    pub fn roll_up(&self) {
        if self.is_scared() {
            return;
        }
        self.stop_in_place();
        self.reset_love();
        self.game_event(&vanilla_game_events::ENTITY_ACTION);
        self.make_sound(Some(&sound_events::ENTITY_ARMADILLO_ROLL));
        self.switch_to_state(ArmadilloState::Rolling);
    }

    /// Stands back up.
    pub fn roll_out(&self) {
        if !self.is_scared() {
            return;
        }
        self.game_event(&vanilla_game_events::ENTITY_ACTION);
        self.make_sound(Some(&sound_events::ENTITY_ARMADILLO_UNROLL_FINISH));
        self.switch_to_state(ArmadilloState::Idle);
    }

    /// Brushes a scute off an adult with `tool`, returning whether there was one to brush.
    pub fn brush_off_scute(
        &self,
        interacting_entity: Option<&dyn Entity>,
        tool: &ItemStack,
    ) -> bool {
        if AgeableMob::is_baby(self) {
            return false;
        }
        if self.level().is_some() {
            self.drop_from_entity_interact_loot_table(
                &vanilla_loot_tables::BRUSH_ARMADILLO,
                interacting_entity,
                tool,
                &mut |_, item_stack| {
                    let _ = self.spawn_at_location(item_stack, 0.0);
                },
            );
            self.play_sound(
                &sound_events::ENTITY_ARMADILLO_BRUSH,
                SOUND_VOLUME,
                SOUND_PITCH,
            );
            self.game_event(&vanilla_game_events::ENTITY_INTERACT);
        }
        true
    }

    /// Counts the scute timer down and sheds a scute once it runs out.
    fn tick_scute_shedding(&self, world: &World) {
        if !LivingEntity::is_alive(self) {
            return;
        }
        let ran_out = {
            let mut timers = self.timers.lock();
            timers.scute_time -= 1;
            timers.scute_time <= 0
        };
        if !ran_out || !self.should_drop_loot(world) {
            return;
        }
        let shed = self.drop_from_gift_loot_table(
            &vanilla_loot_tables::GAMEPLAY_ARMADILLO_SHED,
            &mut |_, item_stack| {
                let _ = self.spawn_at_location(item_stack, 0.0);
            },
        );
        if shed {
            let pitch = (rand::random::<f32>() - rand::random::<f32>()) * SCUTE_DROP_PITCH_SPREAD
                + SOUND_PITCH;
            self.play_sound(
                &sound_events::ENTITY_ARMADILLO_SCUTE_DROP,
                SOUND_VOLUME,
                pitch,
            );
            self.game_event(&vanilla_game_events::ENTITY_PLACE);
        }
        self.timers.lock().scute_time = Self::pick_next_scute_drop_time();
    }

    /// Vanilla `BABY_DIMENSIONS`: the adult box scaled down, with the eyes set apart.
    fn baby_dimensions(&self) -> EntityDimensions {
        let mut dimensions = self.entity_type.dimensions.scale(BABY_SCALE);
        dimensions.eye_height = BABY_EYE_HEIGHT;
        dimensions
    }
}

impl DefaultEntityPush for ArmadilloEntity {}

impl Entity for ArmadilloEntity {
    fn as_default_entity_push(&self) -> Option<&dyn DefaultEntityPush> {
        Some(self)
    }

    fn base(&self) -> &EntityBase {
        &self.base
    }

    fn entity_type(&self) -> EntityTypeRef {
        self.entity_type
    }

    /// Vanilla `Armadillo.tick`: a curled-up armadillo keeps its head in line with its body.
    fn tick(self: Arc<Self>) {
        let entity: SharedEntity = Arc::<Self>::clone(&self);
        self.tick_living_entity(&entity);
        // VANILLA CLIENT-LOCAL: `setupAnimationStates` only drives the client's animations.
        if self.is_scared() {
            self.clamp_head_rotation_to_body();
        }
        self.timers.lock().in_state_ticks += 1;
    }

    fn base_tick(&self) {
        Mob::base_tick_mob(self);
    }

    fn dimensions_for_pose(&self, _pose: EntityPose) -> EntityDimensions {
        let dimensions = if AgeableMob::is_baby(self) {
            self.baby_dimensions()
        } else {
            self.entity_type.dimensions
        };
        dimensions.scale(LivingEntity::get_scale(self))
    }

    fn synced_data(&self) -> Option<&dyn EntitySyncedData> {
        Some(&self.entity_data)
    }

    fn update_data_before_sync(&self) {
        sync_dirty_mob_effects(&self.living_base, &self.entity_data);
    }

    fn play_step_sound(&self, _pos: BlockPos, _block_state: BlockStateId) {
        self.play_sound(
            &sound_events::ENTITY_ARMADILLO_STEP,
            STEP_VOLUME,
            SOUND_PITCH,
        );
    }

    fn save_additional(&self, nbt: &mut NbtCompound) {
        self.save_mob(nbt);
        self.save_ageable_mob(nbt);
        self.save_animal(nbt);
        nbt.insert(STATE_TAG, self.state().serialized_name());
        nbt.insert(SCUTE_TIME_TAG, self.timers.lock().scute_time);
    }

    fn load_additional(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.load_mob(nbt);
        self.load_ageable_mob(nbt);
        self.load_animal(nbt);
        let state = nbt
            .string(STATE_TAG)
            .and_then(|name| ArmadilloState::from_serialized_name(&name.to_str()))
            .unwrap_or_default();
        self.switch_to_state(state);
        if let Some(scute_time) = nbt.int(SCUTE_TIME_TAG) {
            self.timers.lock().scute_time = scute_time;
        }
    }
}

impl LivingEntity for ArmadilloEntity {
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

    fn get_age_scale(&self) -> f32 {
        if AgeableMob::is_baby(self) {
            BABY_SCALE
        } else {
            1.0
        }
    }

    /// Vanilla `Armadillo.hurtServer`: the shell takes the brunt of a hit.
    fn hurt_server(&self, world: &World, source: &DamageSource, amount: f32) -> bool {
        let amount = if self.is_scared() {
            (amount - SCARED_DAMAGE_OFFSET) / SCARED_DAMAGE_DIVISOR
        } else {
            amount
        };
        self.default_hurt_server(world, source, amount)
    }

    /// Vanilla `Armadillo.actuallyHurt`: an attacker makes the armadillo curl up,
    /// environmental harm makes it stand up to flee.
    fn actually_hurt(&self, world: &World, source: &DamageSource, amount: f32) {
        self.default_actually_hurt(world, source, amount);
        if self.is_no_ai() || self.is_dead_or_dying() {
            return;
        }
        let by_living_entity = source
            .causing_entity()
            .is_some_and(|entity| entity.as_living_entity().is_some());
        if by_living_entity {
            self.living_base.brain().set_memory_with_expiry(
                &memory::DANGER_DETECTED_RECENTLY,
                true,
                DANGER_MEMORY_TICKS,
            );
            if self.can_stay_rolled_up() {
                self.roll_up();
            }
        } else if source.is(&DamageTypeTag::PANIC_ENVIRONMENTAL_CAUSES) {
            self.roll_out();
        }
    }

    fn hurt_sound(&self, _source: &DamageSource) -> Option<SoundEventRef> {
        Some(if self.is_scared() {
            &sound_events::ENTITY_ARMADILLO_HURT_REDUCED
        } else {
            &sound_events::ENTITY_ARMADILLO_HURT
        })
    }

    fn death_sound(&self) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_ARMADILLO_DEATH)
    }

    fn server_ai_step(&self, entity: &SharedEntity) {
        Mob::mob_server_ai_step(self, entity);
    }

    fn ai_step(&self, entity: &SharedEntity) -> Option<MoveResult> {
        let result = Mob::mob_ai_step(self, entity);
        AgeableMob::tick_ageable_mob(self);
        Animal::tick_animal_love(self);
        result
    }
}

impl AgeableMob for ArmadilloEntity {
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
}

impl Animal for ArmadilloEntity {
    fn animal_base(&self) -> &AnimalBase {
        &self.animal_base
    }

    fn is_food(&self, item_stack: &ItemStack) -> bool {
        REGISTRY
            .items
            .is_in_tag(item_stack.item(), &ItemTag::ARMADILLO_FOOD)
    }

    /// A curled-up armadillo does not fall in love.
    fn can_fall_in_love(&self) -> bool {
        self.in_love_time() <= 0 && !self.is_scared()
    }

    fn play_eating_sound(&self) {
        self.make_sound(Some(&sound_events::ENTITY_ARMADILLO_EAT));
    }
}

impl Mob for ArmadilloEntity {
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

    fn custom_server_ai_step(&self, entity: &SharedEntity) {
        let Some(world) = self.level() else {
            return;
        };
        self.living_base.brain().tick(&world, entity);
        ArmadilloAi::update_activity(self);
        self.tick_scute_shedding(&world);
        Animal::custom_server_ai_step_animal(self);
    }

    fn max_head_y_rot(&self) -> f32 {
        if self.is_scared() {
            SCARED_MAX_HEAD_Y_ROT
        } else {
            MAX_HEAD_Y_ROT
        }
    }

    /// Vanilla's anonymous `BodyRotationControl`: a curled-up body does not turn.
    fn tick_body_rotation_control(&self) {
        if !self.is_scared() {
            self.mob_tick_body_rotation_control();
        }
    }

    fn ambient_sound(&self) -> Option<SoundEventRef> {
        (!self.is_scared()).then_some(&sound_events::ENTITY_ARMADILLO_AMBIENT)
    }

    fn finalize_spawn(
        &self,
        level: &dyn ServerLevelAccessor,
        difficulty: DifficultyInstance,
        spawn_reason: EntitySpawnReason,
        group_data: Option<SpawnGroupData>,
    ) -> Option<SpawnGroupData> {
        self.finalize_spawn_ageable_mob(level, difficulty, spawn_reason, group_data)
    }

    /// Vanilla `Armadillo.mobInteract`: a brush takes a scute off; a curled-up armadillo
    /// refuses anything else.
    fn mob_interact(&self, player: &Player, hand: InteractionHand) -> InteractionResult {
        let item_stack = {
            let inventory = player.inventory.lock();
            let item_stack = inventory.get_item_in_hand(hand);
            item_stack.copy_with_count(item_stack.count())
        };
        if item_stack.is(&vanilla_items::BRUSH) && self.brush_off_scute(Some(player), &item_stack) {
            player.inventory.lock().hurt_item_in_hand(
                hand,
                BRUSH_DAMAGE,
                player.has_infinite_materials() || player.arcane_flood(),
            );
            return InteractionResult::Success;
        }
        if self.is_scared() {
            return InteractionResult::Fail;
        }
        Animal::mob_interact_animal(self, player, hand)
    }
}

impl PathfinderMob for ArmadilloEntity {}
