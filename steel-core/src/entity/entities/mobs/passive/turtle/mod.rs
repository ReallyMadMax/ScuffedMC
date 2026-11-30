//! Vanilla `Turtle`: an amphibious animal that travels the sea, returns to the beach it
//! hatched on and lays its eggs there.
//!
//! TODO(drowned): vanilla drowned also target baby turtles on land
//! ([`TurtleEntity::is_baby_on_land`]), as zombies and skeletons already do.

mod goals;
mod move_control;
#[cfg(test)]
mod tests;

use std::sync::{Arc, Weak};

use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::{NbtCompound, NbtTag};
use steel_macros::entity_behavior;
use steel_protocol::packets::game::SoundSource;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::entity_data::EntityPose;
use steel_registry::entity_type::{
    EntityAttachmentPoint, EntityAttachments, EntityDimensions, EntityTypeRef,
};
use steel_registry::fluid::FluidStateExt as _;
use steel_registry::item_stack::ItemStack;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_entity_data::TurtleEntityData;
use steel_registry::vanilla_game_rules::MOB_DROPS;
use steel_registry::vanilla_item_tags::ItemTag;
use steel_registry::{
    REGISTRY, TaggedRegistryExt as _, level_events, sound_events, vanilla_attributes,
    vanilla_blocks, vanilla_damage_types, vanilla_entities, vanilla_game_events,
};
use steel_utils::locks::SyncMutex;
use steel_utils::types::InteractionHand;
use steel_utils::{BlockPos, BlockStateId, Downcast as _, DowncastType, DowncastTypeKey};

use crate::behavior::InteractionResult;
use crate::behavior::blocks::TurtleEggBlock;
use crate::entity::ai::goal::{LookAtPlayerGoal, PanicGoal, TemptGoal};
use crate::entity::ai::navigation::NavigationType;
use crate::entity::ai::path::PathType;
use crate::entity::damage::DamageSource;
use crate::entity::entities::LightningBoltEntity;
use crate::entity::{
    AgeableMob, AgeableMobBase, Animal, AnimalBase, DefaultEntityPush, Entity, EntityBase,
    EntityBaseLoad, EntitySpawnReason, EntitySyncedData, LivingEntity, LivingEntityBase, Mob,
    MobBase, MoverType, PathfinderMob, SharedEntity, SpawnGroupData, SpawnRule,
    sync_dirty_mob_effects,
};
use crate::fluid::get_fluid_state_from_block;
use crate::loot::vanilla_loot_tables;
use crate::physics::MoveResult;
use crate::player::Player;
use crate::world::{DifficultyInstance, LevelReader, ServerLevelAccessor, World};
use goals::{
    TurtleBreedGoal, TurtleGoHomeGoal, TurtleGoToWaterGoal, TurtleLayEggGoal,
    TurtleRandomStrollGoal, TurtleTravelGoal,
};
use move_control::TurtleMoveControl;

const HOME_POS_TAG: &str = "home_pos";
const HAS_EGG_TAG: &str = "has_egg";
/// Vanilla `Turtle.BABY_SCALE`.
const BABY_SCALE: f32 = 0.3;
/// Vanilla `BABY_DIMENSIONS`: the passenger rides at the adult's height, a quarter block
/// back, before the baby scale applies.
const BABY_PASSENGER_ATTACHMENT_Z: f64 = -0.25;
static BABY_PASSENGER_ATTACHMENTS: [EntityAttachmentPoint; 1] = [EntityAttachmentPoint::new(
    0.0,
    vanilla_entities::TURTLE.dimensions.height as f64,
    BABY_PASSENGER_ATTACHMENT_Z,
)];
/// Vanilla `checkTurtleSpawnRules`: turtles spawn below this many blocks above sea level.
const SPAWN_MAX_HEIGHT_ABOVE_SEA_LEVEL: i32 = 4;
/// Vanilla `Turtle.getAmbientSoundInterval`, in ticks.
const AMBIENT_SOUND_INTERVAL: i32 = 200;
/// Vanilla `playSwimSound` plays turtle swimming this much louder.
const SWIM_SOUND_VOLUME_FACTOR: f32 = 1.5;
/// Vanilla `Entity.playSwimSound`'s pitch spread around 1.
const SWIM_SOUND_PITCH_SPREAD: f32 = 0.4;
const STEP_SOUND_VOLUME: f32 = 0.15;
const STEP_SOUND_PITCH: f32 = 1.0;
/// Vanilla `Turtle.nextStep`: shambling turtles step this often, in blocks moved.
const STEP_DISTANCE: f32 = 0.15;
const DEFAULT_STEP_HEIGHT: f32 = 1.0;
/// Vanilla `Turtle.getWalkTargetValue` for water and sand.
const PREFERRED_WALK_TARGET_VALUE: f32 = 10.0;
/// Vanilla `Turtle.travelInWater`.
const WATER_TRAVEL_SPEED: f32 = 0.1;
const WATER_TRAVEL_DRAG: f64 = 0.9;
/// An idle turtle sinks this fast, unless heading home and this close to it.
const IDLE_SINK_SPEED: f64 = 0.005;
const FLOAT_NEAR_HOME_DISTANCE: f64 = 20.0;
/// Vanilla `Turtle.aiStep`: a digging turtle kicks up sand every this many dig ticks.
const DIG_PARTICLE_INTERVAL: i32 = 5;

