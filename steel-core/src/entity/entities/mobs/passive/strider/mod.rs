//! Vanilla `Strider`: a lava-walking Nether animal that can be saddled and steered with a
//! warped fungus on a stick.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak};

use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_macros::entity_behavior;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::entity_type::{
    EntityAttachmentPoint, EntityAttachments, EntityDimensions, EntityTypeRef,
};
use steel_registry::item_stack::ItemStack;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_block_tags::BlockTag;
use steel_registry::vanilla_entity_data::StriderEntityData;
use steel_registry::vanilla_fluid_tags::FluidTag;
use steel_registry::vanilla_item_tags::ItemTag;
use steel_registry::{
    sound_events, vanilla_attributes, vanilla_blocks, vanilla_entities, vanilla_items,
};
use steel_utils::locks::SyncMutex;
use steel_utils::random::RandomSource;
use steel_utils::types::InteractionHand;
use steel_utils::{
    BlockPos, BlockStateId, Downcast as _, DowncastType, DowncastTypeKey, Identifier,
};

use crate::behavior::{BLOCK_BEHAVIORS, InteractionResult};
use crate::entity::ai::goal::{
    BreedGoal, FollowParentGoal, Goal, GoalControls, LookAtPlayerGoal, MoveToBlockGoal, PanicGoal,
    RandomLookAroundGoal, RandomStrollGoal, TemptGoal,
};
use crate::entity::ai::path::{PathComputationType, PathType};
use crate::entity::attribute::{AttributeModifier, AttributeModifierOperation};
use crate::entity::damage::DamageSource;
use crate::entity::spawn::{AgeableMobGroupData, ZombieGroupData};
use crate::entity::{
    AgeableMob, AgeableMobBase, Animal, AnimalBase, DefaultEntityPush, ENTITIES, Entity,
    EntityBase, EntityBaseLoad, EntityPose, EntitySpawnReason, EntitySyncedData, ItemBasedSteering,
    ItemSteerable, LivingEntity, LivingEntityBase, LivingEntitySyncedData, Mob, MobBase,
    MoveResult, PathfinderMob, SharedEntity, SpawnGroupData, SpawnRule, sync_dirty_mob_effects,
};
use crate::fluid::{FluidState, get_fluid_state_from_block};
use crate::inventory::equipment::EquipmentSlot;
use crate::player::Player;
use crate::world::{DifficultyInstance, LevelReader, ServerLevelAccessor, World};

/// Vanilla `SUFFOCATING_MODIFIER`: a cold strider slows down by a third.
const SUFFOCATING_MODIFIER_ID: Identifier = Identifier::vanilla_static("suffocating");
const SUFFOCATING_MODIFIER: f64 = -0.34;
/// Vanilla `SUFFOCATE_STEERING_MODIFIER` and `STEERING_MODIFIER`.
const SUFFOCATE_STEERING_MODIFIER: f32 = 0.35;
const STEERING_MODIFIER: f32 = 0.55;
const BABY_PASSENGER_ATTACHMENTS: [EntityAttachmentPoint; 1] =
    [EntityAttachmentPoint::new(0.0, 0.656_25, 0.0)];
