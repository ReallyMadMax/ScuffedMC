//! Vanilla `Shulker`: a box-shelled End mob that clings to block faces, peeks out and
//! fires homing bullets.

mod goals;

use std::f32::consts::PI;
use std::iter;
use std::sync::{Arc, Weak};

use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_macros::entity_behavior;
use steel_math::trig;
use steel_protocol::packets::game::SoundSource;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::data_components::vanilla_components::SHULKER_COLOR;
use steel_registry::entity_type::{EntityDimensions, EntityTypeRef};
use steel_registry::item_stack::ItemStack;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_block_tags::BlockTag;
use steel_registry::vanilla_damage_type_tags::DamageTypeTag;
use steel_registry::vanilla_entity_data::ShulkerEntityData;
use steel_registry::{
    DyeColor, REGISTRY, TaggedRegistryExt as _, level_events, sound_events, vanilla_attributes,
    vanilla_blocks, vanilla_entities, vanilla_game_events,
};
use steel_utils::locks::SyncMutex;
use steel_utils::nbt::NbtValueInput as _;
use steel_utils::{
    BlockPos, BlockStateId, Direction, Downcast as _, DowncastType, DowncastTypeKey, Identifier,
    WorldAabb,
};

#[cfg(test)]
use goals::ATTACK_INTERVAL;
pub(crate) use goals::ShulkerAttackGoal;
use goals::{ShulkerNearestAttackGoal, ShulkerPeekGoal};

use crate::entity::ai::control::{DEFAULT_LOOK_Y_MAX_ROT_SPEED, rotate_towards};
use crate::entity::ai::goal::{HurtByTargetGoal, LookAtPlayerGoal, RandomLookAroundGoal};
use crate::entity::attribute::{AttributeModifier, AttributeModifierOperation};
use crate::entity::damage::DamageSource;
use crate::entity::{
    Enemy, Entity, EntityBase, EntityBaseLoad, EntityEventSource as _, EntityMoveError,
    EntityMovementEmission, EntityPose, EntitySpawnReason, EntitySyncedData, LivingEntity,
    LivingEntityBase, Mob, MobBase, PathfinderMob, SharedEntity, SpawnGroupData, SpawnRule,
    dismount_vehicle, next_entity_id, sync_dirty_mob_effects,
};
use crate::physics::{MoveResult, MoverType, WorldCollisionProvider};
use crate::world::game_event::GameEventContext;
use crate::world::{DifficultyInstance, LevelReader as _, ServerLevelAccessor, World};

