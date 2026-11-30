//! Vanilla `WitherBoss`: the three-headed boss built from soul sand and wither skeleton
//! skulls. It charges up invulnerable, then flies after its targets, firing skulls from
//! all three heads and tearing through blocks when hurt.

mod goals;
#[cfg(test)]
mod tests;

use std::sync::{Arc, Weak};

use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::{NbtCompound, NbtTag};
use steel_macros::entity_behavior;
use steel_math::{DEG_TO_RAD, DEGREE_90, RAD_TO_DEG, fast_floor, trig};
use steel_protocol::packets::game::{BossBarColor, BossBarOverlay, BossBarProperties, SoundSource};
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::entity_type::{EntityDimensions, EntityTypeRef};
use steel_registry::item_stack::ItemStack;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_block_tags::BlockTag;
use steel_registry::vanilla_damage_type_tags::DamageTypeTag;
use steel_registry::vanilla_entity_data::WitherBossEntityData;
use steel_registry::vanilla_entity_type_tags::EntityTypeTag;
use steel_registry::vanilla_game_rules::MOB_GRIEFING;
use steel_registry::{
    REGISTRY, TaggedRegistryExt as _, level_events, sound_events, vanilla_entities, vanilla_items,
    vanilla_mob_effects,
};
use steel_utils::locks::SyncMutex;
use steel_utils::nbt::NbtValueInput as _;
use steel_utils::types::Difficulty;
use steel_utils::{BlockPos, BlockStateId, DowncastType, DowncastTypeKey, translations};
use text_components::TextComponent;
use uuid::Uuid;

use crate::entity::ai::control::FlyingMoveControl;
use crate::entity::ai::goal::{
    HurtByTargetGoal, LookAtPlayerGoal, NearestAttackableTargetGoal, RandomLookAroundGoal,
    RangedAttackGoal, WaterAvoidingRandomFlyingGoal,
};
use crate::entity::ai::navigation::NavigationType;
use crate::entity::ai::targeting::TargetingConditions;
use crate::entity::damage::DamageSource;
use crate::entity::entities::WitherSkullEntity;
use crate::entity::{
    Entity, EntityBase, EntityBaseLoad, EntityPose, EntitySyncedData, LivingEntity,
    LivingEntityBase, Mob, MobBase, MobEffectInstance, Monster, PathfinderMob, RangedAttackMob,
    RemovalReason, SharedEntity, SpawnRule, sync_dirty_mob_effects,
};
use crate::physics::MoveResult;
use crate::player::Player;
use crate::world::boss_event::ServerBossEvent;
use crate::world::{ExplosionInteraction, ExplosionOptions, World};
use goals::WitherDoNothingGoal;

/// Vanilla `INVULNERABLE_TICKS`: how long a freshly built wither charges up.
const INVULNERABLE_TICKS: i32 = 220;
const INVULNERABLE_TAG: &str = "Invul";
/// Vanilla `xpReward`.
const XP_REWARD: i32 = 50;
/// Vanilla `FlyingMoveControl(this, 10, false)`.
const MAX_TURN: i32 = 10;
const HOVERS_IN_PLACE: bool = false;

/// Vanilla goal priorities and settings.
const DO_NOTHING_PRIORITY: i32 = 0;
const RANGED_ATTACK_PRIORITY: i32 = 2;
const RANGED_ATTACK_SPEED: f64 = 1.0;
const RANGED_ATTACK_INTERVAL: i32 = 40;
const RANGED_ATTACK_RADIUS: f32 = 20.0;
const RANDOM_FLYING_PRIORITY: i32 = 5;
const RANDOM_FLYING_SPEED: f64 = 1.0;
const LOOK_AT_PLAYER_PRIORITY: i32 = 6;
const LOOK_AT_PLAYER_DISTANCE: f64 = 8.0;
const RANDOM_LOOK_PRIORITY: i32 = 7;
const HURT_BY_PRIORITY: i32 = 1;
const NEAREST_TARGET_PRIORITY: i32 = 2;
/// Vanilla `NearestAttackableTargetGoal(..., 0, false, false, ...)`: it looks every tick.
const NEAREST_TARGET_INTERVAL: i32 = 0;

