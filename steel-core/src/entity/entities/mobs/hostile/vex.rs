//! Vanilla `Vex`: the evoker's summoned spirits. They fly through walls, charge at their
//! owner's target and waste away once their time is up.

use std::sync::{Arc, Weak};

use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::{NbtCompound, NbtTag};
use steel_macros::entity_behavior;
use steel_protocol::packets::game::SoundSource;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::entity_type::{EntityDimensions, EntityTypeRef};
use steel_registry::item_stack::ItemStack;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_entity_data::VexEntityData;
use steel_registry::{sound_events, vanilla_damage_types, vanilla_items};
use steel_utils::locks::SyncMutex;
use steel_utils::nbt::NbtValueInput as _;
use steel_utils::{BlockPos, DowncastType, DowncastTypeKey};

use crate::entity::ai::control::MoveControlOperation;
use crate::entity::ai::goal::{
    CopyOwnerTargetGoal, FloatGoal, Goal, GoalControls, HurtByTargetGoal, LookAtPlayerGoal,
    NearestAttackableTargetGoal, reduced_tick_delay,
};
use crate::entity::damage::DamageSource;
use crate::entity::{
    DefaultEntityPush, Entity, EntityBase, EntityBaseLoad, EntityPose, EntityReference,
    EntitySpawnReason, EntitySyncedData, LivingEntity, LivingEntityBase, Mob, MobBase, Monster,
    OwnableEntity, PathfinderMob, SharedEntity, SpawnGroupData, SpawnRule, sync_dirty_mob_effects,
};
use crate::inventory::equipment::EquipmentSlot;
use crate::physics::MoveResult;
use crate::world::{DifficultyInstance, LevelReader, ServerLevelAccessor, World};

/// Vanilla `xpReward = 3`.
const XP_REWARD: i32 = 3;
/// Vanilla `FLAG_IS_CHARGING`.
const FLAG_IS_CHARGING: i8 = 1;
/// Vanilla `tick`: a vex past its life takes a point of starvation every second.
const STARVE_INTERVAL: i32 = 20;
const STARVE_DAMAGE: f32 = 1.0;
/// Vanilla `getLightLevelDependentMagicValue`: vexes glow.
const MAGIC_VALUE: f32 = 1.0;
/// Vanilla charge and roam goals: `nextInt(reducedTickDelay(7)) == 0`.
const MOVE_CHECK_DELAY: i32 = 7;
/// Vanilla `VexChargeAttackGoal`: charge only from more than 2 blocks, re-aim within 3.
const MIN_CHARGE_DISTANCE_SQR: f64 = 4.0;
const REAIM_DISTANCE_SQR: f64 = 9.0;
const CHARGE_SPEED: f64 = 1.0;
/// Vanilla `VexRandomMoveGoal`: three tries in a 15 x 11 x 15 box around its origin.
const ROAM_ATTEMPTS: usize = 3;
const ROAM_HORIZONTAL_SPREAD: i32 = 15;
const ROAM_HORIZONTAL_OFFSET: i32 = 7;
const ROAM_VERTICAL_SPREAD: i32 = 11;
const ROAM_VERTICAL_OFFSET: i32 = 5;
const ROAM_SPEED: f64 = 0.25;
const ROAM_LOOK_Y_ROT: f32 = 180.0;
const ROAM_LOOK_X_ROT: f32 = 20.0;
/// Vanilla `VexMoveControl`: `speedModifier * 0.05`, halving speed on arrival.
const MOVE_ACCELERATION: f64 = 0.05;
const ARRIVAL_DAMPING: f64 = 0.5;
const LOOK_AT_PLAYER_DISTANCE: f64 = 3.0;
const LOOK_AT_PLAYER_PROBABILITY: f32 = 1.0;
const LOOK_AT_MOB_DISTANCE: f64 = 8.0;
const LOOK_AT_MOB_PROBABILITY: f32 = 0.02;
/// Vanilla `setDropChance(MAINHAND, 0.0F)`.
const SWORD_DROP_CHANCE: f32 = 0.0;

const TAG_BOUND_POS: &str = "bound_pos";
const TAG_LIFE_TICKS: &str = "life_ticks";
const TAG_OWNER: &str = "owner";

#[derive(Debug, Default)]
struct VexState {
    owner: Option<EntityReference>,
    bound_origin: Option<BlockPos>,
    /// Vanilla `hasLimitedLife` and `limitedLifeTicks`.
    limited_life_ticks: Option<i32>,
}