const XP_REWARD: i32 = 5;
/// Vanilla `COVERED_ARMOR_MODIFIER_ID`.
const COVERED_ARMOR_MODIFIER_ID: Identifier = Identifier::vanilla_static("covered");
/// Vanilla `COVERED_ARMOR_MODIFIER`: a closed shell adds twenty armor.
const COVERED_ARMOR: f64 = 20.0;
/// Vanilla `NO_COLOR`.
const NO_COLOR: i8 = 16;
/// Vanilla `MAX_TELEPORT_DISTANCE`.
const MAX_TELEPORT_DISTANCE: i32 = 8;
/// Vanilla `teleportSomewhere`: five tries.
const TELEPORT_ATTEMPTS: i32 = 5;
/// Vanilla `OTHER_SHULKER_SCAN_RADIUS`.
const OTHER_SHULKER_SCAN_RADIUS: f64 = 8.0;
/// Vanilla `OTHER_SHULKER_LIMIT`.
const OTHER_SHULKER_LIMIT: f32 = 5.0;
/// Vanilla `PEEK_PER_TICK`.
const PEEK_PER_TICK: f32 = 0.05;
/// Vanilla `getRawPeekAmount() * 0.01F`.
const RAW_PEEK_SCALE: f32 = 0.01;
/// Vanilla `MAX_SCALE`.
const MAX_SCALE: f32 = 3.0;
/// Vanilla look control's `180.0F / (float)Math.PI` radian conversion.
const DEGREES_PER_HALF_TURN: f64 = 180.0;
/// Vanilla `Entity.refreshDimensions`: only boxes this small get nudged free.
const FUDGE_SMALL_DIMENSION_LIMIT: f32 = 4.0;
/// Vanilla `getMaxHeadXRot`/`getMaxHeadYRot`.
const MAX_HEAD_ROT: f32 = 180.0;
/// Vanilla `hurtServer`: below half health...
const LOW_HEALTH_FRACTION: f32 = 0.5;
/// ...it teleports one hit in four.
const LOW_HEALTH_TELEPORT_CHANCE: i32 = 4;
/// Vanilla `canStayAt` and `teleportSomewhere` shrink their test boxes by this.
const BOX_EPSILON: f64 = 1.0E-6;
/// Vanilla look control: deltas under this leave the head alone.
const LOOK_EPSILON: f32 = 1.0E-5;
/// Vanilla `AbstractGolem.getAmbientSoundInterval`.
const AMBIENT_SOUND_INTERVAL: i32 = 120;
/// Vanilla `registerGoals`.
const LOOK_AT_PLAYER_DISTANCE: f64 = 8.0;
const LOOK_AT_PLAYER_PROBABILITY: f32 = 0.02;
const LOOK_AT_PLAYER_PRIORITY: i32 = 1;
const ATTACK_PRIORITY: i32 = 4;
const PEEK_PRIORITY: i32 = 7;
const RANDOM_LOOK_PRIORITY: i32 = 8;
const HURT_BY_PRIORITY: i32 = 1;
const NEAREST_PLAYER_PRIORITY: i32 = 2;

/// Vanilla `getPhysicalPeek`: how far the lid physically rises for a peek amount.
fn physical_peek(amount: f32) -> f32 {
    0.5 - trig::sin((0.5 + amount) * PI) * 0.5
}

/// Vanilla `Shulker.getProgressAabb`.
#[must_use]
pub fn progress_aabb(
    size: f32,
    direction: Direction,
    progress_to: f32,
    position: DVec3,
) -> WorldAabb {
    progress_delta_aabb(size, direction, -1.0, progress_to, position)
}

/// Vanilla `Shulker.getProgressDeltaAabb`: the space the lid sweeps between two peeks.
#[must_use]
pub fn progress_delta_aabb(
    size: f32,
    direction: Direction,
    progress_from: f32,
    progress_to: f32,
    position: DVec3,
) -> WorldAabb {
    let size = f64::from(size);
    let half = size * 0.5;
    let base = WorldAabb::new(-half, 0.0, -half, half, size, half);
    let max_movement = f64::from(progress_from.max(progress_to));
    let min_movement = f64::from(progress_from.min(progress_to));
    let step = direction.offset_vec().as_dvec3();
    base.expand_towards(step * max_movement * size)
        .contract(-step * (1.0 + min_movement) * size)
        .translate(position)
}

/// Vanilla `BlockUtil.packDifferenceInPosition(from, to, 8, 8, 8)` for level event 2016.
fn pack_teleport_difference(from: BlockPos, to: BlockPos) -> i32 {
    let radius = MAX_TELEPORT_DISTANCE;
    let pack = |difference: i32| (difference + radius) & 0xFF;
    (pack(to.x() - from.x()) << 16) | (pack(to.y() - from.y()) << 8) | pack(to.z() - from.z())
}

/// Vanilla `Level.noCollision(entity, box)`.
fn no_collision(world: &Arc<World>, entity: &dyn Entity, aabb: WorldAabb) -> bool {
    !WorldCollisionProvider::for_entity(world, entity).has_entity_context_collision(
        aabb,
        entity.position().y,
        entity.is_descending(),
    )
}

/// The lid's state on this side: vanilla `currentPeekAmount` and `currentPeekAmountO`.
#[derive(Clone, Copy, Default)]
struct PeekState {
    current: f32,
    old: f32,
}