/// Vanilla `TARGETING_CONDITIONS.range(20.0)` and the side heads' `inflate(20, 8, 20)`.
const HEAD_TARGET_RANGE: f64 = 20.0;
const HEAD_SEARCH_XZ: f64 = 20.0;
const HEAD_SEARCH_Y: f64 = 8.0;
/// Vanilla `aiStep`'s steering towards the middle head's target.
const VERTICAL_DRAG: f64 = 0.6;
const RISE_SPEED: f64 = 0.3;
const RISE_DRAG: f64 = 0.6_f32 as f64;
const UNPOWERED_HOVER_HEIGHT: f64 = 5.0;
const CLOSE_IN_DISTANCE_SQR: f64 = 9.0;
const CLOSE_IN_SPEED: f64 = 0.3;
const CLOSE_IN_DRAG: f64 = 0.6;
const FACE_MOTION_SQR: f64 = 0.05;
/// Vanilla spawn charge: +10 health every half second and a 7-power blast at the end.
const CHARGE_HEAL_INTERVAL: i32 = 10;
const CHARGE_HEAL: f32 = 10.0;
const CHARGE_EXPLOSION_RADIUS: f32 = 7.0;
/// Vanilla side head timing: a look every 10–19 ticks, a shot every 40–59.
const HEAD_UPDATE_DELAY: i32 = 10;
const HEAD_UPDATE_SPREAD: i32 = 10;
const HEAD_ATTACK_DELAY: i32 = 40;
const HEAD_ATTACK_SPREAD: i32 = 20;
/// Vanilla `idleHeadUpdates[i]++ > 15`: an idle head fires a stray skull.
const IDLE_SHOT_THRESHOLD: i32 = 15;
const IDLE_SHOT_HORIZONTAL_RANGE: f64 = 10.0;
const IDLE_SHOT_VERTICAL_RANGE: f64 = 5.0;
/// Vanilla `distanceToSqr(current) > 900.0`: a side head gives up past thirty blocks.
const HEAD_ATTACK_DISTANCE_SQR: f64 = 900.0;
/// Vanilla `hurtServer`: being hurt hastens each idle head by three looks.
const HURT_IDLE_BONUS: i32 = 3;
/// Vanilla `destroyBlocksTick = 20`.
const DESTROY_BLOCKS_DELAY: i32 = 20;
/// Vanilla regeneration after the charge: one health a second.
const REGENERATION_INTERVAL: i32 = 20;
const REGENERATION: f32 = 1.0;
/// Vanilla head positions: the middle head on top, the others to either side.
const MIDDLE_HEAD_HEIGHT: f64 = 3.0_f32 as f64;
const SIDE_HEAD_HEIGHT: f64 = 2.2_f32 as f64;
const SIDE_HEAD_OFFSET: f64 = 1.3;
const SIDE_HEAD_ANGLE_STEP: f32 = 180.0;
/// Vanilla `head == 0 && random.nextFloat() < 0.001F`: the middle head's rare blue skull.
const DANGEROUS_SKULL_CHANCE: f32 = 0.001;
/// Vanilla `getY() + getEyeHeight() * 0.5`: skulls aim at the middle of the target.
const TARGET_HEIGHT_FRACTION: f64 = 0.5;
/// Vanilla `ItemEntity.setExtendedLifetime`: the nether star lasts fifteen minutes.
const EXTENDED_LIFETIME_AGE: i32 = -6000;
/// Heads with a side of their own (vanilla indices 1 and 2).
const SIDE_HEADS: usize = 2;