/// Vanilla `BABY_DIMENSIONS`.
const BABY_DIMENSIONS: EntityDimensions = EntityDimensions::new_with_attachments(
    0.45,
    0.85,
    0.4375,
    EntityAttachments::new(&BABY_PASSENGER_ATTACHMENTS, &[], &[], &[]),
);
/// Vanilla `nextStep`: `moveDist + 0.6`.
const STEP_DISTANCE: f32 = 0.6;
const SOUND_VOLUME: f32 = 1.0;
const SOUND_PITCH: f32 = 1.0;
/// Vanilla `tick`: happy sounds while tempted, retreat sounds while panicking.
const HAPPY_SOUND_CHANCE: u32 = 140;
const RETREAT_SOUND_CHANCE: u32 = 60;
/// Vanilla `getLiquidCollisionShape`: the top of the lava it stands on.
const LIQUID_COLLISION_TOP: f64 = 0.5;
const COLLISION_EPSILON: f64 = 1.0e-5;
/// Vanilla `floatStrider`: buoyancy in lava.
const LAVA_DAMPING: f64 = 0.5;
const LAVA_BUOYANCY: f64 = 0.05;
/// Vanilla `getWalkTargetValue`: lava is where a strider wants to be.
const LAVA_WALK_VALUE: f32 = 10.0;
/// Vanilla `finalizeSpawn`: one in thirty adults carries a zombified piglin, one in ten a baby.
const ZOMBIFIED_PIGLIN_JOCKEY_CHANCE: u32 = 30;
const BABY_STRIDER_JOCKEY_CHANCE: u32 = 10;
/// Vanilla `jockey.setAge(-24000)`.
const BABY_JOCKEY_AGE: i32 = -24_000;
/// Vanilla `AgeableMobGroupData(0.5F)` and `(0.0F)`.
const GROUP_BABY_CHANCE: f32 = 0.5;
const JOCKEY_GROUP_BABY_CHANCE: f32 = 0.0;
/// Vanilla `getMoveToTarget` search: eight across, two up or down.
const LAVA_SEARCH_RANGE: i32 = 8;
const LAVA_VERTICAL_SEARCH_RANGE: i32 = 2;
/// Vanilla `StriderGoToLavaGoal.shouldRecalculatePath`: every second.
const LAVA_RECALCULATE_PATH_INTERVAL: i32 = 20;
const WATER_MALUS: f32 = -1.0;
const OPEN_MALUS: f32 = 0.0;
const LOOK_DISTANCE: f64 = 8.0;
const LOOK_PROBABILITY: f32 = 0.02;
const STROLL_INTERVAL: i32 = 60;
/// Vanilla `Zombie.getSpawnAsBabyOdds`.
const ZOMBIE_BABY_CHANCE: f32 = 0.05;

/// A strider.
#[entity_behavior(class = "Strider", spawn_rule)]
pub struct StriderEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    ageable_base: AgeableMobBase,
    animal_base: AnimalBase,
    steering: SyncMutex<ItemBasedSteering>,
    entity_data: SyncMutex<StriderEntityData>,
    being_tempted: Arc<AtomicBool>,
}

// SAFETY: The owner-scoped type key uniquely identifies StriderEntity.
unsafe impl DowncastType for StriderEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/strider");
}

/// Vanilla's tempt goal, also telling the strider whether it is running
/// (`isBeingTempted`).
struct StriderTemptGoal {
    inner: TemptGoal,
    running: Arc<AtomicBool>,
}

impl Goal for StriderTemptGoal {
    fn controls(&self) -> GoalControls {
        self.inner.controls()
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.inner.can_use(mob)
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.inner.can_continue_to_use(mob)
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        self.inner.start(mob);
        self.running
            .store(self.inner.is_running(), Ordering::Relaxed);
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        self.inner.stop(mob);
        self.running
            .store(self.inner.is_running(), Ordering::Relaxed);
    }

    fn requires_update_every_tick(&self) -> bool {
        self.inner.requires_update_every_tick()
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, entity: &SharedEntity) {
        self.inner.tick(mob, entity);
    }
}

/// Vanilla `Strider.StriderGoToLavaGoal`: walks to lava it can stand above.
struct StriderGoToLavaGoal {
    inner: MoveToBlockGoal,
}

impl StriderGoToLavaGoal {
    fn new(speed_modifier: f64) -> Self {
        Self {
            inner: MoveToBlockGoal::with_vertical_search_range(
                speed_modifier,
                LAVA_SEARCH_RANGE,
                LAVA_VERTICAL_SEARCH_RANGE,
                Self::is_valid_target,
            )
            .with_move_to_target(|pos| pos)
            .with_recalculate_path_interval(LAVA_RECALCULATE_PATH_INTERVAL),
        }
    }

    /// Vanilla `isValidTarget`: lava with room to walk above it.
    fn is_valid_target(world: &World, pos: BlockPos) -> bool {
        world.get_block_state(pos).get_block() == &vanilla_blocks::LAVA
            && BLOCK_BEHAVIORS
                .get_behavior(world.get_block_state(pos.above()).get_block())
                .is_pathfindable(
                    world.get_block_state(pos.above()),
                    PathComputationType::Land,
                )
    }