/// Vanilla `Turtle.registerGoals` priorities and speeds.
const PANIC_PRIORITY: i32 = 0;
const PANIC_SPEED: f64 = 1.2;
/// Vanilla `TurtlePanicGoal` runs for water this far away.
const PANIC_WATER_SEARCH_DISTANCE: i32 = 7;
const BREED_PRIORITY: i32 = 1;
const LAY_EGG_PRIORITY: i32 = 1;
const TEMPT_PRIORITY: i32 = 2;
const TEMPT_SPEED: f64 = 1.1;
const GO_TO_WATER_PRIORITY: i32 = 3;
const GO_HOME_PRIORITY: i32 = 4;
const TRAVEL_PRIORITY: i32 = 7;
const LOOK_AT_PLAYER_PRIORITY: i32 = 8;
const LOOK_AT_PLAYER_DISTANCE: f64 = 8.0;
const RANDOM_STROLL_PRIORITY: i32 = 9;
const RANDOM_STROLL_INTERVAL: i32 = 100;
/// The speed modifier of the remaining goals.
const DEFAULT_GOAL_SPEED: f64 = 1.0;
/// Vanilla's constructor: turtles path through water freely but never through doors.
const WATER_MALUS: f32 = 0.0;
const DOOR_MALUS: f32 = -1.0;

/// Turtle state kept outside the synced data.
struct TurtleState {
    /// The beach the turtle returns to; vanilla starts it at the world origin.
    home_pos: BlockPos,
    /// Where the travel goal is heading; vanilla 26.3 does not save it.
    travel_pos: Option<BlockPos>,
    going_home: bool,
    /// Ticks spent digging the nest (vanilla `layEggCounter`).
    lay_egg_counter: i32,
}

/// A turtle.
#[entity_behavior(class = "Turtle", spawn_rule)]
pub struct TurtleEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    ageable_base: AgeableMobBase,
    animal_base: AnimalBase,
    entity_data: SyncMutex<TurtleEntityData>,
    state: SyncMutex<TurtleState>,
}

// SAFETY: The owner-scoped type key uniquely identifies TurtleEntity.
unsafe impl DowncastType for TurtleEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/turtle");
}

impl TurtleEntity {
    /// Vanilla `Turtle.checkTurtleSpawnRules`: lit sand at most three blocks above sea
    /// level.
    pub(crate) const SPAWN_RULE: SpawnRule = |_entity_type, level, _spawn_reason, pos, _random| {
        pos.y() < level.sea_level() + SPAWN_MAX_HEIGHT_ABOVE_SEA_LEVEL
            && TurtleEggBlock::on_sand(level, pos)
            && <Self as Animal>::is_bright_enough_to_spawn(level, pos)
    };