/// The server-side state vanilla keeps in plain fields.
#[derive(Debug, Default)]
struct WitherState {
    next_head_update: [i32; SIDE_HEADS],
    idle_head_updates: [i32; SIDE_HEADS],
    destroy_blocks_tick: i32,
}

/// Vanilla `WitherBoss`.
#[entity_behavior(class = "WitherBoss", spawn_rule)]
pub struct WitherBossEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    entity_data: SyncMutex<WitherBossEntityData>,
    state: SyncMutex<WitherState>,
    boss_event: SyncMutex<ServerBossEvent>,
    move_control: FlyingMoveControl,
}

// SAFETY: The owner-scoped type key uniquely identifies WitherBossEntity.
unsafe impl DowncastType for WitherBossEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/wither");
}

/// Vanilla `LIVING_ENTITY_SELECTOR`: anything attackable that is no friend of withers.
fn is_wither_prey(target: &dyn LivingEntity) -> bool {
    !REGISTRY
        .entity_types
        .is_in_tag(target.entity_type(), &EntityTypeTag::WITHER_FRIENDS)
        && target.attackable()
}

/// Vanilla `Mth.nextDouble(random, min, max)`.
fn next_double(min: f64, max: f64) -> f64 {
    min + rand::random::<f64>() * (max - min)
}

impl WitherBossEntity {
    pub(crate) const SPAWN_RULE: SpawnRule = <Self as Monster>::check_monster_spawn_rules;

