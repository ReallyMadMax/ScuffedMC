//! Vanilla `Creaking`: a brain-driven monster that freezes while watched.
//!
//! A heart-bound creaking is the protector of a creaking heart at its home position.
//! Natural creakings have no home and behave as plain monsters.

mod ai;
#[cfg(test)]
mod tests;

use std::sync::{Arc, Weak};

use ai::CreakingAi;
use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::{NbtCompound, NbtTag};
use steel_macros::entity_behavior;
use steel_protocol::packets::game::SoundSource;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::{BlockStateProperties, CreakingHeartState};
use steel_registry::entity_type::{EntityDimensions, EntityTypeRef};
use steel_registry::item_stack::ItemStack;
use steel_registry::particle_type::{BlockParticleOption, ParticleData};
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_entity_data::CreakingEntityData;
use steel_registry::vanilla_item_tags::ItemTag;
use steel_registry::{
    sound_events, vanilla_attributes, vanilla_blocks, vanilla_game_events, vanilla_particle_types,
};
use steel_utils::entity_events::EntityStatus;
use steel_utils::locks::SyncMutex;
use steel_utils::{BlockPos, BlockStateId, Downcast as _, DowncastType, DowncastTypeKey, RgbColor};

use crate::block_entity::entities::CreakingHeartBlockEntity;
use crate::entity::ai::brain::BrainProvider;
use crate::entity::ai::brain::memory::{self, LivingEntityHandle, PlayerHandle};
use crate::entity::ai::brain::sensing::SensorType;
use crate::entity::ai::path::PathType;
use crate::entity::damage::DamageSource;
use crate::entity::mob::do_hurt_target_default;
use crate::entity::{
    Entity, EntityBase, EntityBaseLoad, EntityPose, EntitySyncedData, LivingEntity,
    LivingEntityBase, Mob, MobBase, Monster, PathfinderMob, RemovalReason, SharedEntity, SpawnRule,
    sync_dirty_mob_effects,
};
use crate::inventory::equipment::EquipmentSlot;
use crate::physics::MoveResult;
use crate::player::Player;
use crate::world::{LevelReader, World};

/// Vanilla `Creaking.ATTACK_ANIMATION_DURATION`, in ticks.
const ATTACK_ANIMATION_DURATION: i32 = 15;
/// Squared distance within which a watching player activates the creaking.
const ACTIVATION_RANGE_SQ: f64 = 144.0;
/// Brain ticks between melee attacks.
pub(crate) const ATTACK_INTERVAL: i32 = 40;
/// Walk speed modifier while idling.
pub(crate) const SPEED_MULTIPLIER_WHEN_IDLING: f32 = 0.3;
/// Ticks a heart-bound creaking stays invulnerable after a hit.
pub(crate) const INVULNERABILITY_ANIMATION_DURATION: i32 = 8;
/// Death ticks a torn-down creaking twitches before crumbling.
pub(crate) const TWITCH_DEATH_DURATION: i32 = 45;
/// Consecutive checks a player's eyes may stay inside the creaking.
const MAX_PLAYER_STUCK_COUNTER: i32 = 4;
const DEFAULT_STEP_HEIGHT: f32 = 1.0625;
const STEP_SOUND_VOLUME: f32 = 0.15;
const STEP_SOUND_PITCH: f32 = 1.0;
/// How far from the watcher's gaze, as `1 - cos(angle)`, still counts as looking.
const LOOKED_AT_CONE_SIZE: f64 = 0.5;
/// Fraction of the creaking's scaled height between its feet and the lowest gaze point.
const LOWER_GAZE_HEIGHT_SCALE: f64 = 0.5;
/// Pathfinding malus of hazards a heart-bound creaking avoids.
const HAZARD_MALUS: f32 = 8.0;
const FIRE_MALUS: f32 = 0.0;
/// Fraction of each bounding box size the tear-down particles spread over.
const TEAR_DOWN_PARTICLE_SPREAD: f64 = 0.3;
const TEAR_DOWN_WOOD_PARTICLES: i32 = 100;
const TEAR_DOWN_HEART_PARTICLES: i32 = 10;
const TEAR_DOWN_PARTICLE_SPEED: f64 = 0.0;

