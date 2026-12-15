//! Vanilla `Dolphin`: an air-breathing ocean mob that swims with players, plays with items
//! and leads players to treasure when fed fish.

mod goals;
#[cfg(test)]
mod tests;

use std::sync::{Arc, Weak};

use glam::DVec3;
use goals::{
    DolphinSwimToTreasureGoal, DolphinSwimWithPlayerGoal, MoveToItemGoal, PlayWithItemsGoal,
};
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_macros::entity_behavior;
use steel_math::DEGREE_360;
use steel_protocol::packets::game::CTakeItemEntity;
use steel_registry::entity_data::EntityPose;
use steel_registry::entity_type::{
    EntityAttachmentPoint, EntityAttachments, EntityDimensions, EntityTypeRef,
};
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_entity_data::DolphinEntityData;
use steel_registry::vanilla_fluid_tags::FluidTag;
use steel_registry::vanilla_item_tags::ItemTag;
use steel_registry::{sound_events, vanilla_damage_types};
use steel_utils::locks::SyncMutex;
use steel_utils::nbt::NbtValueInput as _;
use steel_utils::types::InteractionHand;
use steel_utils::{BlockPos, ChunkPos, DowncastType, DowncastTypeKey};

use crate::behavior::InteractionResult;
use crate::entity::ai::control::{SmoothSwimmingLookControl, SmoothSwimmingMoveControl};
use crate::entity::ai::goal::{
    AvoidEntityGoal, BreathAirGoal, DolphinJumpGoal, FollowPlayerRiddenEntityGoal,
    HurtByTargetGoal, LookAtPlayerGoal, MeleeAttackGoal, RandomLookAroundGoal, RandomSwimmingGoal,
    TryFindLiquidGoal,
};
use crate::entity::ai::navigation::NavigationType;
use crate::entity::ai::path::PathType;
use crate::entity::damage::DamageSource;
use crate::entity::entities::{ElderGuardianEntity, GuardianEntity, ItemEntity};
use crate::entity::{
    AgeableMob, AgeableMobBase, AgeableMobGroupData, AgeableWaterCreature, Entity, EntityBase,
    EntityBaseLoad, EntitySpawnReason, EntitySyncedData, LivingEntity, LivingEntityBase, Mob,
    MobBase, MoverType, PathfinderMob, RemovalReason, SharedEntity, SpawnGroupData, SpawnRule,
    WATER_ANIMAL_AMBIENT_SOUND_INTERVAL, check_surface_water_spawn, sync_dirty_mob_effects,
    water_creature_experience_reward,
};
use crate::inventory::equipment::EquipmentSlot;
use crate::physics::MoveResult;
use crate::player::Player;
use crate::world::{DifficultyInstance, ServerLevelAccessor, World};

/// Vanilla `Dolphin.TOTAL_AIR_SUPPLY`.
pub const TOTAL_AIR_SUPPLY: i32 = 4800;
/// Vanilla `Dolphin.TOTAL_MOISTNESS_LEVEL`: ticks a dolphin lasts out of water.
pub const TOTAL_MOISTNESS_LEVEL: i32 = 2400;
const GOT_FISH_TAG: &str = "GotFish";
const AVOID_GUARDIAN_DISTANCE: f32 = 8.0;
const AVOID_GUARDIAN_SPEED: f64 = 1.0;
const MOISTNESS_TAG: &str = "Moistness";
/// Vanilla `Dolphin.BABY_SCALE`.
const BABY_SCALE: f32 = 0.65;
/// Vanilla `BABY_DIMENSIONS`' eye height and passenger attachment height.
const BABY_EYE_HEIGHT: f32 = 0.093_75;
const BABY_PASSENGER_ATTACHMENT_Y: f64 = 0.3125;
static BABY_PASSENGER_ATTACHMENTS: [EntityAttachmentPoint; 1] = [EntityAttachmentPoint {
    x: 0.0,
    y: BABY_PASSENGER_ATTACHMENT_Y,
    z: 0.0,
}];
/// Vanilla `Dolphin.finalizeSpawn`: a dolphin group spawns babies with this chance.
const BABY_SPAWN_CHANCE: f32 = 0.1;
/// Vanilla `getMaxHeadXRot` and `getMaxHeadYRot`.
const MAX_HEAD_ROT: f32 = 1.0;
/// Damage a dry dolphin takes each tick.
const DRY_OUT_DAMAGE: f32 = 1.0;
/// Vanilla `Dolphin.tick`: a dolphin on dry ground kicks up this fast, and this fast sideways
/// at most.
const FLOP_UP_SPEED: f64 = 0.5;
const FLOP_SIDEWAYS_SPEED: f32 = 0.2;
/// Vanilla `travelInWater`.
const WATER_TRAVEL_DRAG: f64 = 0.9;
const IDLE_SINK_SPEED: f64 = 0.005;
/// Vanilla `closeToNextPos`: within this many blocks of its path target, the dolphin picks
/// its next step.
const NEXT_POS_DISTANCE: f64 = 12.0;
const ATTACK_SOUND_VOLUME: f32 = 1.0;
const ATTACK_SOUND_PITCH: f32 = 1.0;
const EAT_SOUND_VOLUME: f32 = 1.0;
const EAT_SOUND_PITCH: f32 = 1.0;