    /// Creates a new wither.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Loads a saved wither.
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
        let mut entity_data = WitherBossEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);
        {
            let mut navigation = mob_base.navigation().lock();
            navigation.set_navigation_type(NavigationType::Flying);
            navigation.set_can_open_doors(false);
            navigation.set_can_float(true);
        }
        {
            let mut goals = mob_base.goal_selector().lock();
            goals.add_goal(DO_NOTHING_PRIORITY, WitherDoNothingGoal);
            goals.add_goal(
                RANGED_ATTACK_PRIORITY,
                RangedAttackGoal::new(
                    RANGED_ATTACK_SPEED,
                    RANGED_ATTACK_INTERVAL,
                    RANGED_ATTACK_RADIUS,
                ),
            );
            goals.add_goal(
                RANDOM_FLYING_PRIORITY,
                WaterAvoidingRandomFlyingGoal::new(RANDOM_FLYING_SPEED),
            );
            goals.add_goal(
                LOOK_AT_PLAYER_PRIORITY,
                LookAtPlayerGoal::new(LOOK_AT_PLAYER_DISTANCE),
            );
            goals.add_goal(RANDOM_LOOK_PRIORITY, RandomLookAroundGoal::new());
        }
        {
            let mut targets = mob_base.target_selector().lock();
            targets.add_goal(HURT_BY_PRIORITY, HurtByTargetGoal::new());
            targets.add_goal(
                NEAREST_TARGET_PRIORITY,
                NearestAttackableTargetGoal::new_with_interval(
                    NEAREST_TARGET_INTERVAL,
                    false,
                    false,
                    |target, _| is_wither_prey(target),
                ),
            );
        }
        let mut boss_event = ServerBossEvent::new(
            Uuid::new_v4(),
            TextComponent::translated(translations::ENTITY_MINECRAFT_WITHER.msg()),
            BossBarColor::Purple,
            BossBarOverlay::Progress,
        );
        boss_event.set_properties(BossBarProperties {
            darken_screen: true,
            play_music: false,
            create_world_fog: false,
        });
        let wither = Self {
            base,
            entity_type,
            living_base,
            mob_base,
            entity_data: SyncMutex::new(entity_data),
            state: SyncMutex::new(WitherState::default()),
            boss_event: SyncMutex::new(boss_event),
            move_control: FlyingMoveControl::new(MAX_TURN, HOVERS_IN_PLACE),
        };
        wither.set_health(wither.get_max_health());
        wither
    }

    /// Vanilla `getInvulnerableTicks`: what is left of the spawn charge.
    #[must_use]
    pub fn invulnerable_ticks(&self) -> i32 {
        *self.entity_data.lock().id_inv.get()
    }

    /// Vanilla `setInvulnerableTicks`.
    pub fn set_invulnerable_ticks(&self, ticks: i32) {
        self.entity_data.lock().id_inv.set(ticks);
    }

    /// Vanilla `makeInvulnerable`: a freshly built wither charges up from a third of
    /// its health.
    pub fn make_invulnerable(&self) {
        self.set_invulnerable_ticks(INVULNERABLE_TICKS);
        self.boss_event.lock().set_progress(0.0);
        self.set_health(self.get_max_health() / 3.0);
    }

    /// Vanilla `getAlternativeTarget`: the entity id head `head` aims at, or 0.
    #[must_use]
    pub fn alternative_target(&self, head: usize) -> i32 {
        let data = self.entity_data.lock();
        *[&data.target_a, &data.target_b, &data.target_c][head].get()
    }

    /// Vanilla `setAlternativeTarget`.
    pub fn set_alternative_target(&self, head: usize, entity_id: i32) {
        let mut data = self.entity_data.lock();
        let data = &mut *data;
        [&mut data.target_a, &mut data.target_b, &mut data.target_c][head].set(entity_id);
    }

    /// Vanilla `isPowered`: at half health it grows its armor.
    #[must_use]
    pub fn is_powered(&self) -> bool {
        self.get_health() <= self.get_max_health() / 2.0
    }

    /// Vanilla `canDestroy`: what its block breaking and dangerous skulls may destroy.
    #[must_use]
    pub fn can_destroy(state: BlockStateId) -> bool {
        !state.is_air() && !state.get_block().has_tag(&BlockTag::WITHER_IMMUNE)
    }

    /// The boss bar's fill.
    #[must_use]
    pub fn boss_bar_progress(&self) -> f32 {
        self.boss_event.lock().progress()
    }

    /// How many players see the boss bar.
    #[must_use]
    pub fn boss_bar_viewers(&self) -> usize {
        self.boss_event.lock().players().len()
    }

    /// Vanilla `getHeadX`/`getHeadY`/`getHeadZ`.
    fn head_position(&self, head: usize) -> DVec3 {
        let position = self.position();
        let scale = f64::from(LivingEntity::get_scale(self));
        if head == 0 {
            return DVec3::new(
                position.x,
                position.y + MIDDLE_HEAD_HEIGHT * scale,
                position.z,
            );
        }
        let angle = (self.y_body_rot() + SIDE_HEAD_ANGLE_STEP * (head - 1) as f32) * DEG_TO_RAD;
        DVec3::new(
            position.x + f64::from(trig::cos(angle)) * SIDE_HEAD_OFFSET * scale,
            position.y + SIDE_HEAD_HEIGHT * scale,
            position.z + f64::from(trig::sin(angle)) * SIDE_HEAD_OFFSET * scale,
        )
    }

    /// Vanilla `TARGETING_CONDITIONS`.
    fn head_targeting() -> TargetingConditions {
        TargetingConditions::for_combat()
            .range(HEAD_TARGET_RANGE)
            .selector(|target, _| is_wither_prey(target))
    }

    /// Vanilla `performRangedAttack(head, target)`: at the middle of the target, the
    /// middle head now and then firing a dangerous skull.
    fn shoot_at(&self, world: &Arc<World>, head: usize, target: &dyn Entity) {
        let position = target.position();
        let height = target.get_eye_height() * TARGET_HEIGHT_FRACTION;
        let dangerous = head == 0 && rand::random::<f32>() < DANGEROUS_SKULL_CHANCE;
        self.shoot_skull(
            world,
            head,
            DVec3::new(position.x, position.y + height, position.z),
            dangerous,
        );
    }

    /// Vanilla `performRangedAttack(head, tx, ty, tz, dangerous)`.
    fn shoot_skull(&self, world: &Arc<World>, head: usize, target: DVec3, dangerous: bool) {
        if !self.is_silent() {
            world.level_event(
                level_events::SOUND_WITHER_BOSS_SHOOT,
                self.block_position(),
                0,
                None,
            );
        }
        let Some(owner) = world.get_entity_by_id(self.id()) else {
            return;
        };
        let head_position = self.head_position(head);
        let skull = WitherSkullEntity::from_owner(world, &owner, target - head_position);
        if dangerous {
            skull.set_dangerous(true);
        }
        skull.set_position_local(head_position);
        if let Err(error) = world.try_add_entity(Arc::new(skull) as SharedEntity) {
            log::debug!("failed to fire a wither skull: {error}");
        }
    }

    /// The vanilla `aiStep` steering towards the middle head's target.
    fn steer(&self, world: &World) {
        let mut movement = self.velocity() * DVec3::new(1.0, VERTICAL_DRAG, 1.0);
        let target_id = self.alternative_target(0);
        if target_id > 0
            && let Some(target) = world.get_entity_by_id(target_id)
        {
            let y = self.position().y;
            let target_position = target.position();
            if y < target_position.y
                || !self.is_powered() && y < target_position.y + UNPOWERED_HOVER_HEIGHT
            {
                let rise = movement.y.max(0.0);
                movement.y = rise + (RISE_SPEED - rise * RISE_DRAG);
            }
            let delta = DVec3::new(
                target_position.x - self.position().x,
                0.0,
                target_position.z - self.position().z,
            );
            if delta.length_squared() > CLOSE_IN_DISTANCE_SQR {
                let direction = delta.normalize();
                movement += DVec3::new(
                    direction.x * CLOSE_IN_SPEED - movement.x * CLOSE_IN_DRAG,
                    0.0,
                    direction.z * CLOSE_IN_SPEED - movement.z * CLOSE_IN_DRAG,
                );
            }
        }
        self.set_velocity(movement);
        if movement.x * movement.x + movement.z * movement.z > FACE_MOTION_SQR {
            let yaw = trig::atan2(movement.z, movement.x) as f32 * RAD_TO_DEG - DEGREE_90;
            self.base().set_y_rot(yaw);
        }
    }

    /// The charging half of vanilla `customServerAiStep`.
    fn tick_charge(&self, world: &Arc<World>) {
        let remaining = self.invulnerable_ticks() - 1;
        self.boss_event
            .lock()
            .set_progress(1.0 - remaining as f32 / INVULNERABLE_TICKS as f32);
        if remaining <= 0 {
            let mut options = ExplosionOptions::new(
                DVec3::new(self.position().x, self.get_eye_y(), self.position().z),
                CHARGE_EXPLOSION_RADIUS,
                ExplosionInteraction::Mob,
            );
            options.source = world.get_entity_by_id(self.id());
            world.explode(options);
            if !self.is_silent() {
                world.global_level_event(
                    level_events::SOUND_WITHER_BOSS_SPAWN,
                    self.block_position(),
                    0,
                );
            }
        }
        self.set_invulnerable_ticks(remaining);
        if self.tick_count() % CHARGE_HEAL_INTERVAL == 0 {
            self.heal(CHARGE_HEAL);
        }
    }

    /// The side heads of vanilla `customServerAiStep`: stray shots while idle, shots
    /// at their own targets, and new targets nearby.
    fn tick_side_heads(&self, world: &Arc<World>) {
        let tick_count = self.tick_count();
        for head in 1..=SIDE_HEADS {
            let slot = head - 1;
            let idle_shot = {
                let mut state = self.state.lock();
                if tick_count < state.next_head_update[slot] {
                    continue;
                }
                state.next_head_update[slot] =
                    tick_count + HEAD_UPDATE_DELAY + rand::random_range(0..HEAD_UPDATE_SPREAD);
                let fires = matches!(world.difficulty(), Difficulty::Normal | Difficulty::Hard)
                    && {
                        let idle = state.idle_head_updates[slot];
                        state.idle_head_updates[slot] += 1;
                        idle > IDLE_SHOT_THRESHOLD
                    };
                if fires {
                    state.idle_head_updates[slot] = 0;
                }
                fires
            };
            if idle_shot {
                let position = self.position();
                let target = DVec3::new(
                    next_double(
                        position.x - IDLE_SHOT_HORIZONTAL_RANGE,
                        position.x + IDLE_SHOT_HORIZONTAL_RANGE,
                    ),
                    next_double(
                        position.y - IDLE_SHOT_VERTICAL_RANGE,
                        position.y + IDLE_SHOT_VERTICAL_RANGE,
                    ),
                    next_double(
                        position.z - IDLE_SHOT_HORIZONTAL_RANGE,
                        position.z + IDLE_SHOT_HORIZONTAL_RANGE,
                    ),
                );
                self.shoot_skull(world, head + 1, target, true);
            }
            self.update_side_head_target(world, head, tick_count);
        }
    }

    /// Fires side head `head` at its target, drops a target it cannot hit, or picks a
    /// new one.
    fn update_side_head_target(&self, world: &Arc<World>, head: usize, tick_count: i32) {
        let target_id = self.alternative_target(head);
        if target_id > 0 {
            let target = world.get_entity_by_id(target_id);
            let attackable = target.as_ref().filter(|target| {
                target.as_living_entity().is_some_and(|living| {
                    Mob::can_attack(self, living)
                        && self.position().distance_squared(target.position())
                            <= HEAD_ATTACK_DISTANCE_SQR
                        && self.has_line_of_sight(target.as_ref())
                })
            });
            if let Some(target) = attackable {
                self.shoot_at(world, head + 1, target.as_ref());
                let mut state = self.state.lock();
                state.next_head_update[head - 1] =
                    tick_count + HEAD_ATTACK_DELAY + rand::random_range(0..HEAD_ATTACK_SPREAD);
                state.idle_head_updates[head - 1] = 0;
            } else {
                self.set_alternative_target(head, 0);
            }
            return;
        }
        let conditions = Self::head_targeting();
        let search = self
            .bounding_box()
            .inflate_xyz(HEAD_SEARCH_XZ, HEAD_SEARCH_Y, HEAD_SEARCH_XZ);
        let candidates = world.get_entities_in_aabb_matching(&search, |entity| {
            entity
                .as_living_entity()
                .is_some_and(|living| conditions.test(world, Some(self), living))
        });
        if !candidates.is_empty()
            && let Some(chosen) = candidates.get(rand::random_range(0..candidates.len()))
        {
            self.set_alternative_target(head, chosen.id());
        }
    }

    /// Vanilla's delayed block breaking: everything a wither may destroy in the box
    /// around it.
    fn tick_block_breaking(&self, world: &Arc<World>) {
        let destroy_now = {
            let mut state = self.state.lock();
            if state.destroy_blocks_tick <= 0 {
                return;
            }
            state.destroy_blocks_tick -= 1;
            state.destroy_blocks_tick == 0
        };
        if !destroy_now || !world.get_game_rule(&MOB_GRIEFING) {
            return;
        }
        let dimensions = self.base().dimensions();
        let width = fast_floor(f64::from(dimensions.width / 2.0 + 1.0));
        let height = fast_floor(f64::from(dimensions.height));
        let center = self.block_position();
        let mut destroyed = false;
        for pos in BlockPos::between_closed(
            center.offset(-width, 0, -width),
            center.offset(width, height, width),
        ) {
            if Self::can_destroy(world.get_block_state(pos)) {
                destroyed = world.destroy_block_by_entity(pos, true, self) || destroyed;
            }
        }
        if destroyed {
            world.level_event(
                level_events::SOUND_WITHER_BLOCK_BREAK,
                self.block_position(),
                0,
                None,
            );
        }
    }

    /// The fought half of vanilla `customServerAiStep`.
    fn tick_fight(&self, world: &Arc<World>) {
        self.tick_side_heads(world);
        let target_id = self.target().map_or(0, |target| target.id());
        self.set_alternative_target(0, target_id);
        self.tick_block_breaking(world);
        if self.tick_count() % REGENERATION_INTERVAL == 0 {
            self.heal(REGENERATION);
        }
        let progress = self.get_health() / self.get_max_health();
        self.boss_event.lock().set_progress(progress);
    }

    fn rename_boss_bar(&self) {
        let name = self.display_name();
        self.boss_event.lock().set_name(name);
    }
}

