//! Vanilla `Tadpole`: a frog larva that swims, grows into a frog and fits in a bucket.

mod ai;
#[cfg(test)]
mod tests;

use std::sync::Weak;

use ai::TadpoleAi;
use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_macros::entity_behavior;
use steel_protocol::packets::game::SoundSource;
use steel_registry::entity_type::{EntityDimensions, EntityTypeRef};
use steel_registry::item_stack::ItemStack;
use steel_registry::particle_type::ParticleData;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_entity_data::TadpoleEntityData;
use steel_registry::vanilla_entity_type_tags::EntityTypeTag;
use steel_registry::{
    REGISTRY, TaggedRegistryExt, sound_events, vanilla_entities, vanilla_items,
    vanilla_particle_types,
};
use steel_utils::locks::SyncMutex;
use steel_utils::nbt::NbtValueInput as _;
use steel_utils::types::InteractionHand;
use steel_utils::{BlockPos, BlockStateId, DowncastType, DowncastTypeKey};

use super::FrogAi;
use crate::behavior::InteractionResult;
use crate::entity::EntityEventSource as _;
use crate::entity::abstract_fish;
use crate::entity::ai::brain::BrainProvider;
use crate::entity::ai::brain::sensing::SensorType;
use crate::entity::ai::control::{SmoothSwimmingLookControl, SmoothSwimmingMoveControl};
use crate::entity::ai::goal::{AvoidEntityGoal, PanicGoal, RandomSwimmingGoal};
use crate::entity::ai::navigation::NavigationType;
use crate::entity::ai::path::PathType;
use crate::entity::damage::DamageSource;
use crate::entity::leash::Leashable as _;
use crate::entity::{
    AbstractFish, AgeableMobBase, Bucketable, ConversionParams, Entity, EntityBase, EntityBaseLoad,
    EntityPose, EntitySpawnReason, EntitySyncedData, LivingEntity, LivingEntityBase, Mob, MobBase,
    PathfinderMob, SharedEntity, WATER_ANIMAL_AMBIENT_SOUND_INTERVAL, WaterAnimal,
    bucket_mob_pickup, load_default_data_from_bucket_tag, save_default_data_to_bucket_tag,
    sync_dirty_mob_effects, update_bucket_entity_data,
};
use crate::physics::MoveResult;
use crate::player::Player;
use crate::world::{ServerLevelAccessor, World};

/// Vanilla `Tadpole.ticksToBeFrog`: ticks of growth until a tadpole becomes a frog.
pub const TICKS_TO_BE_FROG: i32 = 24_000;
const AGE_TAG: &str = "Age";
const AGE_LOCKED_TAG: &str = "AgeLocked";
const TICKS_PER_SECOND: i32 = 20;
/// Ticks the age-lock particles last after a golden dandelion.
const AGE_LOCK_PARTICLE_TICKS: i32 = 40;
/// Age-lock particles appear every this many ticks.
const AGE_LOCK_PARTICLE_INTERVAL: i32 = 2;
/// Height above the bounding box the paused-growth particles start at.
const AGE_LOCKED_PARTICLE_Y_OFFSET: f64 = 0.2;
const AGE_LOCK_PARTICLE_Y_SPREAD: f64 = 0.2;
const GROW_UP_VOLUME: f32 = 0.15;
const GROW_UP_PITCH: f32 = 1.0;
const PANIC_GOAL_PRIORITY: i32 = 0;
const PANIC_GOAL_SPEED: f64 = 1.25;
const AVOID_PLAYER_GOAL_PRIORITY: i32 = 2;
const AVOID_PLAYER_DISTANCE: f32 = 8.0;
const AVOID_PLAYER_WALK_SPEED: f64 = 1.6;
const AVOID_PLAYER_SPRINT_SPEED: f64 = 1.4;
const SWIM_GOAL_PRIORITY: i32 = 4;
const SWIM_GOAL_SPEED: f64 = 1.0;
const SWIM_GOAL_INTERVAL: i32 = 40;

/// Vanilla `SmoothSwimmingMoveControl` turn limits, in degrees per tick.
const MOVE_CONTROL_MAX_TURN_X: i32 = 85;
const MOVE_CONTROL_MAX_TURN_Y: i32 = 10;
/// Speed factors of the swimming move control in and out of water.
const MOVE_CONTROL_IN_WATER_SPEED: f32 = 0.02;
const MOVE_CONTROL_OUTSIDE_WATER_SPEED: f32 = 0.1;
/// How far the head may turn from the body before the body follows, in degrees.
const LOOK_CONTROL_MAX_Y_ROT_FROM_CENTER: i32 = 10;