static BRAIN_SENSORS: [SensorType<CreakingEntity>; 2] = [
    SensorType::nearest_living_entities(),
    SensorType::nearest_players(),
];
static BRAIN_PROVIDER: BrainProvider<CreakingEntity> =
    BrainProvider::new(&BRAIN_SENSORS, CreakingAi::activities);

/// Server-side creaking timers.
///
/// Vanilla's eye flicker and animation states are client-only, so they are not kept.
struct CreakingTimers {
    attack_animation_remaining_ticks: i32,
    invulnerability_animation_remaining_ticks: i32,
    player_stuck_counter: i32,
}

/// A creaking entity.
#[entity_behavior(class = "Creaking", spawn_rule)]
pub struct CreakingEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    entity_data: SyncMutex<CreakingEntityData>,
    timers: SyncMutex<CreakingTimers>,
}

// SAFETY: The owner-scoped type key uniquely identifies CreakingEntity.
unsafe impl DowncastType for CreakingEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/creaking");
}

impl CreakingEntity {
    pub(crate) const SPAWN_RULE: SpawnRule = <Self as Monster>::check_monster_spawn_rules;

    /// Color of the trail from the heart toward its creaking.
    pub const CREAKING_ORANGE: RgbColor = RgbColor::new(16_545_810);
    /// Color of the trail from the creaking toward its heart.
    pub const CREAKING_GRAY: RgbColor = RgbColor::new(6_250_335);