impl Entity for WitherBossEntity {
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

    fn fall_sounds(&self) -> (SoundEventRef, SoundEventRef) {
        Monster::fall_sounds_monster(self)
    }

    fn swim_sound(&self) -> SoundEventRef {
        Monster::swim_sound_monster(self)
    }

    fn swim_splash_sound(&self) -> SoundEventRef {
        Monster::swim_splash_sound_monster(self)
    }

    /// Vanilla `setCustomName`: the boss bar takes the new name.
    fn set_custom_name(&self, custom_name: Option<TextComponent>) {
        self.base.set_custom_name(custom_name.clone());
        if let Some(synced_data) = self.synced_data() {
            synced_data.set_custom_name(custom_name);
        }
        self.rename_boss_bar();
    }

    /// Vanilla `makeStuckInBlock`: cobwebs and berry bushes do not slow it.
    fn make_stuck_in_block(&self, _state: BlockStateId, _speed_multiplier: DVec3) {}

    /// Vanilla `startSeenByPlayer`: whoever sees the wither sees its bar.
    fn start_seen_by_player(&self, player: &Player) {
        let Some(player) = self
            .level()
            .and_then(|world| world.players.get_by_entity_id(player.id()))
        else {
            return;
        };
        self.boss_event.lock().add_player(&player);
    }