/// A shulker.
#[entity_behavior(class = "Shulker", spawn_rule)]
pub struct ShulkerEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    entity_data: SyncMutex<ShulkerEntityData>,
    peek: SyncMutex<PeekState>,
}

// SAFETY: The owner-scoped type key uniquely identifies ShulkerEntity.
unsafe impl DowncastType for ShulkerEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/shulker");
}

impl ShulkerEntity {
    pub(crate) const SPAWN_RULE: SpawnRule = |entity_type, level, spawn_reason, pos, _random| {
        <Self as Mob>::check_mob_spawn_rules(entity_type, level, spawn_reason, pos)
    };

    /// Creates a new shulker, snapped to the centre of its block.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, Self::snap(position), entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Loads a saved shulker.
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
        let mut entity_data = ShulkerEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);
        {
            let mut goals = mob_base.goal_selector().lock();
            goals.add_goal(
                LOOK_AT_PLAYER_PRIORITY,
                LookAtPlayerGoal::new_with_probability_and_horizontal(
                    LOOK_AT_PLAYER_DISTANCE,
                    LOOK_AT_PLAYER_PROBABILITY,
                    true,
                ),
            );
            goals.add_goal(ATTACK_PRIORITY, ShulkerAttackGoal::new());
            goals.add_goal(PEEK_PRIORITY, ShulkerPeekGoal::new());
            goals.add_goal(RANDOM_LOOK_PRIORITY, RandomLookAroundGoal::new());
        }
        {
            let mut targets = mob_base.target_selector().lock();
            targets.add_goal(
                HURT_BY_PRIORITY,
                HurtByTargetGoal::new().set_alert_others(iter::empty()),
            );
            targets.add_goal(NEAREST_PLAYER_PRIORITY, ShulkerNearestAttackGoal::new());
            // TODO(teams): vanilla `ShulkerDefenseAttackGoal` (priority 3) only runs for
            // shulkers on a scoreboard team, which Steel's entities cannot join yet.
        }
        Self {
            base,
            entity_type,
            living_base,
            mob_base,
            entity_data: SyncMutex::new(entity_data),
            peek: SyncMutex::new(PeekState::default()),
        }
    }

    /// Vanilla `setPos`: a free shulker sits in the middle of its block.
    fn snap(position: DVec3) -> DVec3 {
        DVec3::new(
            position.x.floor() + 0.5,
            (position.y + 0.5).floor(),
            position.z.floor() + 0.5,
        )
    }

    /// Vanilla `getAttachFace`.
    #[must_use]
    pub fn attach_face(&self) -> Direction {
        *self.entity_data.lock().attach_face.get()
    }

    /// Vanilla `setAttachFace`, plus the box rebuild its synced-data callback does.
    pub fn set_attach_face(&self, face: Direction) {
        self.entity_data.lock().attach_face.set(face);
        self.reapply_box();
    }

    /// Vanilla `getRawPeekAmount`: 0 (closed) to 100 (open).
    #[must_use]
    pub fn raw_peek_amount(&self) -> i32 {
        i32::from(*self.entity_data.lock().peek.get())
    }

    /// Vanilla `isClosed`.
    #[must_use]
    pub fn is_closed(&self) -> bool {
        self.raw_peek_amount() == 0
    }

    /// Vanilla `setRawPeekAmount`: closing adds the shell's armor.
    pub fn set_raw_peek_amount(&self, amount: i32) {
        {
            let mut attributes = self.attributes().lock();
            attributes.remove_modifier(vanilla_attributes::ARMOR, &COVERED_ARMOR_MODIFIER_ID);
            if amount == 0 {
                attributes.add_modifier(
                    vanilla_attributes::ARMOR,
                    AttributeModifier {
                        id: COVERED_ARMOR_MODIFIER_ID,
                        amount: COVERED_ARMOR,
                        operation: AttributeModifierOperation::AddValue,
                    },
                    true,
                );
            }
        }
        if amount == 0 {
            self.play_sound(&sound_events::ENTITY_SHULKER_CLOSE, 1.0, 1.0);
            self.game_event(&vanilla_game_events::CONTAINER_CLOSE);
        } else {
            self.play_sound(&sound_events::ENTITY_SHULKER_OPEN, 1.0, 1.0);
            self.game_event(&vanilla_game_events::CONTAINER_OPEN);
        }
        self.entity_data.lock().peek.set(amount as i8);
    }

    /// Vanilla `getColor`.
    #[must_use]
    pub fn color(&self) -> Option<DyeColor> {
        let color = *self.entity_data.lock().color.get();
        (color != NO_COLOR && color <= 15).then(|| DyeColor::by_id(i32::from(color)))
    }

    /// Vanilla `setVariant`.
    pub fn set_color(&self, color: Option<DyeColor>) {
        let raw = color.map_or(NO_COLOR, |color| color.id() as i8);
        self.entity_data.lock().color.set(raw);
    }

    /// Vanilla `reapplyPosition`'s box rebuild.
    fn reapply_box(&self) {
        self.base()
            .set_bounding_box(self.make_bounding_box_at(self.position()));
    }

    /// Vanilla `updatePeekAmount`: eases the lid toward the synced peek, reporting a change.
    #[expect(
        clippy::float_cmp,
        reason = "vanilla compares the peek amounts exactly"
    )]
    fn update_peek_amount(&self) -> bool {
        let target = self.raw_peek_amount() as f32 * RAW_PEEK_SCALE;
        let mut peek = self.peek.lock();
        peek.old = peek.current;
        if peek.current == target {
            return false;
        }
        peek.current = if peek.current > target {
            (peek.current - PEEK_PER_TICK).clamp(target, 1.0)
        } else {
            (peek.current + PEEK_PER_TICK).clamp(0.0, target)
        };
        true
    }

    /// Vanilla `onPeekAmountChange`: resizes, then shoves what the lid sweeps over.
    fn on_peek_amount_change(&self) {
        self.reapply_box();
        self.refresh_dimensions();
        let Some(world) = self.level() else {
            return;
        };
        let peek = *self.peek.lock();
        let physical = physical_peek(peek.current);
        let physical_old = physical_peek(peek.old);
        let direction = self.attach_face().opposite();
        let scale = LivingEntity::get_scale(self);
        let push = (physical - physical_old) * scale;
        if push <= 0.0 {
            return;
        }
        let swept = progress_delta_aabb(scale, direction, physical_old, physical, self.position());
        let delta = direction.offset_vec().as_dvec3() * f64::from(push);
        for entity in world.get_entities_in_aabb(&swept) {
            if entity.id() == self.id()
                || entity.is_spectator()
                || entity.is_passenger_of_same_vehicle(self)
                || entity.downcast_ref::<Self>().is_some()
                || entity.no_physics()
            {
                continue;
            }
            let _ = entity.move_entity(MoverType::Shulker, delta);
        }
    }

    /// Vanilla `findAttachableSurface`.
    fn find_attachable_surface(&self, world: &Arc<World>, target: BlockPos) -> Option<Direction> {
        Direction::ALL
            .into_iter()
            .find(|&face| self.can_stay_at(world, target, face))
    }

    /// Vanilla `canStayAt`: `face` holds the shulker and the open lid has room.
    fn can_stay_at(&self, world: &Arc<World>, target: BlockPos, face: Direction) -> bool {
        if self.is_position_blocked(world, target) {
            return false;
        }
        let opposite = face.opposite();
        if !world.loaded_and_entity_can_stand_on_face(face.relative(target), self, opposite) {
            return false;
        }
        let fully_opened = progress_aabb(
            LivingEntity::get_scale(self),
            opposite,
            1.0,
            target.get_bottom_center(),
        )
        .deflate(BOX_EPSILON);
        no_collision(world, self, fully_opened)
    }

    /// Vanilla `isPositionBlocked`: only air, or the piston moving it, is free.
    fn is_position_blocked(&self, world: &World, target: BlockPos) -> bool {
        let state = world.get_block_state(target);
        if state.is_air() {
            return false;
        }
        let moving_piston_here =
            state.get_block() == &vanilla_blocks::MOVING_PISTON && target == self.block_position();
        !moving_piston_here
    }

    /// Vanilla `findNewAttachment`.
    fn find_new_attachment(&self, world: &Arc<World>) {
        if let Some(face) = self.find_attachable_surface(world, self.block_position()) {
            self.set_attach_face(face);
        } else {
            self.teleport_somewhere();
        }
    }

    /// Vanilla `teleportSomewhere`: jumps to a free face within eight blocks.
    pub fn teleport_somewhere(&self) -> bool {
        if self.is_no_ai() || !Entity::is_alive(self) {
            return false;
        }
        let Some(world) = self.level() else {
            return false;
        };
        let old_pos = self.block_position();
        let border = world.world_border_snapshot();
        let random = || rand::random_range(-MAX_TELEPORT_DISTANCE..=MAX_TELEPORT_DISTANCE);
        for _ in 0..TELEPORT_ATTEMPTS {
            let target = old_pos.offset(random(), random(), random());
            if target.y() <= world.min_y()
                || !world.get_block_state(target).is_air()
                || !border.is_block_within_bounds(target)
                || !no_collision(
                    &world,
                    self,
                    WorldAabb::encapsulating_full_blocks(target, target).deflate(BOX_EPSILON),
                )
            {
                continue;
            }
            let Some(face) = self.find_attachable_surface(&world, target) else {
                continue;
            };
            let attached_to = world.get_block_state(face.relative(target));
            if REGISTRY.blocks.is_in_tag(
                attached_to.get_block(),
                &BlockTag::SHULKER_DOES_NOT_TELEPORT_TO,
            ) {
                continue;
            }
            self.eject_passengers();
            self.stop_riding();
            self.set_attach_face(face);
            self.play_sound(&sound_events::ENTITY_SHULKER_TELEPORT, 1.0, 1.0);
            if let Err(error) = self.try_set_position(target.get_bottom_center()) {
                log::debug!("failed to teleport shulker {}: {error}", self.id());
                return false;
            }
            world.game_event(
                &vanilla_game_events::TELEPORT,
                old_pos,
                &GameEventContext::new(Some(self.as_entity_event_source()), None),
            );
            world.level_event(
                level_events::PARTICLES_SHULKER_TELEPORT,
                old_pos,
                pack_teleport_difference(old_pos, self.block_position()),
                None,
            );
            self.entity_data.lock().peek.set(0);
            let _ = self.set_target(None);
            return true;
        }
        false
    }

    /// Vanilla `hitByShulkerBullet`: an open shulker hit by a bullet hops away and may
    /// leave a copy of itself behind.
    fn hit_by_shulker_bullet(&self, world: &Arc<World>) {
        let old_position = self.position();
        let old_box = self.bounding_box();
        if self.is_closed() || !self.teleport_somewhere() {
            return;
        }
        let nearby = world
            .get_entities_of_class_matching(&old_box.inflate(OTHER_SHULKER_SCAN_RADIUS), |entity| {
                entity.entity_type() == &vanilla_entities::SHULKER && entity.is_alive()
            })
            .len();
        let failure_chance = (nearby as f32 - 1.0) / OTHER_SHULKER_LIMIT;
        if rand::random::<f32>() < failure_chance {
            return;
        }
        let baby = Arc::new(Self::new(
            &vanilla_entities::SHULKER,
            next_entity_id(),
            old_position,
            Arc::downgrade(world),
        ));
        baby.set_color(self.color());
        if let Err(error) = world.try_add_entity(baby as SharedEntity) {
            log::debug!("failed to add a cloned shulker: {error}");
        }
    }

    /// Vanilla `ShulkerLookControl.getYRotD`: the yaw toward the wanted spot, measured in
    /// the plane of the face the shulker clings to.
    fn look_y_rot_d(&self, wanted: DVec3) -> Option<f32> {
        let (forward, right) = look_basis(self.attach_face().opposite());
        let position = self.position();
        let out = DVec3::new(
            wanted.x - position.x,
            wanted.y - self.get_eye_y(),
            wanted.z - position.z,
        )
        .as_vec3();
        let delta_right = right.dot(out);
        let delta_forward = forward.dot(out);
        if delta_right.abs() <= LOOK_EPSILON && delta_forward.abs() <= LOOK_EPSILON {
            return None;
        }
        let radians = trig::atan2(f64::from(-delta_right), f64::from(delta_forward));
        Some((radians * DEGREES_PER_HALF_TURN / f64::from(PI)) as f32)
    }
}