    /// Creates a new creaking entity instance.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Loads a saved creaking entity.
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
        mob_base.navigation().lock().set_can_float(true);
        let mut entity_data = CreakingEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);

        let creaking = Self {
            base,
            entity_type,
            living_base,
            mob_base,
            entity_data: SyncMutex::new(entity_data),
            timers: SyncMutex::new(CreakingTimers {
                attack_animation_remaining_ticks: 0,
                invulnerability_animation_remaining_ticks: 0,
                player_stuck_counter: 0,
            }),
        };
        BRAIN_PROVIDER.make_brain(creaking.living_base.brain());
        creaking
    }

    /// Whether no watching player holds the creaking in place.
    #[must_use]
    pub fn can_move(&self) -> bool {
        *self.entity_data.lock().can_move.get()
    }

    /// Whether the creaking has noticed a player and hunts it.
    #[must_use]
    pub fn is_active(&self) -> bool {
        *self.entity_data.lock().is_active.get()
    }

    /// Sets whether the creaking hunts.
    pub fn set_is_active(&self, active: bool) {
        self.entity_data.lock().is_active.set(active);
    }

    /// Whether the creaking's heart is tearing it down.
    #[must_use]
    pub fn is_tearing_down(&self) -> bool {
        *self.entity_data.lock().is_tearing_down.get()
    }

    /// Marks the creaking as torn down by its heart; it twitches, then crumbles.
    pub fn set_tearing_down(&self) {
        self.entity_data.lock().is_tearing_down.set(true);
    }

    /// The creaking heart this creaking protects.
    #[must_use]
    pub fn home_pos(&self) -> Option<BlockPos> {
        *self.entity_data.lock().home_pos.get()
    }

    /// Records the heart this creaking protects.
    pub fn set_home_pos(&self, pos: BlockPos) {
        self.entity_data.lock().home_pos.set(Some(pos));
    }

    /// Whether a creaking heart spawned this creaking.
    #[must_use]
    pub fn is_heart_bound(&self) -> bool {
        self.home_pos().is_some()
    }

    /// Binds the creaking to the heart at `pos`, making it avoid hazards but not fire.
    pub fn set_transient(&self, pos: BlockPos) {
        self.set_home_pos(pos);
        let mut malus = self.mob_base.pathfinding_malus().lock();
        malus.set(PathType::Damaging, HAZARD_MALUS);
        malus.set(PathType::PowderSnow, HAZARD_MALUS);
        malus.set(PathType::Lava, HAZARD_MALUS);
        malus.set(PathType::Fire, FIRE_MALUS);
        malus.set(PathType::FireInNeighbor, FIRE_MALUS);
    }

    /// Hunts `player` after it caught the creaking's eye.
    pub fn activate(&self, player: &Arc<Player>) {
        self.living_base.brain().set_memory(
            &memory::ATTACK_TARGET,
            LivingEntityHandle::from(PlayerHandle::new(Arc::clone(player))),
        );
        self.game_event(&vanilla_game_events::ENTITY_ACTION);
        self.make_sound(Some(&sound_events::ENTITY_CREAKING_ACTIVATE));
        self.set_is_active(true);
    }

    /// Stops hunting once no player is around.
    pub fn deactivate(&self) {
        self.living_base
            .brain()
            .erase_memory(&memory::ATTACK_TARGET);
        self.game_event(&vanilla_game_events::ENTITY_ACTION);
        self.make_sound(Some(&sound_events::ENTITY_CREAKING_DEACTIVATE));
        self.set_is_active(false);
    }

    /// Whether the creaking may move this tick: it freezes while a player that could
    /// be its target looks at it, and a watcher within activation range activates it.
    fn check_can_move(&self) -> bool {
        let players = self
            .living_base
            .brain()
            .get_memory(&memory::NEAREST_PLAYERS);
        let active = self.is_active();
        let Some(players) = players else {
            if active {
                self.deactivate();
            }
            return true;
        };

        let mut has_potential_target = false;
        for player in players.iter() {
            if !Mob::can_attack(self, player.player().as_ref())
                || self.is_allied_to(player.player().as_ref())
            {
                continue;
            }

            has_potential_target = true;
            if (active && !Self::player_not_wearing_disguise_item(player))
                || !self.is_looked_at_by(player)
            {
                continue;
            }
            if active {
                return false;
            }
            if player.distance_to_sqr(self.position()) < ACTIVATION_RANGE_SQ {
                self.activate(player.player());
                return false;
            }
        }

        if !has_potential_target && active {
            self.deactivate();
        }
        true
    }

    /// Vanilla `LivingEntity.PLAYER_NOT_WEARING_DISGUISE_ITEM`.
    fn player_not_wearing_disguise_item(player: &Player) -> bool {
        let mut disguised = false;
        player.with_equipment_slot(EquipmentSlot::Head, &mut |helmet: &ItemStack| {
            disguised = helmet.item().has_tag(&ItemTag::GAZE_DISGUISE_EQUIPMENT);
        });
        !disguised
    }

    fn is_looked_at_by(&self, player: &Player) -> bool {
        let y = self.position().y;
        let eye_y = self.get_eye_y();
        let gaze_heights = [
            eye_y,
            y + LOWER_GAZE_HEIGHT_SCALE * f64::from(LivingEntity::get_scale(self)),
            f64::midpoint(eye_y, y),
        ];
        self.is_looking_at_me(player, LOOKED_AT_CONE_SIZE, false, true, &gaze_heights)
    }

    /// Whether a nearby player's eyes have stayed inside the creaking for too long
    /// (vanilla `playerIsStuckInYou`); the heart then despawns it.
    pub fn player_is_stuck_in_you(&self) -> bool {
        let mut timers = self.timers.lock();
        let Some(players) = self
            .living_base
            .brain()
            .get_memory(&memory::NEAREST_PLAYERS)
        else {
            timers.player_stuck_counter = 0;
            return false;
        };

        let own_box = self.bounding_box();
        for player in players.iter() {
            let position = player.position();
            if own_box.contains(DVec3::new(position.x, player.get_eye_y(), position.z)) {
                timers.player_stuck_counter += 1;
                return timers.player_stuck_counter > MAX_PLAYER_STUCK_COUNTER;
            }
        }

        timers.player_stuck_counter = 0;
        false
    }

    /// Records who is to blame for `source` and returns the responsible player.
    fn blame_source_for_damage(
        &self,
        world: &World,
        source: &DamageSource,
    ) -> Option<SharedEntity> {
        self.resolve_mob_responsible_for_damage(source);
        self.resolve_player_responsible_for_damage(source);
        self.living_base.last_hurt_by_player(world)
    }

    /// Calls `f` with the creaking heart at `home_pos` if it counts this creaking as its
    /// protector.
    fn with_protecting_heart<R>(
        &self,
        home_pos: BlockPos,
        f: impl FnOnce(&CreakingHeartBlockEntity) -> R,
    ) -> Option<R> {
        let block_entity = self.level()?.get_block_entity(home_pos)?;
        let heart = block_entity.downcast_ref::<CreakingHeartBlockEntity>()?;
        heart.is_protector(self).then(|| f(heart))
    }

    /// Crumbles into particles and disappears (vanilla `tearDown`).
    pub fn tear_down(&self) {
        if let Some(world) = self.level() {
            let bounding_box = self.bounding_box();
            let center = bounding_box.center();
            let spread = DVec3::new(
                bounding_box.width(),
                bounding_box.height(),
                bounding_box.depth(),
            ) * TEAR_DOWN_PARTICLE_SPREAD;
            world.send_particles(
                Self::crumble_particle(vanilla_blocks::PALE_OAK_WOOD.default_state()),
                center,
                TEAR_DOWN_WOOD_PARTICLES,
                spread,
                TEAR_DOWN_PARTICLE_SPEED,
            );
            world.send_particles(
                Self::crumble_particle(vanilla_blocks::CREAKING_HEART.default_state().set_value(
                    &BlockStateProperties::CREAKING_HEART_STATE,
                    CreakingHeartState::Awake,
                )),
                center,
                TEAR_DOWN_HEART_PARTICLES,
                spread,
                TEAR_DOWN_PARTICLE_SPEED,
            );
        }

        self.make_sound(self.death_sound());
        self.set_removed(RemovalReason::Discarded);
    }

    fn crumble_particle(state: BlockStateId) -> ParticleData {
        ParticleData::new(
            &vanilla_particle_types::BLOCK_CRUMBLE,
            BlockParticleOption::new(state),
        )
    }

    /// Dies to `source` and twitches; the heart calls this before tearing it down.
    pub fn creaking_death_effects(&self, source: &DamageSource) {
        if let Some(world) = self.level() {
            self.blame_source_for_damage(&world, source);
        }
        self.die(source);
        self.make_sound(Some(&sound_events::ENTITY_CREAKING_TWITCH));
    }
}