    fn in_lava(mob: &dyn PathfinderMob) -> bool {
        mob.is_in_lava()
    }
}

impl Goal for StriderGoToLavaGoal {
    fn controls(&self) -> GoalControls {
        self.inner.controls()
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        !Self::in_lava(mob) && self.inner.can_use(mob)
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        !Self::in_lava(mob)
            && mob
                .level()
                .is_some_and(|world| Self::is_valid_target(&world, self.inner.block_pos()))
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        self.inner.start(mob);
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        self.inner.stop(mob);
    }

    fn requires_update_every_tick(&self) -> bool {
        self.inner.requires_update_every_tick()
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, entity: &SharedEntity) {
        self.inner.tick(mob, entity);
    }
}

impl StriderEntity {
    pub(crate) const SPAWN_RULE: SpawnRule = Self::check_strider_spawn_rules;

    /// Creates a new strider.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Loads a saved strider.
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
            malus.set(PathType::Lava, OPEN_MALUS);
            malus.set(PathType::FireInNeighbor, OPEN_MALUS);
            malus.set(PathType::Fire, OPEN_MALUS);
        }
        let mut entity_data = StriderEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);
        let being_tempted = Arc::new(AtomicBool::new(false));
        {
            let mut goals = mob_base.goal_selector().lock();
            goals.add_goal(1, PanicGoal::new(1.65));
            goals.add_goal(2, BreedGoal::new(1.0));
            goals.add_goal(
                3,
                StriderTemptGoal {
                    inner: TemptGoal::new(
                        1.4,
                        |item_stack| item_stack.item().has_tag(&ItemTag::STRIDER_TEMPT_ITEMS),
                        false,
                    ),
                    running: Arc::clone(&being_tempted),
                },
            );
            goals.add_goal(4, StriderGoToLavaGoal::new(1.0));
            goals.add_goal(5, FollowParentGoal::new(1.0));
            goals.add_goal(7, RandomStrollGoal::with_interval(1.0, STROLL_INTERVAL));
            goals.add_goal(8, LookAtPlayerGoal::new(LOOK_DISTANCE));
            goals.add_goal(8, RandomLookAroundGoal::new());
            goals.add_goal(
                9,
                LookAtPlayerGoal::new_for_living_entities(
                    LOOK_DISTANCE,
                    LOOK_PROBABILITY,
                    |entity, _| entity.entity_type() == &vanilla_entities::STRIDER,
                ),
            );
        }
        Self {
            base,
            entity_type,
            living_base,
            mob_base,
            ageable_base: AgeableMobBase::new(),
            animal_base: AnimalBase::new(),
            steering: SyncMutex::new(ItemBasedSteering::new()),
            entity_data: SyncMutex::new(entity_data),
            being_tempted,
        }
    }

    /// Vanilla `checkStriderSpawnRules`: on top of a lava column, under air.
    fn check_strider_spawn_rules(
        _entity_type: EntityTypeRef,
        level: &dyn ServerLevelAccessor,
        _spawn_reason: EntitySpawnReason,
        pos: BlockPos,
        _random: &mut RandomSource,
    ) -> bool {
        let mut check = pos.above();
        while get_fluid_state_from_block(level.get_block_state(check))
            .fluid_id
            .has_tag(&FluidTag::LAVA)
        {
            check = check.above();
        }
        level.get_block_state(check).is_air()
    }

    /// Vanilla `isSuffocating`.
    #[must_use]
    pub fn is_suffocating(&self) -> bool {
        *self.entity_data.lock().suffocating.get()
    }

    /// Vanilla `setSuffocating`: a cold strider slows down.
    pub fn set_suffocating(&self, suffocating: bool) {
        self.entity_data.lock().suffocating.set(suffocating);
        let mut attributes = self.attributes().lock();
        if suffocating {
            attributes.set_modifier(
                vanilla_attributes::MOVEMENT_SPEED,
                AttributeModifier {
                    id: SUFFOCATING_MODIFIER_ID,
                    amount: SUFFOCATING_MODIFIER,
                    operation: AttributeModifierOperation::AddMultipliedBase,
                },
                false,
            );
        } else {
            attributes
                .remove_modifier(vanilla_attributes::MOVEMENT_SPEED, &SUFFOCATING_MODIFIER_ID);
        }
    }

    fn is_being_tempted(&self) -> bool {
        self.being_tempted.load(Ordering::Relaxed)
    }

    /// Vanilla `tick`'s warmth check: warm blocks, lava, or riding a warm strider.
    fn update_suffocation(&self, world: &World) {
        let inside = world.get_block_state(self.block_position());
        let on = self
            .on_pos_legacy()
            .map_or(inside, |pos| world.get_block_state(pos));
        let in_warm_blocks = inside.get_block().has_tag(&BlockTag::STRIDER_WARM_BLOCKS)
            || on.get_block().has_tag(&BlockTag::STRIDER_WARM_BLOCKS)
            || self.fluid_contact().lava_height() > 0.0;
        let on_warm_strider = self.vehicle().is_some_and(|vehicle| {
            vehicle
                .downcast_ref::<Self>()
                .is_some_and(|strider| !strider.is_suffocating())
        });
        self.set_suffocating(!in_warm_blocks && !on_warm_strider);
    }

    /// Vanilla `floatStrider`: rests on lava, or bobs up through it.
    fn float_strider(&self, world: &World) {
        if !self.is_in_lava() {
            return;
        }
        let pos = self.block_position();
        let above_surface =
            self.position().y > f64::from(pos.y()) + LIQUID_COLLISION_TOP - COLLISION_EPSILON;
        let lava_above = get_fluid_state_from_block(world.get_block_state(pos.above()))
            .fluid_id
            .has_tag(&FluidTag::LAVA);
        if above_surface && !lava_above {
            self.base.set_on_ground(true);
        } else {
            self.set_velocity(self.velocity() * LAVA_DAMPING + DVec3::new(0.0, LAVA_BUOYANCY, 0.0));
        }
    }

    fn set_ridden_rotation(&self, controller_yaw: f32, controller_pitch: f32) {
        self.set_rotation((controller_yaw, controller_pitch * 0.5));
        self.base.set_old_yaw_to_current();
        let yaw = self.rotation().0;
        self.set_y_body_rot(yaw);
        self.set_y_head_rot(yaw);
    }

    /// Vanilla `spawnJockey`: a rider finalized and mounted on the new strider.
    fn spawn_jockey(
        &self,
        level: &dyn ServerLevelAccessor,
        difficulty: DifficultyInstance,
        jockey: &SharedEntity,
        jockey_group_data: Option<SpawnGroupData>,
    ) {
        let (yaw, _) = self.rotation();
        jockey.set_rotation((yaw, 0.0));
        if let Some(mob) = jockey.as_mob() {
            let _ = mob.finalize_spawn(
                level,
                difficulty,
                EntitySpawnReason::Jockey,
                jockey_group_data,
            );
        }
        self.base.queue_spawn_passenger(SharedEntity::clone(jockey));
    }
}

