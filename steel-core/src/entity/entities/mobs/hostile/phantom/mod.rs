//! Vanilla `Phantom`: the flying undead that hunts players who have not slept, circling
//! high above and swooping to bite.

mod goals;
#[cfg(test)]
mod tests;

use std::f32::consts::PI;
use std::sync::{Arc, Weak};

use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::{NbtCompound, NbtTag};
use steel_macros::entity_behavior;
use steel_math::{trig, wrap_degrees};
use steel_protocol::packets::game::SoundSource;
use steel_registry::entity_type::{EntityDimensions, EntityTypeRef};
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_entity_data::PhantomEntityData;
use steel_registry::{sound_events, vanilla_attributes};
use steel_utils::locks::SyncMutex;
use steel_utils::nbt::NbtValueInput as _;
use steel_utils::{BlockPos, BlockStateId, DowncastType, DowncastTypeKey};

use self::goals::{
    PhantomAttackPlayerTargetGoal, PhantomAttackStrategyGoal, PhantomCircleAroundAnchorGoal,
    PhantomSweepAttackGoal,
};
use crate::entity::damage::DamageSource;
use crate::entity::{
    DefaultEntityPush, Enemy, Entity, EntityBase, EntityBaseLoad, EntityPose, EntitySpawnReason,
    EntitySyncedData, LivingEntity, LivingEntityBase, Mob, MobBase, PathfinderMob, SharedEntity,
    SpawnGroupData, SpawnRule, sync_dirty_mob_effects,
};
use crate::physics::MoveResult;
use crate::world::{DifficultyInstance, ServerLevelAccessor, World};

const XP_REWARD: i32 = 5;
const MAX_SIZE: i32 = 64;
/// Each size step makes it this much bigger.
const SIZE_SCALE_PER_STEP: f32 = 0.15;
/// Vanilla `6 + size` attack damage.
const BASE_ATTACK_DAMAGE: f64 = 6.0;
/// A new phantom anchors this far above where it spawned.
const SPAWN_ANCHOR_HEIGHT: i32 = 5;
/// Vanilla `travelFlying(input, 0.2F)`.
const FLYING_SPEED: f32 = 0.2;
/// The move control: starting speed, cruise and slow speeds, and how fast it turns.
const MOVE_START_SPEED: f32 = 0.1;
const MOVE_FAST_SPEED: f32 = 1.8;
const MOVE_SLOW_SPEED: f32 = 0.2;
const MOVE_TURN_DEGREES: f32 = 4.0;
const MOVE_STRAIGHT_DEGREES: f32 = 3.0;
const MOVE_ACCELERATION: f32 = 0.005;
const MOVE_DECELERATION: f32 = 0.025;
const MOVE_DAMPING: f64 = 0.2;
const MOVE_Y_SCALE: f64 = 0.7_f32 as f64;
const MOVE_MIN_HORIZONTAL: f64 = 1.0e-5_f32 as f64;
/// Vanilla `TICKS_PER_FLAP = Mth.ceil(24.166098F)` and `getUniqueFlapTickOffset`.
const TICKS_PER_FLAP: i32 = 25;
const FLAP_OFFSET_PER_ID: i32 = 3;
const TAG_ANCHOR_POS: &str = "anchor_pos";
const TAG_SIZE: &str = "size";

/// Vanilla `Phantom.AttackPhase`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttackPhase {
    /// Circling the anchor.
    Circle,
    /// Diving at the target.
    Swoop,
}

#[derive(Debug)]
struct PhantomState {
    move_target_point: DVec3,
    anchor_point: Option<BlockPos>,
    attack_phase: AttackPhase,
    move_speed: f32,
}

/// Vanilla `Phantom`.
#[entity_behavior(class = "Phantom", spawn_rule)]
pub struct PhantomEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    entity_data: SyncMutex<PhantomEntityData>,
    state: SyncMutex<PhantomState>,
}

// SAFETY: The owner-scoped type key uniquely identifies PhantomEntity.
unsafe impl DowncastType for PhantomEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/phantom");
}

/// Vanilla `Mth.approach`.
fn approach(current: f32, target: f32, step: f32) -> f32 {
    if current < target {
        (current + step).min(target)
    } else {
        (current - step).max(target)
    }
}

/// Vanilla `Mth.approachDegrees`.
fn approach_degrees(current: f32, target: f32, step: f32) -> f32 {
    current + wrap_degrees(target - current).clamp(-step, step)
}

impl PhantomEntity {
    /// Vanilla `Mob::checkMobSpawnRules`.
    pub(crate) const SPAWN_RULE: SpawnRule = |entity_type, level, spawn_reason, pos, _random| {
        <Self as Mob>::check_mob_spawn_rules(entity_type, level, spawn_reason, pos)
    };