    /// Creates a new turtle.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Loads a saved turtle.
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
        {
            let mut malus = mob_base.pathfinding_malus().lock();
            malus.set(PathType::Water, WATER_MALUS);
            malus.set(PathType::DoorIronClosed, DOOR_MALUS);
            malus.set(PathType::DoorWoodClosed, DOOR_MALUS);
            malus.set(PathType::DoorOpen, DOOR_MALUS);
        }
        mob_base
            .navigation()
            .lock()
            .set_navigation_type(NavigationType::Amphibious);
        Self::register_goals(&mob_base);
        let mut entity_data = TurtleEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);

        Self {
            base,
            entity_type,
            living_base,
            mob_base,
            ageable_base: AgeableMobBase::new(),
            animal_base: AnimalBase::new(),
            entity_data: SyncMutex::new(entity_data),
            state: SyncMutex::new(TurtleState {
                home_pos: BlockPos::ZERO,
                travel_pos: None,
                going_home: false,
                lay_egg_counter: 0,
            }),
        }
    }

    /// Vanilla `Turtle.registerGoals`.
    fn register_goals(mob_base: &MobBase) {
        let mut goal_selector = mob_base.goal_selector().lock();
        goal_selector.add_goal(
            PANIC_PRIORITY,
            PanicGoal::seeking_water(PANIC_SPEED, PANIC_WATER_SEARCH_DISTANCE),
        );
        goal_selector.add_goal(BREED_PRIORITY, TurtleBreedGoal::new(DEFAULT_GOAL_SPEED));
        goal_selector.add_goal(LAY_EGG_PRIORITY, TurtleLayEggGoal::new(DEFAULT_GOAL_SPEED));
        goal_selector.add_goal(
            TEMPT_PRIORITY,
            TemptGoal::new(TEMPT_SPEED, Self::is_turtle_food, false),
        );
        goal_selector.add_goal(
            GO_TO_WATER_PRIORITY,
            TurtleGoToWaterGoal::new(DEFAULT_GOAL_SPEED),
        );
        goal_selector.add_goal(GO_HOME_PRIORITY, TurtleGoHomeGoal::new(DEFAULT_GOAL_SPEED));
        goal_selector.add_goal(TRAVEL_PRIORITY, TurtleTravelGoal::new(DEFAULT_GOAL_SPEED));
        goal_selector.add_goal(
            LOOK_AT_PLAYER_PRIORITY,
            LookAtPlayerGoal::new(LOOK_AT_PLAYER_DISTANCE),
        );
        goal_selector.add_goal(
            RANDOM_STROLL_PRIORITY,
            TurtleRandomStrollGoal::new(DEFAULT_GOAL_SPEED, RANDOM_STROLL_INTERVAL),
        );
    }

    /// Vanilla `Turtle.BABY_ON_LAND_SELECTOR` on vanilla's `Turtle.class` targets: the
    /// turtles predators hunt are babies out of the water.
    #[must_use]
    pub fn is_baby_on_land(target: &dyn LivingEntity) -> bool {
        target
            .downcast_ref::<Self>()
            .is_some_and(|turtle| AgeableMob::is_baby(turtle) && !turtle.is_in_water())
    }

    fn is_turtle_food(item_stack: &ItemStack) -> bool {
        REGISTRY
            .items
            .is_in_tag(item_stack.item(), &ItemTag::TURTLE_FOOD)
    }

    /// The beach this turtle returns to.
    #[must_use]
    pub fn home_pos(&self) -> BlockPos {
        self.state.lock().home_pos
    }

    /// Makes `pos` this turtle's home.
    pub fn set_home_pos(&self, pos: BlockPos) {
        self.state.lock().home_pos = pos;
    }

    /// Whether this turtle carries an egg to lay at home.
    #[must_use]
    pub fn has_egg(&self) -> bool {
        *self.entity_data.lock().has_egg.get()
    }

    fn set_has_egg(&self, has_egg: bool) {
        self.entity_data.lock().has_egg.set(has_egg);
    }

    /// Whether this turtle is digging a nest for its egg.
    #[must_use]
    pub fn is_laying_egg(&self) -> bool {
        *self.entity_data.lock().laying_egg.get()
    }

    /// Starts or stops digging, restarting the dig counter (vanilla `setLayingEgg`).
    fn set_laying_egg(&self, laying_egg: bool) {
        self.state.lock().lay_egg_counter = i32::from(laying_egg);
        self.entity_data.lock().laying_egg.set(laying_egg);
    }

    fn lay_egg_counter(&self) -> i32 {
        self.state.lock().lay_egg_counter
    }

    fn increment_lay_egg_counter(&self) {
        self.state.lock().lay_egg_counter += 1;
    }

    /// The end of vanilla `Turtle.aiStep`: a digging turtle kicks up the sand it digs in.
    fn tick_digging(&self) {
        let counter = self.lay_egg_counter();
        if !LivingEntity::is_alive(self)
            || !self.is_laying_egg()
            || counter < 1
            || counter % DIG_PARTICLE_INTERVAL != 0
        {
            return;
        }
        let Some(world) = self.level() else {
            return;
        };
        let pos = self.block_position();
        if TurtleEggBlock::on_sand(&world, pos) {
            let sand = world.get_block_state(pos.below());
            world.level_event(
                level_events::PARTICLES_DESTROY_BLOCK,
                pos,
                level_events::encode_block_state_data(u32::from(sand.0)),
                None,
            );
            self.game_event(&vanilla_game_events::ENTITY_ACTION);
        }
    }

    /// Whether the go-home goal is running.
    fn is_going_home(&self) -> bool {
        self.state.lock().going_home
    }

    fn set_going_home(&self, going_home: bool) {
        self.state.lock().going_home = going_home;
    }

    /// Where the travel goal is heading.
    fn travel_pos(&self) -> Option<BlockPos> {
        self.state.lock().travel_pos
    }

    fn set_travel_pos(&self, travel_pos: Option<BlockPos>) {
        self.state.lock().travel_pos = travel_pos;
    }

    /// Vanilla `BABY_DIMENSIONS`.
    fn baby_dimensions(&self) -> EntityDimensions {
        let adult = self.entity_type.dimensions;
        EntityDimensions::new_with_attachments(
            adult.width,
            adult.height,
            adult.eye_height,
            EntityAttachments::new(&BABY_PASSENGER_ATTACHMENTS, &[], &[], &[]),
        )
        .scale(BABY_SCALE)
    }
}