    /// Vanilla `stopSeenByPlayer`.
    fn stop_seen_by_player(&self, player: &Player) {
        self.boss_event.lock().remove_player(player);
    }

    /// Vanilla `checkDespawn`: gone on peaceful, never idle otherwise.
    fn check_despawn(&self) {
        let peaceful = self
            .level()
            .is_some_and(|world| world.difficulty() == Difficulty::Peaceful);
        if peaceful && !self.entity_type.allowed_in_peaceful {
            self.set_removed(RemovalReason::Discarded);
        } else {
            self.set_no_action_time(0);
        }
    }

    fn can_ride(&self, _vehicle: &dyn Entity) -> bool {
        false
    }

    fn can_use_portal(&self, _ignore_passenger: bool) -> bool {
        false
    }

    fn save_additional(&self, nbt: &mut NbtCompound) {
        self.save_mob(nbt);
        nbt.insert(INVULNERABLE_TAG, NbtTag::Int(self.invulnerable_ticks()));
    }

    fn load_additional(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.load_mob(nbt);
        self.set_invulnerable_ticks(nbt.int_value(INVULNERABLE_TAG).unwrap_or(0));
        if self.custom_name().is_some() {
            self.rename_boss_bar();
        }
    }
}

impl LivingEntity for WitherBossEntity {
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