/// Vanilla `SmoothSwimmingMoveControl(85, 10, 0.02F, 0.1F, true)`.
static MOVE_CONTROL: SmoothSwimmingMoveControl =
    SmoothSwimmingMoveControl::new(85, 10, 0.02, 0.1, true);
/// Vanilla `SmoothSwimmingLookControl(10)`.
static LOOK_CONTROL: SmoothSwimmingLookControl = SmoothSwimmingLookControl::new(10);

/// Dolphin state kept outside the synced data.
struct DolphinState {
    /// Vanilla `treasurePos`, which vanilla 26.3 does not save.
    treasure_pos: Option<BlockPos>,
}

/// A dolphin.
#[entity_behavior(class = "Dolphin", spawn_rule)]
pub struct DolphinEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    ageable_base: AgeableMobBase,
    entity_data: SyncMutex<DolphinEntityData>,
    state: SyncMutex<DolphinState>,
}

// SAFETY: The owner-scoped type key uniquely identifies DolphinEntity.
unsafe impl DowncastType for DolphinEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/dolphin");
}

impl DolphinEntity {
    /// Vanilla `SpawnPlacements` predicate:
    /// `AgeableWaterCreature.checkSurfaceAgeableWaterCreatureSpawnRules`.
    pub(crate) const SPAWN_RULE: SpawnRule =
        |_entity_type, level, _spawn_reason, pos, _random| check_surface_water_spawn(level, pos);