/// Vanilla `ShulkerLookControl`: `Direction.getRotation()` applied to south, and the
/// face normal crossed with it, for the face a shulker points out of.
fn look_basis(up: Direction) -> (glam::Vec3, glam::Vec3) {
    let forward = match up {
        Direction::Up => glam::Vec3::Z,
        Direction::Down => glam::Vec3::NEG_Z,
        _ => glam::Vec3::NEG_Y,
    };
    let right = up.offset_vec().as_vec3().cross(forward);
    (forward, right)
}

impl Enemy for ShulkerEntity {}

impl Entity for ShulkerEntity {
    fn base(&self) -> &EntityBase {
        &self.base
    }

    fn entity_type(&self) -> EntityTypeRef {
        self.entity_type
    }

    fn movement_emission(&self) -> EntityMovementEmission {
        EntityMovementEmission::None
    }

    /// Vanilla `Shulker.tick`: re-attach when the face is gone, then move the lid.
    fn tick(self: Arc<Self>) {
        let entity: SharedEntity = Arc::<Self>::clone(&self);
        self.tick_living_entity(&entity);
        if self.is_removed() {
            return;
        }
        if !self.is_passenger()
            && let Some(world) = self.level()
            && !self.can_stay_at(&world, self.block_position(), self.attach_face())
        {
            self.find_new_attachment(&world);
        }
        if self.update_peek_amount() {
            self.on_peek_amount_change();
        }
    }