impl DefaultEntityPush for TurtleEntity {}

impl Entity for TurtleEntity {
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
            self.baby_dimensions().scale(scale)
        } else if self.entity_type.fixed {
            self.entity_type.dimensions
        } else {
            self.entity_type.dimensions.scale(scale)
        }
    }

    fn max_up_step(&self) -> f32 {
        self.attributes()
            .lock()
            .get_value(vanilla_attributes::STEP_HEIGHT)
            .unwrap_or(f64::from(DEFAULT_STEP_HEIGHT)) as f32
    }

    /// Vanilla `Turtle.thunderHit`: lightning kills a turtle outright.
    fn thunder_hit(&self, world: &Arc<World>, _lightning_bolt: &LightningBoltEntity) {
        self.hurt_server(
            world,
            &DamageSource::environment(&vanilla_damage_types::LIGHTNING_BOLT),
            f32::MAX,
        );
    }

    fn swim_sound(&self) -> SoundEventRef {
        &sound_events::ENTITY_TURTLE_SWIM
    }

    fn play_swim_sound(&self, volume: f32) {
        let pitch = 1.0 + (rand::random::<f32>() - rand::random::<f32>()) * SWIM_SOUND_PITCH_SPREAD;
        self.play_sound(self.swim_sound(), volume * SWIM_SOUND_VOLUME_FACTOR, pitch);
    }

    fn play_step_sound(&self, _pos: BlockPos, _block_state: BlockStateId) {
        let sound = if AgeableMob::is_baby(self) {
            &sound_events::ENTITY_TURTLE_SHAMBLE_BABY
        } else {
            &sound_events::ENTITY_TURTLE_SHAMBLE
        };
        self.play_sound(sound, STEP_SOUND_VOLUME, STEP_SOUND_PITCH);
    }

    fn next_step(&self) -> f32 {
        self.base().movement_progress().move_dist() + STEP_DISTANCE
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

    /// Vanilla `Turtle.addAdditionalSaveData`, whose `home_pos` replaces any home
    /// restriction `Mob` saved under the same name.
    fn save_additional(&self, nbt: &mut NbtCompound) {
        self.save_mob(nbt);
        self.save_ageable_mob(nbt);
        self.save_animal(nbt);
        let home_pos = self.home_pos();
        nbt.insert(
            HOME_POS_TAG,
            NbtTag::IntArray(vec![home_pos.x(), home_pos.y(), home_pos.z()]),
        );
        nbt.insert(HAS_EGG_TAG, i8::from(self.has_egg()));
    }

    fn load_additional(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        let home_pos = nbt
            .int_array(HOME_POS_TAG)
            .filter(|position| position.len() == 3)
            .map_or_else(
                || self.block_position(),
                |position| BlockPos::new(position[0], position[1], position[2]),
            );
        self.set_home_pos(home_pos);
        self.load_mob(nbt);
        self.load_ageable_mob(nbt);
        self.load_animal(nbt);
        self.set_has_egg(nbt.byte(HAS_EGG_TAG).is_some_and(|value| value != 0));
    }
}

impl LivingEntity for TurtleEntity {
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

    fn hurt_sound(&self, _source: &DamageSource) -> Option<SoundEventRef> {
        Some(if AgeableMob::is_baby(self) {
            &sound_events::ENTITY_TURTLE_HURT_BABY
        } else {
            &sound_events::ENTITY_TURTLE_HURT
        })
    }

    fn death_sound(&self) -> Option<SoundEventRef> {
        Some(if AgeableMob::is_baby(self) {
            &sound_events::ENTITY_TURTLE_DEATH_BABY
        } else {
            &sound_events::ENTITY_TURTLE_DEATH
        })
    }

    fn server_ai_step(&self, entity: &SharedEntity) {
        Mob::mob_server_ai_step(self, entity);
    }