impl Entity for CreakingEntity {
    fn is_hard_collision_relevant(&self) -> bool {
        false
    }

    fn base(&self) -> &EntityBase {
        &self.base
    }

    fn entity_type(&self) -> EntityTypeRef {
        self.entity_type
    }

    fn tick(self: Arc<Self>) {
        if let Some(home_pos) = self.home_pos()
            && self.with_protecting_heart(home_pos, |_| ()).is_none()
        {
            self.set_health(0.0);
        }

        let entity: SharedEntity = Arc::<Self>::clone(&self);
        self.tick_living_entity(&entity);
    }

    fn base_tick(&self) {
        Mob::base_tick_mob(self);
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

    fn max_up_step(&self) -> f32 {
        self.attributes()
            .lock()
            .get_value(vanilla_attributes::STEP_HEIGHT)
            .unwrap_or(f64::from(DEFAULT_STEP_HEIGHT)) as f32
    }

    fn is_pushable(&self) -> bool {
        self.default_is_pushable() && self.can_move()
    }

    fn push_impulse(&self, impulse: DVec3) {
        if self.can_move() {
            self.default_push_impulse(impulse);
        }
    }

    fn fire_immune(&self) -> bool {
        self.is_heart_bound() || self.entity_type.fire_immune
    }

    fn can_use_portal(&self, ignore_passenger: bool) -> bool {
        !self.is_heart_bound() && self.default_can_use_portal(ignore_passenger)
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

    fn play_step_sound(&self, _pos: BlockPos, _block_state: BlockStateId) {
        self.play_sound(
            &sound_events::ENTITY_CREAKING_STEP,
            STEP_SOUND_VOLUME,
            STEP_SOUND_PITCH,
        );
    }

    fn save_additional(&self, nbt: &mut NbtCompound) {
        self.save_mob(nbt);
        if let Some(home_pos) = self.home_pos() {
            nbt.insert(
                "home_pos",
                NbtTag::IntArray(vec![home_pos.x(), home_pos.y(), home_pos.z()]),
            );
        }
    }

    fn load_additional(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.load_mob(nbt);
        if let Some([x, y, z]) = nbt
            .int_array("home_pos")
            .and_then(|pos| <[i32; 3]>::try_from(pos).ok())
        {
            self.set_transient(BlockPos::new(x, y, z));
        }
    }
}

impl LivingEntity for CreakingEntity {
    fn living_base(&self) -> &LivingEntityBase {
        &self.living_base
    }

    fn get_health(&self) -> f32 {
        *self.entity_data.lock().living_entity().health.get()
    }

    fn set_health(&self, health: f32) {
        let max_health = self.get_max_health();
        let clamped = health.clamp(0.0, max_health);
        self.entity_data
            .lock()
            .living_entity_mut()
            .health
            .set(clamped);
    }

    fn hurt_server(&self, world: &World, source: &DamageSource, amount: f32) -> bool {
        let Some(home_pos) = self.home_pos() else {
            return self.default_hurt_server(world, source, amount);
        };
        if source.bypasses_invulnerability() {
            return self.default_hurt_server(world, source, amount);
        }

        if self.is_invulnerable_to(world, source)
            || self.timers.lock().invulnerability_animation_remaining_ticks > 0
            || self.is_dead_or_dying()
        {
            return false;
        }

        let responsible_player = self.blame_source_for_damage(world, source);
        let hit_by_entity = source
            .direct_entity()
            .is_some_and(|entity| entity.is_living_entity() || entity.as_projectile().is_some());
        if !hit_by_entity && responsible_player.is_none() {
            return false;
        }

        self.timers.lock().invulnerability_animation_remaining_ticks =
            INVULNERABILITY_ANIMATION_DURATION;
        self.broadcast_entity_event(EntityStatus::Shake);
        self.game_event(&vanilla_game_events::ENTITY_ACTION);
        self.with_protecting_heart(home_pos, |heart| {
            if responsible_player.is_some() {
                heart.creaking_hurt();
            }
            self.play_hurt_sound(source);
        });
        true
    }

    fn hurt_sound(&self, source: &DamageSource) -> Option<SoundEventRef> {
        if self.is_heart_bound() {
            Some(&sound_events::ENTITY_CREAKING_SWAY)
        } else {
            Monster::hurt_sound_monster(self, source)
        }
    }

    fn death_sound(&self) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_CREAKING_DEATH)
    }