static MOVE_CONTROL: SmoothSwimmingMoveControl = SmoothSwimmingMoveControl::new(
    MOVE_CONTROL_MAX_TURN_X,
    MOVE_CONTROL_MAX_TURN_Y,
    MOVE_CONTROL_IN_WATER_SPEED,
    MOVE_CONTROL_OUTSIDE_WATER_SPEED,
    true,
);
static LOOK_CONTROL: SmoothSwimmingLookControl =
    SmoothSwimmingLookControl::new(LOOK_CONTROL_MAX_Y_ROT_FROM_CENTER);
static BRAIN_SENSORS: [SensorType<TadpoleEntity>; 4] = [
    SensorType::nearest_living_entities(),
    SensorType::nearest_players(),
    SensorType::hurt_by(),
    SensorType::frog_temptations(),
];
static BRAIN_PROVIDER: BrainProvider<TadpoleEntity> =
    BrainProvider::new(&BRAIN_SENSORS, TadpoleAi::activities);

/// Server-side tadpole growth state.
struct TadpoleState {
    age: i32,
    age_lock_particle_timer: i32,
}

/// A tadpole entity.
///
/// Tadpoles have no natural spawn placement; they hatch from frogspawn.
#[entity_behavior(class = "Tadpole")]
pub struct TadpoleEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    entity_data: SyncMutex<TadpoleEntityData>,
    state: SyncMutex<TadpoleState>,
}

// SAFETY: The owner-scoped type key uniquely identifies TadpoleEntity.
unsafe impl DowncastType for TadpoleEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/tadpole");
}