impl DefaultEntityPush for StriderEntity {}

impl Entity for StriderEntity {
    fn as_default_entity_push(&self) -> Option<&dyn DefaultEntityPush> {
        Some(self)
    }

    fn base(&self) -> &EntityBase {
        &self.base
    }

    fn entity_type(&self) -> EntityTypeRef {
        self.entity_type
    }

    /// Vanilla `tick`: sounds, warmth, the living tick, then floating on lava.
    fn tick(self: Arc<Self>) {
        if self.is_being_tempted() && rand::random_range(0..HAPPY_SOUND_CHANCE) == 0 {
            self.make_sound(Some(&sound_events::ENTITY_STRIDER_HAPPY));
        } else if self.is_panicking() && rand::random_range(0..RETREAT_SOUND_CHANCE) == 0 {
            self.make_sound(Some(&sound_events::ENTITY_STRIDER_RETREAT));
        }
        let world = self.level();
        if !self.is_no_ai()
            && let Some(world) = &world
        {
            self.update_suffocation(world);
        }
        let entity: SharedEntity = Arc::<Self>::clone(&self);
        self.tick_living_entity(&entity);
        if let Some(world) = &world {
            self.float_strider(world);
        }
    }

    fn base_tick(&self) {
        Mob::base_tick_mob(self);
    }