    fn should_drop_experience(&self) -> bool {
        Monster::should_drop_experience_monster(self)
    }

    fn should_drop_loot(&self, world: &World) -> bool {
        Monster::should_drop_loot_monster(self, world)
    }

    fn knockback(&self, power: f64, xd: f64, zd: f64) {
        if self.can_move() {
            self.default_knockback(power, xd, zd);
        }
    }

    fn tick_death(&self) {
        if !self.is_heart_bound() || !self.is_tearing_down() {
            self.default_tick_death();
            return;
        }

        let death_time = self.living_base.increment_death_time();
        if death_time > TWITCH_DEATH_DURATION && !self.is_removed() {
            self.tear_down();
        }
    }

    fn server_ai_step(&self, entity: &SharedEntity) {
        Mob::mob_server_ai_step(self, entity);
    }

    fn ai_step(&self, entity: &SharedEntity) -> Option<MoveResult> {
        {
            let mut timers = self.timers.lock();
            if timers.invulnerability_animation_remaining_ticks > 0 {
                timers.invulnerability_animation_remaining_ticks -= 1;
            }
            if timers.attack_animation_remaining_ticks > 0 {
                timers.attack_animation_remaining_ticks -= 1;
            }
        }

        let can_move = self.can_move();
        let now_can_move = self.check_can_move();
        if now_can_move != can_move {
            self.game_event(&vanilla_game_events::ENTITY_ACTION);
            if now_can_move {
                self.make_sound(Some(&sound_events::ENTITY_CREAKING_UNFREEZE));
            } else {
                self.stop_in_place();
                self.make_sound(Some(&sound_events::ENTITY_CREAKING_FREEZE));
            }
        }
        self.entity_data.lock().can_move.set(now_can_move);

        Monster::monster_ai_step(self, entity)
    }
}