/// Vanilla `Vex`.
#[entity_behavior(class = "Vex", spawn_rule)]
pub struct VexEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    entity_data: SyncMutex<VexEntityData>,
    state: SyncMutex<VexState>,
}

// SAFETY: The owner-scoped type key uniquely identifies VexEntity.
unsafe impl DowncastType for VexEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/vex");
}

impl VexEntity {
    pub(crate) const SPAWN_RULE: SpawnRule = <Self as Monster>::check_monster_spawn_rules;

    /// Creates a new vex.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Loads a saved vex.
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
        let mut entity_data = VexEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);
        {
            let mut goals = mob_base.goal_selector().lock();
            goals.add_goal(0, FloatGoal::new(&mob_base));
            goals.add_goal(4, VexChargeAttackGoal);
            goals.add_goal(8, VexRandomMoveGoal);
            goals.add_goal(
                9,
                LookAtPlayerGoal::new_with_probability(
                    LOOK_AT_PLAYER_DISTANCE,
                    LOOK_AT_PLAYER_PROBABILITY,
                ),
            );
            goals.add_goal(
                10,
                LookAtPlayerGoal::new_for_living_entities(
                    LOOK_AT_MOB_DISTANCE,
                    LOOK_AT_MOB_PROBABILITY,
                    |living, _| living.as_mob().is_some(),
                ),
            );
        }
        {
            let mut targets = mob_base.target_selector().lock();
            targets.add_goal(
                1,
                HurtByTargetGoal::new()
                    .with_ignored_raiders()
                    .set_alert_others([]),
            );
            targets.add_goal(2, CopyOwnerTargetGoal::new());
            targets.add_goal(
                3,
                NearestAttackableTargetGoal::new_for_players(true, |_, _| true),
            );
        }
        let vex = Self {
            base,
            entity_type,
            living_base,
            mob_base,
            entity_data: SyncMutex::new(entity_data),
            state: SyncMutex::new(VexState::default()),
        };
        vex.set_xp_reward(XP_REWARD);
        vex
    }

    /// Vanilla `isCharging`.
    #[must_use]
    pub fn is_charging(&self) -> bool {
        *self.entity_data.lock().flags.get() & FLAG_IS_CHARGING != 0
    }

    /// Vanilla `setIsCharging`.
    pub fn set_is_charging(&self, charging: bool) {
        let mut data = self.entity_data.lock();
        let flags = *data.flags.get();
        let flags = if charging {
            flags | FLAG_IS_CHARGING
        } else {
            flags & !FLAG_IS_CHARGING
        };
        data.flags.set(flags);
    }

    /// Vanilla `setOwner`.
    pub fn set_owner(&self, owner: &SharedEntity) {
        self.state.lock().owner = Some(EntityReference::from_entity(owner));
    }

    /// Vanilla `getBoundOrigin`.
    #[must_use]
    pub fn bound_origin(&self) -> Option<BlockPos> {
        self.state.lock().bound_origin
    }

    /// Vanilla `setBoundOrigin`.
    pub fn set_bound_origin(&self, bound_origin: Option<BlockPos>) {
        self.state.lock().bound_origin = bound_origin;
    }

    /// Vanilla `setLimitedLife`.
    pub fn set_limited_life(&self, life_ticks: i32) {
        self.state.lock().limited_life_ticks = Some(life_ticks);
    }

    /// Vanilla `limitedLifeTicks`, while the vex has a limited life.
    #[must_use]
    pub fn limited_life_ticks(&self) -> Option<i32> {
        self.state.lock().limited_life_ticks
    }

    /// The limited-life part of vanilla `tick`: past its life, it starves.
    fn tick_limited_life(&self) {
        let starve = {
            let mut state = self.state.lock();
            match state.limited_life_ticks.as_mut() {
                Some(ticks) => {
                    *ticks -= 1;
                    if *ticks <= 0 {
                        *ticks = STARVE_INTERVAL;
                        true
                    } else {
                        false
                    }
                }
                None => false,
            }
        };
        if starve && let Some(world) = self.level() {
            let _ = self.hurt(
                &world,
                &DamageSource::environment(&vanilla_damage_types::STARVE),
                STARVE_DAMAGE,
            );
        }
    }

    /// Vanilla `VexMoveControl.tick`: flies straight at the wanted spot, facing its target
    /// or its heading.
    fn tick_vex_move_control(&self) {
        let (operation, wanted, speed) = {
            let controls = self.mob_base.controls().lock();
            (
                controls.move_control.operation(),
                controls.move_control.wanted_position(),
                controls.move_control.speed_modifier(),
            )
        };
        if operation != MoveControlOperation::MoveTo {
            return;
        }
        let position = self.position();
        let delta = wanted - position;
        let length = delta.length();
        let bounding_box = self.bounding_box();
        let size = (bounding_box.max_x() - bounding_box.min_x() + bounding_box.max_y()
            - bounding_box.min_y()
            + bounding_box.max_z()
            - bounding_box.min_z())
            / 3.0;
        if length < size {
            self.mob_base.controls().lock().move_control.set_wait();
            self.set_velocity(self.velocity() * ARRIVAL_DAMPING);
            return;
        }
        self.set_velocity(self.velocity() + delta * (speed * MOVE_ACCELERATION / length));
        let facing = match self.target() {
            None => self.velocity(),
            Some(target) => target.position() - position,
        };
        let yaw = -(facing.x.atan2(facing.z) as f32).to_degrees();
        self.set_rotation((yaw, self.rotation().1));
        self.set_y_body_rot(yaw);
    }

    fn has_wanted(&self) -> bool {
        self.mob_base.controls().lock().move_control.operation() == MoveControlOperation::MoveTo
    }

    fn set_wanted(&self, position: DVec3, speed: f64) {
        self.mob_base
            .controls()
            .lock()
            .move_control
            .set_wanted_position(position, speed);
    }
}