    fn dimensions_for_pose(&self, _pose: EntityPose) -> EntityDimensions {
        let scale = LivingEntity::get_scale(self);
        if AgeableMob::is_baby(self) {
            BABY_DIMENSIONS.scale(scale)
        } else {
            self.entity_type.dimensions.scale(scale)
        }
    }

    fn controlling_passenger(&self) -> Option<SharedEntity> {
        if self.is_saddled()
            && let Some(passenger) = self.first_passenger()
            && passenger.as_player().is_some_and(|player| {
                player.is_holding(&mut |item_stack: &ItemStack| {
                    item_stack.is(&vanilla_items::WARPED_FUNGUS_ON_A_STICK)
                })
            })
        {
            return Some(passenger);
        }
        self.controlling_passenger_mob()
    }

    /// Vanilla `canAddPassenger`: one rider, and not with its eyes in lava.
    fn can_add_passenger(&self, _passenger: &dyn Entity) -> bool {
        !self.is_vehicle() && !self.is_eye_in_lava()
    }

    /// Vanilla `isOnFire`: never.
    fn is_on_fire(&self) -> bool {
        false
    }

    fn next_step(&self) -> f32 {
        self.base().movement_progress().move_dist() + STEP_DISTANCE
    }

    fn play_step_sound(&self, _pos: BlockPos, _block_state: BlockStateId) {
        let sound = if self.is_in_lava() {
            &sound_events::ENTITY_STRIDER_STEP_LAVA
        } else {
            &sound_events::ENTITY_STRIDER_STEP
        };
        self.play_sound(sound, SOUND_VOLUME, SOUND_PITCH);
    }

    /// Vanilla `checkFallDamage`: lava breaks any fall.
    fn check_fall_damage(
        self: Arc<Self>,
        vertical_movement: f64,
        on_ground: bool,
        on_state: BlockStateId,
        pos: BlockPos,
        world: &Arc<World>,
    ) {
        if self.is_in_lava() {
            self.base.reset_fall_distance();
        } else {
            self.default_check_fall_damage(vertical_movement, on_ground, on_state, pos, world);
        }
    }

    fn synced_data(&self) -> Option<&dyn EntitySyncedData> {
        Some(&self.entity_data)
    }

    fn update_data_before_sync(&self) {
        sync_dirty_mob_effects(&self.living_base, &self.entity_data);
    }

    fn save_additional(&self, nbt: &mut NbtCompound) {
        self.save_mob(nbt);
        self.save_ageable_mob(nbt);
        self.save_animal(nbt);
    }

    fn load_additional(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.load_mob(nbt);
        self.load_ageable_mob(nbt);
        self.load_animal(nbt);
    }
}

impl LivingEntity for StriderEntity {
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

    fn hurt_sound(&self, _source: &DamageSource) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_STRIDER_HURT)
    }

    fn death_sound(&self) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_STRIDER_DEATH)
    }

    fn can_stand_on_fluid(&self, fluid_state: FluidState) -> bool {
        fluid_state.fluid_id.has_tag(&FluidTag::LAVA)
    }

    fn is_sensitive_to_water(&self) -> bool {
        true
    }

    fn can_use_slot(&self, slot: EquipmentSlot) -> bool {
        slot != EquipmentSlot::Saddle || (Entity::is_alive(self) && !AgeableMob::is_baby(self))
    }

    fn can_dispenser_equip_into_slot(&self, slot: EquipmentSlot) -> bool {
        slot == EquipmentSlot::Saddle || Mob::can_pick_up_loot(self)
    }

    fn equip_sound(&self, slot: EquipmentSlot, _stack: &ItemStack) -> Option<SoundEventRef> {
        (slot == EquipmentSlot::Saddle).then_some(&sound_events::ENTITY_STRIDER_SADDLE)
    }

    fn server_ai_step(&self, entity: &SharedEntity) {
        Mob::mob_server_ai_step(self, entity);
    }

    fn tick_ridden(&self, controller: &Player, _ridden_input: DVec3) {
        let (yaw, pitch) = controller.rotation();
        self.set_ridden_rotation(yaw, pitch);
        ItemSteerable::tick_boost(self);
    }

    fn ridden_input(&self, _controller: &Player, _self_input: DVec3) -> DVec3 {
        DVec3::new(0.0, 0.0, 1.0)
    }

    /// Vanilla `getRiddenSpeed`: slower while cold.
    fn ridden_speed(&self, _controller: &Player) -> f32 {
        let movement_speed = self
            .attributes()
            .lock()
            .required_value(vanilla_attributes::MOVEMENT_SPEED) as f32;
        let steering = if self.is_suffocating() {
            SUFFOCATE_STEERING_MODIFIER
        } else {
            STEERING_MODIFIER
        };
        movement_speed * steering * ItemSteerable::boost_factor(self)
    }

    fn ai_step(&self, entity: &SharedEntity) -> Option<MoveResult> {
        let result = Mob::mob_ai_step(self, entity);
        AgeableMob::tick_ageable_mob(self);
        Animal::tick_animal_love(self);
        result
    }
}