    fn base_tick(&self) {
        Mob::base_tick_mob(self);
    }

    /// Vanilla `getDefaultDimensions`: a peeking floor shulker is taller.
    fn dimensions_for_pose(&self, _pose: EntityPose) -> EntityDimensions {
        let dimensions = self.entity_type.dimensions;
        let current = self.peek.lock().current;
        let dimensions = if self.attach_face() == Direction::Down && current > 0.0 {
            let height_scale = 1.0 + current;
            EntityDimensions {
                height: dimensions.height * height_scale,
                eye_height: dimensions.eye_height * height_scale,
                attachments: dimensions.attachments.scale(1.0, height_scale),
                ..dimensions
            }
        } else {
            dimensions
        };
        dimensions.scale(LivingEntity::get_scale(self))
    }

    /// Vanilla `Entity.refreshDimensions`, whose `reapplyPosition` rebuilds the lid box.
    fn refresh_dimensions(&self) {
        let pose = self.pose();
        let old_dimensions = self.base().dimensions();
        let new_dimensions = self.dimensions_for_pose(pose);
        self.base().set_pose_and_dimensions(pose, new_dimensions);
        self.reapply_box();
        let is_small = new_dimensions.width <= FUDGE_SMALL_DIMENSION_LIMIT
            && new_dimensions.height <= FUDGE_SMALL_DIMENSION_LIMIT;
        if !self.is_first_tick()
            && self.level().is_some()
            && !self.no_physics()
            && is_small
            && (new_dimensions.width > old_dimensions.width
                || new_dimensions.height > old_dimensions.height)
        {
            let _ = self.fudge_position_after_size_change(old_dimensions);
        }
    }