    /// Vanilla `hurtServer`: proof against drowning, other withers and its friends,
    /// everything but the void while charging, and arrows once powered. Taking a hit
    /// sets off its block breaking.
    fn hurt_server(&self, world: &World, source: &DamageSource, amount: f32) -> bool {
        if self.is_invulnerable_to(world, source)
            || source.is(&DamageTypeTag::WITHER_IMMUNE_TO)
            || source
                .causing_entity()
                .is_some_and(|entity| entity.entity_type() == &vanilla_entities::WITHER)
        {
            return false;
        }
        if self.invulnerable_ticks() > 0 && !source.is(&DamageTypeTag::BYPASSES_INVULNERABILITY) {
            return false;
        }
        if self.is_powered()
            && source.direct_entity().is_some_and(|direct| {
                direct.as_abstract_arrow().is_some()
                    || direct.entity_type() == &vanilla_entities::WIND_CHARGE
            })
        {
            return false;
        }
        if source.causing_entity().is_some_and(|entity| {
            REGISTRY
                .entity_types
                .is_in_tag(entity.entity_type(), &EntityTypeTag::WITHER_FRIENDS)
        }) {
            return false;
        }
        {
            let mut state = self.state.lock();
            if state.destroy_blocks_tick <= 0 {
                state.destroy_blocks_tick = DESTROY_BLOCKS_DELAY;
            }
            for idle in &mut state.idle_head_updates {
                *idle += HURT_IDLE_BONUS;
            }
        }
        self.default_hurt_server(world, source, amount)
    }