impl AgeableMob for StriderEntity {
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

    fn age_boundary_changed(&self, _baby: bool) {
        self.refresh_dimensions();
    }
}

impl Animal for StriderEntity {
    fn animal_base(&self) -> &AnimalBase {
        &self.animal_base
    }

    fn is_food(&self, item_stack: &ItemStack) -> bool {
        item_stack.item().has_tag(&ItemTag::STRIDER_FOOD)
    }
}

impl ItemSteerable for StriderEntity {
    fn item_based_steering(&self) -> &SyncMutex<ItemBasedSteering> {
        &self.steering
    }

    fn boost_time_total(&self) -> i32 {
        *self.entity_data.lock().boost_time.get()
    }

    fn set_boost_time_total(&self, boost_time_total: i32) {
        self.entity_data.lock().boost_time.set(boost_time_total);
    }
}

impl Mob for StriderEntity {
    fn mob_base(&self) -> &MobBase {
        &self.mob_base
    }

    fn tick_goal_selectors(&self, entity: &SharedEntity) {
        PathfinderMob::tick_pathfinder_goal_selectors(self, entity);
    }

    fn tick_path_navigation(&self) {
        PathfinderMob::tick_pathfinder_path_navigation(self);
    }

    fn custom_server_ai_step(&self, _entity: &SharedEntity) {
        Animal::custom_server_ai_step_animal(self);
    }

    fn ambient_sound(&self) -> Option<SoundEventRef> {
        (!self.is_panicking() && !self.is_being_tempted())
            .then_some(&sound_events::ENTITY_STRIDER_AMBIENT)
    }

    /// Vanilla `checkSpawnObstruction`: only entity collisions matter.
    fn check_spawn_obstruction(&self, level: &dyn ServerLevelAccessor) -> bool {
        level.is_unobstructed(self)
    }

    /// Vanilla `finalizeSpawn`: some adults carry a zombified piglin or a baby strider.
    fn finalize_spawn(
        &self,
        level: &dyn ServerLevelAccessor,
        difficulty: DifficultyInstance,
        spawn_reason: EntitySpawnReason,
        group_data: Option<SpawnGroupData>,
    ) -> Option<SpawnGroupData> {
        if AgeableMob::is_baby(self) {
            return self.finalize_spawn_ageable_mob(level, difficulty, spawn_reason, group_data);
        }
        let world = level.get_level();
        let position = self.position();
        let group_data = if rand::random_range(0..ZOMBIFIED_PIGLIN_JOCKEY_CHANCE) == 0
            && world.is_spawning_monsters()
        {
            match ENTITIES.create(
                &vanilla_entities::ZOMBIFIED_PIGLIN,
                position,
                Arc::downgrade(&world),
            ) {
                Some(jockey) => {
                    // Vanilla `new ZombieGroupData(Zombie.getSpawnAsBabyOdds(random), false)`.
                    let zombie_data = SpawnGroupData::Zombie(ZombieGroupData {
                        is_baby: rand::random::<f32>() < ZOMBIE_BABY_CHANCE,
                        can_spawn_jockey: false,
                    });
                    self.spawn_jockey(level, difficulty, &jockey, Some(zombie_data));
                    if let Some(mob) = jockey.as_mob() {
                        mob.living_base().equipment().lock().set(
                            EquipmentSlot::MainHand,
                            ItemStack::new(&vanilla_items::WARPED_FUNGUS_ON_A_STICK),
                        );
                    }
                    self.living_base.equipment().lock().set(
                        EquipmentSlot::Saddle,
                        ItemStack::new(&vanilla_items::SADDLE),
                    );
                    self.set_guaranteed_drop(EquipmentSlot::Saddle);
                    Some(SpawnGroupData::AgeableMob(
                        AgeableMobGroupData::with_baby_spawn_chance(JOCKEY_GROUP_BABY_CHANCE),
                    ))
                }
                None => group_data,
            }
        } else if rand::random_range(0..BABY_STRIDER_JOCKEY_CHANCE) == 0 {
            match ENTITIES.create(&vanilla_entities::STRIDER, position, Arc::downgrade(&world)) {
                Some(jockey) => {
                    if let Some(ageable) = jockey.as_ageable_mob() {
                        ageable.set_age(BABY_JOCKEY_AGE);
                    }
                    self.spawn_jockey(level, difficulty, &jockey, None);
                    Some(SpawnGroupData::AgeableMob(
                        AgeableMobGroupData::with_baby_spawn_chance(JOCKEY_GROUP_BABY_CHANCE),
                    ))
                }
                None => group_data,
            }
        } else {
            Some(SpawnGroupData::AgeableMob(
                AgeableMobGroupData::with_baby_spawn_chance(GROUP_BABY_CHANCE),
            ))
        };
        self.finalize_spawn_ageable_mob(level, difficulty, spawn_reason, group_data)
    }