impl Mob for CreakingEntity {
    fn mob_base(&self) -> &MobBase {
        &self.mob_base
    }

    fn mob_flags(&self) -> i8 {
        *self.entity_data.lock().mob().mob_flags.get()
    }

    fn set_mob_flags(&self, flags: i8) {
        self.entity_data.lock().mob_mut().mob_flags.set(flags);
    }

    /// Vanilla `getTarget` reads the brain's attack target.
    fn target(&self) -> Option<SharedEntity> {
        let target = self
            .living_base
            .brain()
            .get_memory(&memory::ATTACK_TARGET)?;
        let living = target.living()?;
        self.is_valid_target(living)
            .then(|| Arc::clone(target.entity()))
    }

    fn custom_server_ai_step(&self, entity: &SharedEntity) {
        if let Some(world) = self.level() {
            self.living_base.brain().tick(&world, entity);
        }
        CreakingAi::update_activity(self);
    }

    fn pathfinding_home(&self) -> Option<BlockPos> {
        self.home_pos()
    }

    fn tick_path_navigation(&self) {
        if self.can_move() {
            PathfinderMob::tick_pathfinder_path_navigation(self);
        }
    }

    fn tick_move_control(&self) {
        if self.can_move() {
            self.mob_tick_move_control();
        }
    }

    fn tick_look_control(&self) {
        if self.can_move() {
            self.mob_tick_look_control();
        }
    }

    fn tick_jump_control(&self) {
        if self.can_move() {
            let jumping = self.mob_base.controls().lock().jump_control.tick();
            self.set_jumping(jumping);
        } else {
            self.set_jumping(false);
        }
    }

    fn tick_body_rotation_control(&self) {
        if self.can_move() {
            self.mob_tick_body_rotation_control();
        }
    }

    fn do_hurt_target(&self, entity: &SharedEntity, world: &World, target: &SharedEntity) -> bool {
        if !target.is_living_entity() {
            return false;
        }

        self.timers.lock().attack_animation_remaining_ticks = ATTACK_ANIMATION_DURATION;
        self.broadcast_entity_event(EntityStatus::StartAttacking);
        do_hurt_target_default(self, entity, world, target)
    }

    fn play_attack_sound(&self) {
        self.make_sound(Some(&sound_events::ENTITY_CREAKING_ATTACK));
    }

    fn ambient_sound(&self) -> Option<SoundEventRef> {
        if self.is_active() {
            None
        } else {
            Some(&sound_events::ENTITY_CREAKING_AMBIENT)
        }
    }
}

impl Monster for CreakingEntity {}

impl PathfinderMob for CreakingEntity {
    fn get_walk_target_value_in(&self, _pos: BlockPos, _level: &dyn LevelReader) -> f32 {
        0.0
    }
}