    /// Creates a new phantom.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Loads a saved phantom.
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
        mob_base.set_xp_reward(XP_REWARD);
        let mut entity_data = PhantomEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);
        {
            let mut goals = mob_base.goal_selector().lock();
            goals.add_goal(1, PhantomAttackStrategyGoal::new());
            goals.add_goal(2, PhantomSweepAttackGoal::new());
            goals.add_goal(3, PhantomCircleAroundAnchorGoal::new());
        }
        mob_base
            .target_selector()
            .lock()
            .add_goal(1, PhantomAttackPlayerTargetGoal::new());
        Self {
            base,
            entity_type,
            living_base,
            mob_base,
            entity_data: SyncMutex::new(entity_data),
            state: SyncMutex::new(PhantomState {
                move_target_point: DVec3::ZERO,
                anchor_point: None,
                attack_phase: AttackPhase::Circle,
                move_speed: MOVE_START_SPEED,
            }),
        }
    }

    /// Vanilla `getPhantomSize`.
    pub fn phantom_size(&self) -> i32 {
        *self.entity_data.lock().id_size.get()
    }

    /// Vanilla `setPhantomSize`, with `updatePhantomSizeInfo`: a new size, collision box
    /// and bite.
    pub fn set_phantom_size(&self, size: i32) {
        let size = size.clamp(0, MAX_SIZE);
        self.entity_data.lock().id_size.set(size);
        self.refresh_dimensions();
        self.attributes().lock().set_base_value(
            vanilla_attributes::ATTACK_DAMAGE,
            BASE_ATTACK_DAMAGE + f64::from(size),
        );
    }

    /// The block it circles around.
    pub fn anchor_point(&self) -> Option<BlockPos> {
        self.state.lock().anchor_point
    }

    pub(crate) fn set_anchor_point(&self, anchor_point: Option<BlockPos>) {
        self.state.lock().anchor_point = anchor_point;
    }

    /// Where it is flying to.
    pub fn move_target_point(&self) -> DVec3 {
        self.state.lock().move_target_point
    }

    pub(crate) fn set_move_target_point(&self, point: DVec3) {
        self.state.lock().move_target_point = point;
    }

    /// Vanilla `attackPhase`.
    pub fn attack_phase(&self) -> AttackPhase {
        self.state.lock().attack_phase
    }

    pub(crate) fn set_attack_phase(&self, phase: AttackPhase) {
        self.state.lock().attack_phase = phase;
    }

    /// Vanilla `Phantom.PhantomMoveControl.tick`: turns towards the move target a few
    /// degrees a tick, speeding up on a straight line.
    fn tick_phantom_move_control(&self) {
        let (mut yaw, _) = self.rotation();
        if self.horizontal_collision() {
            yaw += 180.0;
            self.set_rotation((yaw, self.rotation().1));
            self.state.lock().move_speed = MOVE_START_SPEED;
        }
        let position = self.position();
        let target = self.move_target_point();
        let mut tdx = target.x - position.x;
        let tdy = target.y - position.y;
        let mut tdz = target.z - position.z;
        let mut sd = (tdx * tdx + tdz * tdz).sqrt();
        if sd.abs() <= MOVE_MIN_HORIZONTAL {
            return;
        }
        let y_relative_scale = 1.0 - (tdy * MOVE_Y_SCALE).abs() / sd;
        tdx *= y_relative_scale;
        tdz *= y_relative_scale;
        sd = (tdx * tdx + tdz * tdz).sqrt();
        let sd2 = (tdx * tdx + tdz * tdz + tdy * tdy).sqrt();
        let prev = yaw;
        let angle = trig::atan2(tdz, tdx) as f32;
        let a = wrap_degrees(yaw + 90.0);
        let b = wrap_degrees(angle * (180.0 / PI));
        yaw = approach_degrees(a, b, MOVE_TURN_DEGREES) - 90.0;
        self.set_y_body_rot(yaw);
        let speed = {
            let mut state = self.state.lock();
            state.move_speed = if wrap_degrees(yaw - prev).abs() < MOVE_STRAIGHT_DEGREES {
                approach(
                    state.move_speed,
                    MOVE_FAST_SPEED,
                    MOVE_ACCELERATION * (MOVE_FAST_SPEED / state.move_speed),
                )
            } else {
                approach(state.move_speed, MOVE_SLOW_SPEED, MOVE_DECELERATION)
            };
            state.move_speed
        };
        let x_rot = (-(trig::atan2(-tdy, sd) * 180.0 / f64::from(PI))) as f32;
        self.set_rotation((yaw, x_rot));
        let move_angle = (yaw + 90.0).to_radians();
        let txd = f64::from(speed * trig::cos(move_angle)) * (tdx / sd2).abs();
        let tzd = f64::from(speed * trig::sin(move_angle)) * (tdz / sd2).abs();
        let tyd = f64::from(speed * trig::sin(x_rot.to_radians())) * (tdy / sd2).abs();
        let movement = self.velocity();
        self.set_velocity(movement + (DVec3::new(txd, tyd, tzd) - movement) * MOVE_DAMPING);
    }
}