    /// Creates a new dolphin, its lungs full (vanilla defines the air supply from
    /// `getMaxAirSupply`).
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        let dolphin = Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        );
        dolphin.set_air_supply(TOTAL_AIR_SUPPLY);
        dolphin
    }

    /// Loads a saved dolphin.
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
        Self::register_goals(&mob_base);
        let mut entity_data = DolphinEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);

        let dolphin = Self {
            base,
            entity_type,
            living_base,
            mob_base,
            ageable_base: AgeableMobBase::new(),
            entity_data: SyncMutex::new(entity_data),
            state: SyncMutex::new(DolphinState { treasure_pos: None }),
        };
        dolphin.set_can_pick_up_loot(true);
        dolphin
    }

    /// Vanilla `Dolphin.registerGoals`.
    fn register_goals(mob_base: &MobBase) {
        {
            let mut goal_selector = mob_base.goal_selector().lock();
            goal_selector.add_goal(0, BreathAirGoal::new());
            goal_selector.add_goal(0, TryFindLiquidGoal::new(FluidTag::DOLPHIN_TRIES_TO_FIND));
            goal_selector.add_goal(1, DolphinSwimToTreasureGoal::default());
            goal_selector.add_goal(2, DolphinSwimWithPlayerGoal::new(4.0));
            goal_selector.add_goal(4, RandomSwimmingGoal::new(1.0, 10));
            goal_selector.add_goal(4, RandomLookAroundGoal::new());
            goal_selector.add_goal(5, LookAtPlayerGoal::new(6.0));
            goal_selector.add_goal(5, DolphinJumpGoal::new(10));
            goal_selector.add_goal(6, MeleeAttackGoal::new(f64::from(1.2_f32), true));
            goal_selector.add_goal(7, MoveToItemGoal::default());
            goal_selector.add_goal(8, PlayWithItemsGoal);
            goal_selector.add_goal(
                8,
                FollowPlayerRiddenEntityGoal::new(|entity| entity.as_abstract_boat().is_some()),
            );
            goal_selector.add_goal(
                8,
                FollowPlayerRiddenEntityGoal::new(|entity| entity.as_abstract_nautilus().is_some()),
            );
            goal_selector.add_goal(
                9,
                AvoidEntityGoal::with_selector(
                    AVOID_GUARDIAN_DISTANCE,
                    AVOID_GUARDIAN_SPEED,
                    AVOID_GUARDIAN_SPEED,
                    |entity, _| GuardianEntity::is_guardian(entity),
                ),
            );
        }
        mob_base.target_selector().lock().add_goal(
            1,
            HurtByTargetGoal::new()
                .with_ignored_damage_types([
                    GuardianEntity::TYPE_KEY,
                    ElderGuardianEntity::TYPE_KEY,
                ])
                .set_alert_others([]),
        );
    }

    /// Whether the dolphin was fed and wants to lead the way to treasure.
    #[must_use]
    pub fn got_fish(&self) -> bool {
        *self.entity_data.lock().got_fish.get()
    }

    /// Marks whether the dolphin was fed.
    pub fn set_got_fish(&self, got_fish: bool) {
        self.entity_data.lock().got_fish.set(got_fish);
    }

    /// Ticks the dolphin lasts out of water before drying out.
    #[must_use]
    pub fn moistness_level(&self) -> i32 {
        *self.entity_data.lock().moistness_level.get()
    }

    /// Sets the moistness (vanilla `setMoisntessLevel`).
    pub fn set_moistness_level(&self, level: i32) {
        self.entity_data.lock().moistness_level.set(level);
    }

    /// The treasure structure the dolphin leads to.
    #[must_use]
    pub fn treasure_pos(&self) -> Option<BlockPos> {
        self.state.lock().treasure_pos
    }

    /// Vanilla `closeToNextPos`.
    fn close_to_next_pos(&self) -> bool {
        self.mob_base
            .navigation()
            .lock()
            .target_pos()
            .is_some_and(|target| target.closer_to_center_than(self.position(), NEXT_POS_DISTANCE))
    }

    /// The end of vanilla `Dolphin.tick`: wet in water or rain, drying and flopping out of it.
    fn tick_moistness(&self) {
        if self.is_no_ai() {
            self.set_air_supply(self.max_air_supply());
            return;
        }
        if self.is_in_water_or_rain() {
            self.set_moistness_level(TOTAL_MOISTNESS_LEVEL);
            return;
        }
        self.set_moistness_level(self.moistness_level() - 1);
        if self.moistness_level() <= 0
            && let Some(world) = self.level()
        {
            self.hurt(
                &world,
                &DamageSource::environment(&vanilla_damage_types::DRY_OUT),
                DRY_OUT_DAMAGE,
            );
        }
        if self.on_ground() {
            let sideways = || f64::from((rand::random::<f32>() * 2.0 - 1.0) * FLOP_SIDEWAYS_SPEED);
            self.set_velocity(self.velocity() + DVec3::new(sideways(), FLOP_UP_SPEED, sideways()));
            self.base().set_y_rot(rand::random::<f32>() * DEGREE_360);
            self.set_on_ground(false);
            self.mark_velocity_sync();
        }
    }

    /// Vanilla `BABY_DIMENSIONS`.
    fn baby_dimensions(&self) -> EntityDimensions {
        let adult = self.entity_type.dimensions;
        EntityDimensions::new_with_attachments(
            adult.width * BABY_SCALE,
            adult.height * BABY_SCALE,
            BABY_EYE_HEIGHT,
            EntityAttachments::new(&BABY_PASSENGER_ATTACHMENTS, &[], &[], &[]),
        )
    }

    /// Vanilla `Dolphin.mobInteract`'s feeding: a fed baby grows, a fed adult goes looking
    /// for treasure.
    fn feed(&self, player: &Player, hand: InteractionHand) {
        self.play_sound(
            &sound_events::ENTITY_DOLPHIN_EAT,
            EAT_SOUND_VOLUME,
            EAT_SOUND_PITCH,
        );
        if self.can_age_up() {
            Mob::use_player_item(self, player, hand);
            self.age_up(
                AgeableMobBase::get_speed_up_seconds_when_feeding(-self.get_age()),
                true,
            );
        } else {
            self.set_got_fish(true);
            Mob::use_player_item(self, player, hand);
        }
    }
}