    /// Vanilla `makeBoundingBox`: the shell plus however far the lid is open.
    fn make_bounding_box_at(&self, position: DVec3) -> WorldAabb {
        let current = self.peek.lock().current;
        progress_aabb(
            LivingEntity::get_scale(self),
            self.attach_face().opposite(),
            physical_peek(current),
            position,
        )
    }

    /// Vanilla `setPos`: snaps to block centres and shuts the lid on a block change.
    fn try_set_position(&self, pos: DVec3) -> Result<(), EntityMoveError> {
        let old_pos = self.block_position();
        let pos = if self.is_passenger() {
            pos
        } else {
            Self::snap(pos)
        };
        self.try_set_position_base(pos)?;
        self.reapply_box();
        if self.tick_count() != 0 && self.block_position() != old_pos {
            self.entity_data.lock().peek.set(0);
        }
        Ok(())
    }

    fn set_position_local(&self, pos: DVec3) {
        let pos = Self::snap(pos);
        self.base().set_position_local(pos);
        self.reapply_box();
    }

    /// Vanilla `getDeltaMovement`: a shulker never moves by itself.
    fn velocity(&self) -> DVec3 {
        DVec3::ZERO
    }

    /// Vanilla `setDeltaMovement` is a no-op.
    fn set_velocity(&self, _velocity: DVec3) {}