fn vex_of(mob: &dyn PathfinderMob) -> Option<&VexEntity> {
    use steel_utils::Downcast as _;
    mob.downcast_ref::<VexEntity>()
}

fn live_target(mob: &dyn PathfinderMob) -> Option<SharedEntity> {
    mob.target().filter(|target| {
        target
            .as_living_entity()
            .is_some_and(LivingEntity::is_alive)
    })
}

fn eye_position(entity: &SharedEntity) -> DVec3 {
    let position = entity.position();
    DVec3::new(position.x, entity.get_eye_y(), position.z)
}

/// Vanilla `Vex.VexChargeAttackGoal`: a dash at the target's eyes.
struct VexChargeAttackGoal;

impl Goal for VexChargeAttackGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::MOVE
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        let (Some(vex), Some(target)) = (vex_of(mob), live_target(mob)) else {
            return false;
        };
        !vex.has_wanted()
            && rand::random_range(0..reduced_tick_delay(MOVE_CHECK_DELAY)) == 0
            && mob.position().distance_squared(target.position()) > MIN_CHARGE_DISTANCE_SQR
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        vex_of(mob).is_some_and(|vex| vex.has_wanted() && vex.is_charging())
            && live_target(mob).is_some()
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        let Some(vex) = vex_of(mob) else {
            return;
        };
        if let Some(target) = mob.target() {
            vex.set_wanted(eye_position(&target), CHARGE_SPEED);
        }
        vex.set_is_charging(true);
        mob.play_sound(&sound_events::ENTITY_VEX_CHARGE, 1.0, 1.0);
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        if let Some(vex) = vex_of(mob) {
            vex.set_is_charging(false);
        }
    }

    fn requires_update_every_tick(&self) -> bool {
        true
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, entity: &SharedEntity) {
        let (Some(vex), Some(target), Some(world)) = (vex_of(mob), mob.target(), mob.level())
        else {
            return;
        };
        if mob.bounding_box().intersects(target.bounding_box()) {
            let _ = mob.do_hurt_target(entity, &world, &target);
            vex.set_is_charging(false);
        } else if mob.position().distance_squared(target.position()) < REAIM_DISTANCE_SQR {
            vex.set_wanted(eye_position(&target), CHARGE_SPEED);
        }
    }
}

/// Vanilla `Vex.VexRandomMoveGoal`: drifts to an open spot near its origin.
struct VexRandomMoveGoal;