impl Entity for DolphinEntity {
    fn base(&self) -> &EntityBase {
        &self.base
    }

    fn entity_type(&self) -> EntityTypeRef {
        self.entity_type
    }

    fn tick(self: Arc<Self>) {
        let entity: SharedEntity = Arc::<Self>::clone(&self);
        self.tick_living_entity(&entity);
        self.tick_moistness();
    }

    /// Vanilla `Dolphin.handleAirSupply` does nothing: dolphins breathe air like players.
    fn base_tick(&self) {
        Mob::base_tick_mob(self);
    }

    fn max_air_supply(&self) -> i32 {
        TOTAL_AIR_SUPPLY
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

    fn synced_data(&self) -> Option<&dyn EntitySyncedData> {
        Some(&self.entity_data)
    }

    fn update_data_before_sync(&self) {
        sync_dirty_mob_effects(&self.living_base, &self.entity_data);
    }

    fn swim_sound(&self) -> SoundEventRef {
        &sound_events::ENTITY_DOLPHIN_SWIM
    }

    fn swim_splash_sound(&self) -> SoundEventRef {
        &sound_events::ENTITY_DOLPHIN_SPLASH
    }

    fn save_additional(&self, nbt: &mut NbtCompound) {
        self.save_mob(nbt);
        self.save_ageable_mob(nbt);
        nbt.insert(GOT_FISH_TAG, self.got_fish());
        nbt.insert(MOISTNESS_TAG, self.moistness_level());
    }

    fn load_additional(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.load_mob(nbt);
        self.load_ageable_mob(nbt);
        self.set_got_fish(nbt.byte_value(GOT_FISH_TAG).is_some_and(|value| value != 0));
        self.set_moistness_level(
            nbt.int_value(MOISTNESS_TAG)
                .unwrap_or(TOTAL_MOISTNESS_LEVEL),
        );
    }
}

impl LivingEntity for DolphinEntity {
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

    /// Vanilla `Dolphin.canDispenserEquipIntoSlot`: dispensers only fill its mouth.
    fn can_dispenser_equip_into_slot(&self, slot: EquipmentSlot) -> bool {
        slot == EquipmentSlot::MainHand && Mob::can_pick_up_loot(self)
    }

    /// Vanilla `Dolphin.increaseAirSupply`: one breath fills the dolphin's lungs.
    fn increase_air_supply(&self, _current_supply: i32) -> i32 {
        self.max_air_supply()
    }

    fn hurt_sound(&self, _source: &DamageSource) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_DOLPHIN_HURT)
    }

    fn death_sound(&self) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_DOLPHIN_DEATH)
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
        self.move_relative(self.get_speed(), input);
        let result = Arc::clone(entity).move_entity(MoverType::SelfMovement, self.velocity());
        self.set_velocity(self.velocity() * WATER_TRAVEL_DRAG);
        if self.target().is_none() {
            self.set_velocity(self.velocity() - DVec3::new(0.0, IDLE_SINK_SPEED, 0.0));
        }
        result
    }

    fn server_ai_step(&self, entity: &SharedEntity) {
        Mob::mob_server_ai_step(self, entity);
    }

    fn ai_step(&self, entity: &SharedEntity) -> Option<MoveResult> {
        let result = Mob::mob_ai_step(self, entity);
        AgeableMob::tick_ageable_mob(self);
        result
    }
}