    /// Vanilla `push(x, y, z)` only adds to the ignored delta movement.
    fn push_impulse(&self, _impulse: DVec3) {}

    /// Vanilla `push(Entity)` is a no-op.
    fn push_entity(&self, _entity: &dyn Entity) {}

    /// Vanilla `move`: a shulker box opening on it makes it teleport.
    fn move_entity(self: Arc<Self>, mover_type: MoverType, delta: DVec3) -> Option<MoveResult> {
        if mover_type == MoverType::ShulkerBox {
            self.teleport_somewhere();
            return None;
        }
        self.default_move_entity(mover_type, delta)
    }

    /// Vanilla `canBeCollidedWith`: a live shulker is solid.
    fn can_be_collided_with(&self, _other: Option<&dyn Entity>) -> bool {
        Entity::is_alive(self)
    }

    /// Vanilla `startRiding` override: riding shulkers face down.
    fn before_start_riding(&self) {
        self.set_attach_face(Direction::Down);
    }

    /// Vanilla `stopRiding`: the body faces straight again.
    fn stop_riding(&self) {
        let vehicle = self.vehicle();
        self.base().stop_riding();
        if let Some(vehicle) = vehicle {
            dismount_vehicle(self, &vehicle);
        }
        self.set_y_body_rot(0.0);
    }

    fn apply_implicit_item_components(&self, item_stack: &ItemStack) {
        if let Some(color) = item_stack.get(SHULKER_COLOR) {
            self.set_color(Some(*color));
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

    fn play_step_sound(&self, _pos: BlockPos, _block_state: BlockStateId) {}

    fn save_additional(&self, nbt: &mut NbtCompound) {
        self.save_mob(nbt);
        let data = self.entity_data.lock();
        nbt.insert(
            "AttachFace",
            data.attach_face.get().get_3d_data_value() as i8,
        );
        nbt.insert("Peek", *data.peek.get());
        nbt.insert("Color", *data.color.get());
    }

    fn load_additional(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.load_mob(nbt);
        let face = nbt
            .byte_value("AttachFace")
            .map_or(Direction::Down, |face| {
                Direction::from_3d_data_value(i32::from(face))
            });
        self.set_attach_face(face);
        let mut data = self.entity_data.lock();
        data.peek.set(nbt.byte_value("Peek").unwrap_or(0));
        data.color.set(nbt.byte_value("Color").unwrap_or(NO_COLOR));
    }
}

impl LivingEntity for ShulkerEntity {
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

    /// Vanilla `hurtServer`: a shut shell shrugs off arrows; a hurt shulker may hop away.
    fn hurt_server(&self, world: &World, source: &DamageSource, amount: f32) -> bool {
        if self.is_closed()
            && source
                .direct_entity()
                .is_some_and(|direct| direct.as_abstract_arrow().is_some())
        {
            return false;
        }
        if !self.default_hurt_server(world, source, amount) {
            return false;
        }
        if self.get_health() < self.get_max_health() * LOW_HEALTH_FRACTION
            && rand::random_range(0..LOW_HEALTH_TELEPORT_CHANCE) == 0
        {
            self.teleport_somewhere();
        } else if source.is(&DamageTypeTag::IS_PROJECTILE)
            && source
                .direct_entity()
                .is_some_and(|direct| direct.entity_type() == &vanilla_entities::SHULKER_BULLET)
            && let Some(world) = self.level()
        {
            self.hit_by_shulker_bullet(&world);
        }
        true
    }

    fn hurt_sound(&self, _source: &DamageSource) -> Option<SoundEventRef> {
        Some(if self.is_closed() {
            &sound_events::ENTITY_SHULKER_HURT_CLOSED
        } else {
            &sound_events::ENTITY_SHULKER_HURT
        })
    }

    fn death_sound(&self) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_SHULKER_DEATH)
    }