impl Goal for VexRandomMoveGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::MOVE
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        vex_of(mob).is_some_and(|vex| !vex.has_wanted())
            && rand::random_range(0..reduced_tick_delay(MOVE_CHECK_DELAY)) == 0
    }

    fn can_continue_to_use(&mut self, _mob: &dyn PathfinderMob) -> bool {
        false
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, _entity: &SharedEntity) {
        let (Some(vex), Some(world)) = (vex_of(mob), mob.level()) else {
            return;
        };
        let origin = vex.bound_origin().unwrap_or_else(|| mob.block_position());
        for _ in 0..ROAM_ATTEMPTS {
            let test = origin.offset(
                rand::random_range(0..ROAM_HORIZONTAL_SPREAD) - ROAM_HORIZONTAL_OFFSET,
                rand::random_range(0..ROAM_VERTICAL_SPREAD) - ROAM_VERTICAL_OFFSET,
                rand::random_range(0..ROAM_HORIZONTAL_SPREAD) - ROAM_HORIZONTAL_OFFSET,
            );
            if world.get_block_state(test).is_air() {
                let center = test.get_center();
                vex.set_wanted(center, ROAM_SPEED);
                if mob.target().is_none() {
                    mob.mob_base().controls().lock().look_control.set_look_at(
                        center,
                        ROAM_LOOK_Y_ROT,
                        ROAM_LOOK_X_ROT,
                    );
                }
                break;
            }
        }
    }
}

impl OwnableEntity for VexEntity {
    fn owner_reference(&self) -> Option<EntityReference> {
        self.state.lock().owner.clone()
    }
}

impl DefaultEntityPush for VexEntity {}

impl Entity for VexEntity {
    fn as_default_entity_push(&self) -> Option<&dyn DefaultEntityPush> {
        Some(self)
    }

    fn base(&self) -> &EntityBase {
        &self.base
    }

    fn entity_type(&self) -> EntityTypeRef {
        self.entity_type
    }

    /// Vanilla `Vex.tick`: it ticks through walls, then floats, and starves past its life.
    fn tick(self: Arc<Self>) {
        self.set_no_physics(true);
        let entity: SharedEntity = Arc::clone(&self) as SharedEntity;
        self.tick_living_entity(&entity);
        self.set_no_physics(false);
        self.set_no_gravity(true);
        self.tick_limited_life();
    }

    fn base_tick(&self) {
        Mob::base_tick_mob(self);
    }

    /// Vanilla `isAffectedByBlocks`.
    fn is_affected_by_blocks(&self) -> bool {
        !self.is_removed()
    }

    fn dimensions_for_pose(&self, _pose: EntityPose) -> EntityDimensions {
        self.entity_type
            .dimensions
            .scale(LivingEntity::get_scale(self))
    }

    fn synced_data(&self) -> Option<&dyn EntitySyncedData> {
        Some(&self.entity_data)
    }

    fn update_data_before_sync(&self) {
        sync_dirty_mob_effects(&self.living_base, &self.entity_data);
    }

    fn sound_source(&self) -> SoundSource {
        Monster::sound_source_monster(self)
    }

    fn get_light_level_dependent_magic_value(&self) -> f32 {
        MAGIC_VALUE
    }

    fn save_additional(&self, nbt: &mut NbtCompound) {
        self.save_mob(nbt);
        let state = self.state.lock();
        if let Some(pos) = state.bound_origin {
            nbt.insert(
                TAG_BOUND_POS,
                NbtTag::IntArray(vec![pos.x(), pos.y(), pos.z()]),
            );
        }
        if let Some(ticks) = state.limited_life_ticks {
            nbt.insert(TAG_LIFE_TICKS, ticks);
        }
        if let Some(owner) = &state.owner {
            owner.store(nbt, TAG_OWNER);
        }
    }

    fn load_additional(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.load_mob(nbt);
        let mut state = self.state.lock();
        state.bound_origin = nbt
            .int_array(TAG_BOUND_POS)
            .filter(|coords| coords.len() == 3)
            .map(|coords| BlockPos::new(coords[0], coords[1], coords[2]));
        state.limited_life_ticks = nbt.int_value(TAG_LIFE_TICKS);
        state.owner = EntityReference::read(&nbt, TAG_OWNER);
    }
}

impl LivingEntity for VexEntity {
    fn living_base(&self) -> &LivingEntityBase {
        &self.living_base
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
        Some(&sound_events::ENTITY_VEX_HURT)
    }