    /// Vanilla `mobInteract`: a saddled strider is ridden, food breeds it.
    fn mob_interact(&self, player: &Player, hand: InteractionHand) -> InteractionResult {
        let item_stack = {
            let inventory = player.inventory.lock();
            let item_stack = inventory.get_item_in_hand(hand);
            item_stack.copy_with_count(item_stack.count())
        };
        let has_food = self.is_food(&item_stack);
        if !has_food && self.is_saddled() && !self.is_vehicle() && !player.is_secondary_use_active()
        {
            if let Some(world) = self.level()
                && let Some(vehicle) = world.get_entity_by_id(self.id())
            {
                player.start_riding(&vehicle);
            }
            return InteractionResult::Success;
        }
        let interaction_result = Animal::mob_interact_animal(self, player, hand);
        if !interaction_result.consumes_action() {
            if LivingEntity::is_equippable_in_slot(self, &item_stack, EquipmentSlot::Saddle) {
                return LivingEntity::interact_living_entity_with_equippable(self, player, hand);
            }
            return InteractionResult::Pass;
        }
        if has_food
            && !self.is_silent()
            && let Some(world) = self.level()
        {
            let pitch = 1.0 + (rand::random::<f32>() - rand::random::<f32>()) * 0.2;
            world.play_sound_at(
                &sound_events::ENTITY_STRIDER_EAT,
                self.sound_source(),
                self.position(),
                SOUND_VOLUME,
                pitch,
                None,
            );
        }
        interaction_result
    }

    fn mob_flags(&self) -> i8 {
        *self.entity_data.lock().mob().mob_flags.get()
    }

    fn set_mob_flags(&self, flags: i8) {
        self.entity_data.lock().mob_mut().mob_flags.set(flags);
    }
}

impl PathfinderMob for StriderEntity {
    /// Vanilla `getWalkTargetValue`: lava, and nowhere else once in it.
    fn get_walk_target_value_in(&self, pos: BlockPos, level: &dyn LevelReader) -> f32 {
        if get_fluid_state_from_block(level.get_block_state(pos))
            .fluid_id
            .has_tag(&FluidTag::LAVA)
        {
            LAVA_WALK_VALUE
        } else if self.is_in_lava() {
            f32::NEG_INFINITY
        } else {
            0.0
        }
    }

    /// Vanilla `StriderPathNavigation.isStableDestination`: lava too.
    fn is_stable_destination(&self, pos: BlockPos) -> bool {
        self.level().is_some_and(|world| {
            world.get_block_state(pos).get_block() == &vanilla_blocks::LAVA
                || world.get_block_state(pos.below()).is_solid_render()
        })
    }
}

#[cfg(test)]
mod tests;