impl Enemy for PhantomEntity {}

impl DefaultEntityPush for PhantomEntity {}

impl Entity for PhantomEntity {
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

    /// Vanilla `getDefaultDimensions`: bigger with every size step.
    fn dimensions_for_pose(&self, _pose: EntityPose) -> EntityDimensions {
        let size = self.phantom_size() as f32;
        self.entity_type
            .dimensions
            .scale(1.0 + SIZE_SCALE_PER_STEP * size)
            .scale(LivingEntity::get_scale(self))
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

    /// Vanilla `Phantom.checkFallDamage`: it never takes fall damage.
    fn check_fall_damage(
        self: Arc<Self>,
        _vertical_movement: f64,
        _on_ground: bool,
        _on_state: BlockStateId,
        _pos: BlockPos,
        _world: &Arc<World>,
    ) {
    }

    fn on_climbable(&self) -> bool {
        false
    }

    /// Vanilla `Phantom.isFlapping`: one wing beat every 25 ticks, offset per phantom.
    fn is_flapping(&self) -> bool {
        (self.id() * FLAP_OFFSET_PER_ID + self.tick_count()) % TICKS_PER_FLAP == 0
    }

    fn save_additional(&self, nbt: &mut NbtCompound) {
        self.save_mob(nbt);
        if let Some(anchor) = self.anchor_point() {
            nbt.insert(
                TAG_ANCHOR_POS,
                NbtTag::IntArray(vec![anchor.x(), anchor.y(), anchor.z()]),
            );
        }
        nbt.insert(TAG_SIZE, self.phantom_size());
    }

    fn load_additional(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.load_mob(nbt);
        let anchor = nbt
            .int_array(TAG_ANCHOR_POS)
            .filter(|coords| coords.len() == 3)
            .map(|coords| BlockPos::new(coords[0], coords[1], coords[2]));
        self.set_anchor_point(anchor);
        self.set_phantom_size(nbt.int_value(TAG_SIZE).unwrap_or(0));
    }
}

impl LivingEntity for PhantomEntity {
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
        Some(&sound_events::ENTITY_PHANTOM_HURT)
    }

    fn death_sound(&self) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_PHANTOM_DEATH)
    }

    fn server_ai_step(&self, entity: &SharedEntity) {
        Mob::mob_server_ai_step(self, entity);
    }

    fn ai_step(&self, entity: &SharedEntity) -> Option<MoveResult> {
        Mob::mob_ai_step(self, entity)
    }

    /// Vanilla `Phantom.travel`: flies, never falls.
    fn travel(&self, entity: &SharedEntity, input: DVec3) -> Option<MoveResult> {
        self.travel_flying(entity, input, FLYING_SPEED, FLYING_SPEED, FLYING_SPEED)
    }
}

impl Mob for PhantomEntity {
    fn mob_base(&self) -> &MobBase {
        &self.mob_base
    }

    fn tick_goal_selectors(&self, entity: &SharedEntity) {
        PathfinderMob::tick_pathfinder_goal_selectors(self, entity);
    }

    fn mob_flags(&self) -> i8 {
        *self.entity_data.lock().mob().mob_flags.get()
    }

    fn set_mob_flags(&self, flags: i8) {
        self.entity_data.lock().mob_mut().mob_flags.set(flags);
    }

    fn ambient_sound(&self) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_PHANTOM_AMBIENT)
    }

    fn tick_move_control(&self) {
        self.tick_phantom_move_control();
    }

    /// Vanilla `PhantomLookControl.tick` does nothing.
    fn tick_look_control(&self) {}

    /// Vanilla `PhantomBodyRotationControl.clientTick`: head follows body, body follows
    /// yaw.
    fn tick_body_rotation_control(&self) {
        self.set_y_head_rot(self.y_body_rot());
        self.set_y_body_rot(self.rotation().0);
    }

    /// Vanilla `Phantom.finalizeSpawn`: anchors five blocks up at the smallest size.
    fn finalize_spawn(
        &self,
        level: &dyn ServerLevelAccessor,
        difficulty: DifficultyInstance,
        spawn_reason: EntitySpawnReason,
        group_data: Option<SpawnGroupData>,
    ) -> Option<SpawnGroupData> {
        self.set_anchor_point(Some(self.block_position().above_n(SPAWN_ANCHOR_HEIGHT)));
        self.set_phantom_size(0);
        self.finalize_spawn_mob_base(level, difficulty, spawn_reason, group_data)
    }
}

impl PathfinderMob for PhantomEntity {}