    fn hurt_sound(&self, _source: &DamageSource) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_WITHER_HURT)
    }

    fn death_sound(&self) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_WITHER_DEATH)
    }

    fn should_drop_experience(&self) -> bool {
        Monster::should_drop_experience_monster(self)
    }

    fn should_drop_loot(&self, world: &World) -> bool {
        Monster::should_drop_loot_monster(self, world)
    }

    /// Vanilla `dropCustomDeathLoot`: a nether star that lasts.
    fn drop_custom_death_loot(&self, source: &DamageSource, killed_by_player: bool) {
        self.drop_custom_death_loot_mob(source, killed_by_player);
        if let Some(star) = self.spawn_at_location(ItemStack::new(&vanilla_items::NETHER_STAR), 0.0)
        {
            star.set_age(EXTENDED_LIFETIME_AGE);
        }
    }

    /// Vanilla `addEffect`: no effect takes hold of a wither.
    fn add_mob_effect_with_source(
        &self,
        _effect: MobEffectInstance,
        _source: Option<&dyn Entity>,
    ) -> bool {
        false
    }

    /// Vanilla `canBeAffected`: wither does not take.
    fn can_be_affected(&self, effect: &MobEffectInstance) -> bool {
        effect.effect() != vanilla_mob_effects::WITHER && self.default_can_be_affected(effect)
    }

    fn server_ai_step(&self, entity: &SharedEntity) {
        Mob::mob_server_ai_step(self, entity);
    }

    /// Vanilla `aiStep`: steers after the middle head's target, then the monster
    /// step. The heads' turning and the smoke are client-side.
    fn ai_step(&self, entity: &SharedEntity) -> Option<MoveResult> {
        if let Some(world) = self.level() {
            self.steer(&world);
        }
        Monster::monster_ai_step(self, entity)
    }
}

impl Mob for WitherBossEntity {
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
        self.move_control.tick(self);
    }

    /// Vanilla `customServerAiStep`.
    fn custom_server_ai_step(&self, _entity: &SharedEntity) {
        let Some(world) = self.level() else {
            return;
        };
        if self.invulnerable_ticks() > 0 {
            self.tick_charge(&world);
        } else {
            self.tick_fight(&world);
        }
    }

    fn ambient_sound(&self) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_WITHER_AMBIENT)
    }

    fn mob_flags(&self) -> i8 {
        *self.entity_data.lock().mob().mob_flags.get()
    }

    fn set_mob_flags(&self, flags: i8) {
        self.entity_data.lock().mob_mut().mob_flags.set(flags);
    }
}

impl Monster for WitherBossEntity {}

impl PathfinderMob for WitherBossEntity {}

impl RangedAttackMob for WitherBossEntity {
    /// Vanilla `performRangedAttack(target, power)`: the middle head fires.
    fn perform_ranged_attack(&self, _entity: &SharedEntity, target: &SharedEntity, _power: f32) {
        if let Some(world) = self.level() {
            self.shoot_at(&world, 0, target.as_ref());
        }
    }
}