impl AgeableMob for DolphinEntity {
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

impl Mob for DolphinEntity {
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
        MOVE_CONTROL.tick(self);
    }

    fn tick_look_control(&self) {
        LOOK_CONTROL.tick(self);
    }

    fn ambient_sound(&self) -> Option<SoundEventRef> {
        Some(if self.is_in_water() {
            &sound_events::ENTITY_DOLPHIN_AMBIENT_WATER
        } else {
            &sound_events::ENTITY_DOLPHIN_AMBIENT
        })
    }

    fn ambient_sound_interval(&self) -> i32 {
        WATER_ANIMAL_AMBIENT_SOUND_INTERVAL
    }

    /// Vanilla `AgeableWaterCreature.checkSpawnObstruction`: water does not obstruct.
    fn check_spawn_obstruction(&self, level: &dyn ServerLevelAccessor) -> bool {
        level.is_unobstructed(self)
    }

    fn max_head_x_rot(&self) -> f32 {
        MAX_HEAD_ROT
    }

    fn max_head_y_rot(&self) -> f32 {
        MAX_HEAD_ROT
    }

    fn play_attack_sound(&self) {
        self.play_sound(
            &sound_events::ENTITY_DOLPHIN_ATTACK,
            ATTACK_SOUND_VOLUME,
            ATTACK_SOUND_PITCH,
        );
    }

    /// Vanilla `Dolphin.canAttack`: babies do not fight.
    fn can_attack(&self, target: &dyn LivingEntity) -> bool {
        !AgeableMob::is_baby(self) && self.mob_can_attack(target)
    }

    /// Vanilla `Dolphin.pickUpItem`: an empty-mouthed dolphin takes the whole stack.
    fn pick_up_item(&self, world: &Arc<World>, item_entity: &ItemEntity) {
        if !self.equipment_in_slot(EquipmentSlot::MainHand).is_empty() {
            return;
        }
        let item = item_entity.get_item();
        if !self.can_hold_item(&item) {
            return;
        }
        // TODO(advancements): vanilla `onItemPickup` fires the
        // THROWN_ITEM_PICKED_UP_BY_ENTITY criterion here.
        let count = item.count();
        self.living_base
            .equipment()
            .lock()
            .set(EquipmentSlot::MainHand, item);
        self.set_guaranteed_drop(EquipmentSlot::MainHand);
        world.broadcast_to_nearby(
            ChunkPos::from_entity_pos(item_entity.position()),
            CTakeItemEntity::new(item_entity.id(), self.id(), count),
            None,
        );
        item_entity.set_removed(RemovalReason::Discarded);
    }

    fn mob_interact(&self, player: &Player, hand: InteractionHand) -> InteractionResult {
        let item_stack = player.inventory.lock().get_item_in_hand(hand).clone();
        if !item_stack.is_empty() && item_stack.item().has_tag(&ItemTag::FISHES) {
            self.feed(player, hand);
            return InteractionResult::Success;
        }
        AgeableMob::mob_interact_ageable(self, player, hand)
    }

    fn finalize_spawn(
        &self,
        level: &dyn ServerLevelAccessor,
        difficulty: DifficultyInstance,
        spawn_reason: EntitySpawnReason,
        group_data: Option<SpawnGroupData>,
    ) -> Option<SpawnGroupData> {
        self.set_air_supply(self.max_air_supply());
        self.base().set_x_rot(0.0);
        let group_data = group_data.or(Some(SpawnGroupData::AgeableMob(
            AgeableMobGroupData::with_baby_spawn_chance(BABY_SPAWN_CHANCE),
        )));
        self.finalize_spawn_ageable_mob(level, difficulty, spawn_reason, group_data)
    }
}

impl PathfinderMob for DolphinEntity {}

impl AgeableWaterCreature for DolphinEntity {}