    fn ai_step(&self, entity: &SharedEntity) -> Option<MoveResult> {
        let result = Mob::mob_ai_step(self, entity);
        AgeableMob::tick_ageable_mob(self);
        Animal::tick_animal_love(self);
        self.tick_digging();
        result
    }

    fn travel_in_water(
        &self,
        entity: &SharedEntity,
        input: DVec3,
        _base_gravity: f64,
        _is_falling: bool,
        _old_y: f64,
    ) -> Option<MoveResult> {
        self.move_relative(WATER_TRAVEL_SPEED, input);
        let result = Arc::clone(entity).move_entity(MoverType::SelfMovement, self.velocity());
        self.set_velocity(self.velocity() * WATER_TRAVEL_DRAG);
        let floats_near_home = self.is_going_home()
            && self
                .home_pos()
                .closer_to_center_than(self.position(), FLOAT_NEAR_HOME_DISTANCE);
        if self.target().is_none() && !floats_near_home {
            self.set_velocity(self.velocity() - DVec3::new(0.0, IDLE_SINK_SPEED, 0.0));
        }
        result
    }
}

impl AgeableMob for TurtleEntity {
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

    /// Vanilla `Turtle.ageBoundaryReached`: a turtle that grows up drops a scute.
    fn age_boundary_changed(&self, baby: bool) {
        self.refresh_dimensions();
        if baby {
            return;
        }
        let Some(world) = self.level() else {
            return;
        };
        if world.get_game_rule(&MOB_DROPS) {
            self.drop_from_gift_loot_table(
                &vanilla_loot_tables::GAMEPLAY_TURTLE_GROW,
                &mut |_world, item_stack| {
                    self.spawn_at_location(item_stack, 0.0);
                },
            );
        }
    }
}

impl Animal for TurtleEntity {
    fn animal_base(&self) -> &AnimalBase {
        &self.animal_base
    }

    /// Vanilla `Turtle.canFallInLove`: `Animal.canFallInLove`, but never while carrying
    /// an egg.
    fn can_fall_in_love(&self) -> bool {
        self.in_love_time() <= 0 && !self.has_egg()
    }

    fn is_food(&self, item_stack: &ItemStack) -> bool {
        Self::is_turtle_food(item_stack)
    }
}

impl Mob for TurtleEntity {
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
        TurtleMoveControl::tick(self);
    }

    fn custom_server_ai_step(&self, _entity: &SharedEntity) {
        Animal::custom_server_ai_step_animal(self);
    }

    fn ambient_sound(&self) -> Option<SoundEventRef> {
        (!self.is_in_water() && self.on_ground() && !AgeableMob::is_baby(self))
            .then_some(&sound_events::ENTITY_TURTLE_AMBIENT_LAND)
    }

    fn ambient_sound_interval(&self) -> i32 {
        AMBIENT_SOUND_INTERVAL
    }

    fn mob_can_be_leashed(&self) -> bool {
        false
    }

    /// Vanilla `Turtle.finalizeSpawn`: a turtle calls the place it spawned home.
    fn finalize_spawn(
        &self,
        level: &dyn ServerLevelAccessor,
        difficulty: DifficultyInstance,
        spawn_reason: EntitySpawnReason,
        group_data: Option<SpawnGroupData>,
    ) -> Option<SpawnGroupData> {
        self.set_home_pos(self.block_position());
        self.finalize_spawn_ageable_mob(level, difficulty, spawn_reason, group_data)
    }

    fn mob_interact(&self, player: &Player, hand: InteractionHand) -> InteractionResult {
        Animal::mob_interact_animal(self, player, hand)
    }
}

impl PathfinderMob for TurtleEntity {
    fn get_walk_target_value_in(&self, pos: BlockPos, level: &dyn LevelReader) -> f32 {
        if !self.is_going_home()
            && get_fluid_state_from_block(level.get_block_state(pos)).is_water()
        {
            return PREFERRED_WALK_TARGET_VALUE;
        }
        if TurtleEggBlock::on_sand(level, pos) {
            PREFERRED_WALK_TARGET_VALUE
        } else {
            level.pathfinding_cost_from_light_levels(pos)
        }
    }

    /// Vanilla `Turtle.TurtlePathNavigation`: a travelling turtle only stops in water.
    fn is_stable_destination(&self, pos: BlockPos) -> bool {
        let Some(world) = self.level() else {
            return false;
        };
        if self.travel_pos().is_some() {
            world.get_block_state(pos).get_block() == &vanilla_blocks::WATER
        } else {
            !world.get_block_state(pos.below()).is_air()
        }
    }
}