    fn death_sound(&self) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_VEX_DEATH)
    }

    fn should_drop_experience(&self) -> bool {
        Monster::should_drop_experience_monster(self)
    }

    fn should_drop_loot(&self, world: &World) -> bool {
        Monster::should_drop_loot_monster(self, world)
    }

    fn server_ai_step(&self, entity: &SharedEntity) {
        Mob::mob_server_ai_step(self, entity);
    }

    fn ai_step(&self, entity: &SharedEntity) -> Option<MoveResult> {
        Monster::monster_ai_step(self, entity)
    }
}

impl Mob for VexEntity {
    fn mob_base(&self) -> &MobBase {
        &self.mob_base
    }

    fn tick_goal_selectors(&self, entity: &SharedEntity) {
        PathfinderMob::tick_pathfinder_goal_selectors(self, entity);
    }

    fn tick_path_navigation(&self) {
        PathfinderMob::tick_pathfinder_path_navigation(self);
    }

    fn tick_move_control(&self) {
        self.tick_vex_move_control();
    }

    fn mob_flags(&self) -> i8 {
        *self.entity_data.lock().mob().mob_flags.get()
    }

    fn set_mob_flags(&self, flags: i8) {
        self.entity_data.lock().mob_mut().mob_flags.set(flags);
    }

    fn ambient_sound(&self) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_VEX_AMBIENT)
    }

    /// Vanilla `Vex.finalizeSpawn`: an iron sword it never drops.
    fn finalize_spawn(
        &self,
        level: &dyn ServerLevelAccessor,
        difficulty: DifficultyInstance,
        spawn_reason: EntitySpawnReason,
        group_data: Option<SpawnGroupData>,
    ) -> Option<SpawnGroupData> {
        self.populate_default_equipment_slots(difficulty);
        self.populate_default_equipment_enchantments(difficulty);
        self.finalize_spawn_mob_base(level, difficulty, spawn_reason, group_data)
    }

    fn populate_default_equipment_slots(&self, _difficulty: DifficultyInstance) {
        self.living_base.equipment().lock().set(
            EquipmentSlot::MainHand,
            ItemStack::new(&vanilla_items::IRON_SWORD),
        );
        self.set_equipment_drop_chance(EquipmentSlot::MainHand, SWORD_DROP_CHANCE);
    }
}

impl Monster for VexEntity {}

impl PathfinderMob for VexEntity {
    fn get_walk_target_value_in(&self, pos: BlockPos, level: &dyn LevelReader) -> f32 {
        Monster::get_walk_target_value_monster(self, pos, level)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use glam::DVec3;
    use steel_registry::{init_vanilla_registry, vanilla_entities};
    use steel_utils::ChunkPos;
    use steel_utils::types::Difficulty;

    use super::VexEntity;
    use crate::behavior::init_behaviors;
    use crate::entity::{Entity, LivingEntity, init_entities, next_entity_id};
    use crate::test_support::{fresh_test_world, insert_ready_full_chunk};

    #[test]
    fn a_vex_past_its_life_starves() {
        init_vanilla_registry();
        init_behaviors();
        init_entities();
        let fixture = fresh_test_world("vex_starves");
        let world = &fixture.world;
        insert_ready_full_chunk(world, ChunkPos::new(0, 0));
        world.set_difficulty(Difficulty::Normal);
        let vex = Arc::new(VexEntity::new(
            &vanilla_entities::VEX,
            next_entity_id(),
            DVec3::new(8.5, 70.0, 8.5),
            Arc::downgrade(world),
        ));
        world
            .try_add_entity(Arc::<VexEntity>::clone(&vex))
            .expect("the vex attaches");
        vex.set_limited_life(2);
        let health = vex.get_health();
        vex.tick_limited_life();
        assert!((vex.get_health() - health).abs() < f32::EPSILON);
        vex.tick_limited_life();
        assert!(vex.get_health() < health, "out of time, it starves");
        assert_eq!(vex.limited_life_ticks(), Some(20));
    }

    #[test]
    fn charging_is_a_synced_flag() {
        init_vanilla_registry();
        let fixture = fresh_test_world("vex_charging");
        let vex = VexEntity::new(
            &vanilla_entities::VEX,
            next_entity_id(),
            DVec3::ZERO,
            Arc::downgrade(&fixture.world),
        );
        assert!(!vex.is_charging());
        vex.set_is_charging(true);
        assert!(vex.is_charging());
        vex.set_is_charging(false);
        assert!(!vex.is_charging());
        assert!(!vex.is_removed());
    }
}