    /// Vanilla `sanitizeScale`.
    fn sanitize_scale(&self, scale: f32) -> f32 {
        scale.min(MAX_SCALE)
    }

    fn server_ai_step(&self, entity: &SharedEntity) {
        Mob::mob_server_ai_step(self, entity);
    }

    fn ai_step(&self, entity: &SharedEntity) -> Option<MoveResult> {
        Mob::mob_ai_step(self, entity)
    }
}

impl Mob for ShulkerEntity {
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
        Some(&sound_events::ENTITY_SHULKER_AMBIENT)
    }

    /// Vanilla `playAmbientSound`: silent while shut.
    fn play_ambient_sound(&self) {
        if !self.is_closed() {
            self.make_sound(self.ambient_sound());
        }
    }

    fn ambient_sound_interval(&self) -> i32 {
        AMBIENT_SOUND_INTERVAL
    }

    /// Vanilla `AbstractGolem.removeWhenFarAway`.
    fn remove_when_far_away(&self, _dist_sqr: f64) -> bool {
        false
    }

    fn max_head_x_rot(&self) -> f32 {
        MAX_HEAD_ROT
    }

    fn max_head_y_rot(&self) -> f32 {
        MAX_HEAD_ROT
    }

    /// Vanilla `ShulkerLookControl`: yaw in the attach plane, pitch level, no clamp.
    fn tick_look_control(&self) {
        let look_control = {
            let mut controls = self.mob_base().controls().lock();
            let look_control = controls.look_control;
            controls.look_control.tick_cooldown();
            look_control
        };
        self.base().set_x_rot(0.0);
        if look_control.is_looking_at_target() {
            if let Some(y_rot) = self.look_y_rot_d(look_control.wanted_position()) {
                self.set_y_head_rot(rotate_towards(
                    self.y_head_rot(),
                    y_rot,
                    look_control.y_max_rot_speed(),
                ));
            }
        } else {
            self.set_y_head_rot(rotate_towards(
                self.y_head_rot(),
                self.y_body_rot(),
                DEFAULT_LOOK_Y_MAX_ROT_SPEED,
            ));
        }
    }

    /// Vanilla `ShulkerBodyRotationControl.clientTick` does nothing.
    fn tick_body_rotation_control(&self) {}

    /// Vanilla `finalizeSpawn`: shulkers start facing south.
    fn finalize_spawn(
        &self,
        level: &dyn ServerLevelAccessor,
        difficulty: DifficultyInstance,
        spawn_reason: EntitySpawnReason,
        group_data: Option<SpawnGroupData>,
    ) -> Option<SpawnGroupData> {
        self.set_rotation((0.0, self.rotation().1));
        self.set_y_head_rot(0.0);
        self.set_old_position_to_current();
        self.base().set_old_rotation_to_current();
        self.finalize_spawn_mob_base(level, difficulty, spawn_reason, group_data)
    }
}

impl PathfinderMob for ShulkerEntity {}

#[cfg(test)]
mod tests;