impl TadpoleEntity {
    /// Creates a new tadpole.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Loads a saved tadpole.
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
        mob_base
            .navigation()
            .lock()
            .set_navigation_type(NavigationType::WaterBound);
        mob_base
            .pathfinding_malus()
            .lock()
            .set(PathType::Water, 0.0);
        {
            let mut goal_selector = mob_base.goal_selector().lock();
            goal_selector.add_goal(PANIC_GOAL_PRIORITY, PanicGoal::new(PANIC_GOAL_SPEED));
            goal_selector.add_goal(
                AVOID_PLAYER_GOAL_PRIORITY,
                AvoidEntityGoal::with_selector(
                    AVOID_PLAYER_DISTANCE,
                    AVOID_PLAYER_WALK_SPEED,
                    AVOID_PLAYER_SPRINT_SPEED,
                    |target, _| abstract_fish::avoids(target),
                ),
            );
            goal_selector.add_goal(
                SWIM_GOAL_PRIORITY,
                RandomSwimmingGoal::new(SWIM_GOAL_SPEED, SWIM_GOAL_INTERVAL),
            );
        }
        let mut entity_data = TadpoleEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);

        let tadpole = Self {
            base,
            entity_type,
            living_base,
            mob_base,
            entity_data: SyncMutex::new(entity_data),
            state: SyncMutex::new(TadpoleState {
                age: 0,
                age_lock_particle_timer: 0,
            }),
        };
        BRAIN_PROVIDER.make_brain(tadpole.living_base.brain());
        tadpole
    }

    /// Ticks this tadpole has grown.
    #[must_use]
    pub fn age(&self) -> i32 {
        self.state.lock().age
    }

    /// Whether a golden dandelion stopped this tadpole from growing.
    #[must_use]
    pub fn is_age_locked(&self) -> bool {
        *self.entity_data.lock().age_locked.get()
    }

    fn set_age_locked(&self, age_locked: bool) {
        self.entity_data.lock().age_locked.set(age_locked);
    }

    /// Sets the growth age, turning into a frog once it reaches [`TICKS_TO_BE_FROG`].
    pub fn set_age(&self, age: i32) {
        self.state.lock().age = age;
        if age >= TICKS_TO_BE_FROG {
            self.age_up();
        }
    }

    fn ticks_left_until_adult(&self) -> i32 {
        (TICKS_TO_BE_FROG - self.age()).max(0)
    }

    /// Grows by `seconds` of age.
    fn age_up_by(&self, seconds: i32) {
        self.set_age(self.age() + seconds * TICKS_PER_SECOND);
    }

    /// Turns into a frog that keeps this tadpole's name and other converted state.
    fn age_up(&self) {
        let Some(world) = self.level() else {
            return;
        };
        let previous_dimensions = self.dimensions_for_pose(self.pose());
        let finalize = |frog: &dyn Mob| {
            let difficulty = world.get_current_difficulty_at(frog.block_position());
            let _ = frog.finalize_spawn(&world, difficulty, EntitySpawnReason::Conversion, None);
            frog.set_persistence_required();
            frog.fudge_position_after_size_change(previous_dimensions);
            self.play_sound(
                &sound_events::ENTITY_TADPOLE_GROW_UP,
                GROW_UP_VOLUME,
                GROW_UP_PITCH,
            );
        };
        let _ = self.convert_to(
            &vanilla_entities::FROG,
            ConversionParams::single(false, false),
            Some(&finalize),
        );
    }

    fn is_food(item_stack: &ItemStack) -> bool {
        FrogAi::is_temptation(item_stack)
    }

    fn feed(&self, player: &Player, hand: InteractionHand) {
        Mob::use_player_item(self, player, hand);
        self.age_up_by(AgeableMobBase::get_speed_up_seconds_when_feeding(
            self.ticks_left_until_adult(),
        ));
        // VANILLA CLIENT-LOCAL: `Level.addParticle` spawns the feeding particles.
    }

    /// Vanilla `AgeableMob.canUseGoldenDandelion` with `isBaby` always set.
    fn can_use_golden_dandelion(&self, item_stack: &ItemStack) -> bool {
        item_stack.is(&vanilla_items::GOLDEN_DANDELION)
            && self.state.lock().age_lock_particle_timer == 0
            && !REGISTRY
                .entity_types
                .is_in_tag(self.entity_type, &EntityTypeTag::CANNOT_BE_AGE_LOCKED)
    }

    /// Vanilla `AgeableMob.setAgeLocked` with `Tadpole.setAgeLockedData`.
    fn toggle_age_lock(&self, player: &Player, hand: InteractionHand) {
        self.set_age_locked(!self.is_age_locked());
        self.set_age(0);
        self.state.lock().age_lock_particle_timer = AGE_LOCK_PARTICLE_TICKS;
        Mob::use_player_item(self, player, hand);
        let age_locked = self.is_age_locked();
        if age_locked {
            self.set_persistence_required();
        }
        if let Some(world) = self.level() {
            let sound = if age_locked {
                &sound_events::ITEM_GOLDEN_DANDELION_USE
            } else {
                &sound_events::ITEM_GOLDEN_DANDELION_UNUSE
            };
            world.play_sound(
                sound,
                SoundSource::Players,
                self.block_position(),
                1.0,
                1.0,
                None,
            );
        }
    }

    /// Vanilla `AgeableMob.makeAgeLockedParticle`.
    fn tick_age_lock_particles(&self) {
        let timer = self.state.lock().age_lock_particle_timer;
        if timer <= 0 {
            return;
        }
        if timer % AGE_LOCK_PARTICLE_INTERVAL == 0
            && let Some(world) = self.level()
        {
            let age_locked = self.is_age_locked();
            let (particle, y_offset) = if age_locked {
                (
                    &vanilla_particle_types::PAUSE_MOB_GROWTH,
                    AGE_LOCKED_PARTICLE_Y_OFFSET,
                )
            } else {
                (&vanilla_particle_types::RESET_MOB_GROWTH, 0.0)
            };
            let dimensions = self.base().dimensions();
            let position = self.position();
            let width = f64::from(dimensions.width);
            let height = f64::from(dimensions.height);
            let spawn = DVec3::new(
                position.x + width * (2.0 * rand::random::<f64>() - 1.0),
                position.y
                    + height * rand::random::<f64>() * AGE_LOCK_PARTICLE_Y_SPREAD
                    + height
                    + y_offset,
                position.z + width * (2.0 * rand::random::<f64>() - 1.0),
            );
            world.send_particles(ParticleData::simple(particle), spawn, 1, DVec3::ZERO, 0.0);
        }
        self.state.lock().age_lock_particle_timer = timer - 1;
    }
}

impl Entity for TadpoleEntity {
    fn base(&self) -> &EntityBase {
        &self.base
    }

    fn entity_type(&self) -> EntityTypeRef {
        self.entity_type
    }

    fn base_tick(&self) {
        let air_supply = self.air_supply();
        Mob::base_tick_mob(self);
        self.handle_water_animal_air_supply(air_supply);
    }

    fn dimensions_for_pose(&self, _pose: EntityPose) -> EntityDimensions {
        let scale = LivingEntity::get_scale(self);
        if self.entity_type.fixed {
            self.entity_type.dimensions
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
        SoundSource::Neutral
    }

    fn swim_sound(&self) -> SoundEventRef {
        &sound_events::ENTITY_FISH_SWIM
    }

    fn play_step_sound(&self, _pos: BlockPos, _block_state: BlockStateId) {}

    fn save_additional(&self, nbt: &mut NbtCompound) {
        self.save_mob(nbt);
        nbt.insert("FromBucket", self.from_bucket());
        nbt.insert(AGE_TAG, self.age());
        nbt.insert(AGE_LOCKED_TAG, self.is_age_locked());
    }

    fn load_additional(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.load_mob(nbt);
        self.set_age(nbt.int_value(AGE_TAG).unwrap_or(0));
        self.set_age_locked(
            nbt.byte_value(AGE_LOCKED_TAG)
                .is_some_and(|value| value != 0),
        );
    }
}

impl LivingEntity for TadpoleEntity {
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
        Some(&sound_events::ENTITY_TADPOLE_HURT)
    }

    fn death_sound(&self) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_TADPOLE_DEATH)
    }

    fn should_drop_experience(&self) -> bool {
        false
    }

    fn base_experience_reward(&self) -> i32 {
        1 + rand::random_range(0..3)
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
        if !self.is_age_locked() {
            self.set_age(self.age() + 1);
        }
        self.tick_age_lock_particles();
        result
    }
}

impl Mob for TadpoleEntity {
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

    fn custom_server_ai_step(&self, entity: &SharedEntity) {
        if let Some(world) = self.level() {
            self.living_base.brain().tick(&world, entity);
        }
        TadpoleAi::update_activity(self);
    }

    fn tick_move_control(&self) {
        MOVE_CONTROL.tick(self);
    }

    fn tick_look_control(&self) {
        LOOK_CONTROL.tick(self);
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
        self.is_passenger() || self.is_leashed() || self.from_bucket()
    }

    fn remove_when_far_away(&self, _dist_sqr: f64) -> bool {
        !self.from_bucket() && self.custom_name().is_none()
    }

    fn mob_interact(&self, player: &Player, hand: InteractionHand) -> InteractionResult {
        let item_stack = player.inventory.lock().get_item_in_hand(hand).clone();
        if Self::is_food(&item_stack) && !self.is_age_locked() {
            self.feed(player, hand);
            return InteractionResult::Success;
        }
        if self.can_use_golden_dandelion(&item_stack) {
            self.toggle_age_lock(player, hand);
            return InteractionResult::Success;
        }
        // Vanilla tries the bucket pickup again in `AbstractFish.mobInteract`, which
        // cannot succeed where this one failed.
        bucket_mob_pickup(player, hand, self).unwrap_or(InteractionResult::Pass)
    }
}

impl PathfinderMob for TadpoleEntity {}

impl WaterAnimal for TadpoleEntity {}

impl AbstractFish for TadpoleEntity {
    fn flop_sound(&self) -> SoundEventRef {
        &sound_events::ENTITY_TADPOLE_FLOP
    }
}

impl Bucketable for TadpoleEntity {
    /// Tadpoles always count as bucketed, so they never despawn.
    fn from_bucket(&self) -> bool {
        true
    }

    fn set_from_bucket(&self, _from_bucket: bool) {}

    fn save_to_bucket_tag(&self, bucket: &mut ItemStack) {
        save_default_data_to_bucket_tag(self, bucket);
        update_bucket_entity_data(bucket, |tag| {
            tag.insert(AGE_TAG, self.age());
            tag.insert(AGE_LOCKED_TAG, self.is_age_locked());
        });
    }

    fn load_from_bucket_tag(&self, tag: &NbtCompound) {
        load_default_data_from_bucket_tag(self, tag);
        if let Some(age) = tag.int(AGE_TAG) {
            self.set_age(age);
        }
        self.set_age_locked(tag.byte(AGE_LOCKED_TAG).is_some_and(|value| value != 0));
    }

    fn bucket_item_stack(&self) -> ItemStack {
        ItemStack::new(&vanilla_items::TADPOLE_BUCKET)
    }

    fn pickup_sound(&self) -> SoundEventRef {
        &sound_events::ITEM_BUCKET_FILL_TADPOLE
    }
}
