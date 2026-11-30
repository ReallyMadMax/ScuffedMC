//! Vanilla `AbstractCubeMob`, the base of slimes and magma cubes: ageable mobs that hop
//! in a chosen direction, hurt what they bump into and split into smaller cubes on death.
//!
//! VANILLA CLIENT-LOCAL: the squish animation (`squish`, `targetSquish`,
//! `decreaseSquish`) and the landing particles only drive client rendering.

use std::mem;
use std::sync::Arc;

use glam::DVec3;
use rand::RngExt as _;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_registry::entity_type::EntityDimensions;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::{sound_events, vanilla_attributes, vanilla_damage_types, vanilla_entities};
use steel_utils::locks::SyncMutex;
use steel_utils::nbt::NbtValueInput as _;

use crate::enchantment_helper::{self, EnchantmentPostAttackContext};
use crate::entity::ai::control::CubeMobMoveControl;
use crate::entity::ai::goal::{
    CubeMobFloatGoal, CubeMobKeepOnJumpingGoal, CubeMobRandomDirectionGoal,
};
use crate::entity::damage::DamageSource;
use crate::entity::{
    AgeableMob, ConversionParams, ConversionType, Entity, EntitySpawnReason, LivingEntity, Mob,
    MobBase, PathfinderMob, SharedEntity, SpawnGroupData,
};
use crate::world::{DifficultyInstance, ServerLevelAccessor};

/// The smallest cube size.
pub const MIN_SIZE: i32 = 1;
/// The largest cube size.
pub const MAX_SIZE: i32 = 127;
const SIZE_TAG: &str = "Size";
const WAS_ON_GROUND_TAG: &str = "wasOnGround";
const HEALTH_TAG: &str = "Health";
/// Vanilla `setSize`: the base movement speed is this, plus [`MOVEMENT_SPEED_PER_SIZE`]
/// per size.
const BASE_MOVEMENT_SPEED: f32 = 0.2;
const MOVEMENT_SPEED_PER_SIZE: f32 = 0.1;
/// Vanilla `onSyncedDataUpdated`: a cube resized in water splashes once in this many.
const RESIZE_SPLASH_CHANCE: i32 = 20;
/// Vanilla `getJumpDelay`: ticks between hops before mob-specific scaling.
const MIN_JUMP_DELAY: i32 = 10;
const JUMP_DELAY_SPREAD: i32 = 20;
/// Vanilla `getSplitCount`: a dying cube splits into two to four smaller ones.
const MIN_SPLIT_COUNT: i32 = 2;
const SPLIT_COUNT_SPREAD: i32 = 3;
/// Split cubes spawn this far above the dying one.
const SPLIT_Y_OFFSET: f64 = 0.5;
const FULL_TURN_DEGREES: f32 = 360.0;
/// Vanilla `getSoundVolume`: volume per size.
const SOUND_VOLUME_PER_SIZE: f32 = 0.4;
/// Pitch spread of the squish, jump and attack sounds.
const SOUND_PITCH_SPREAD: f32 = 0.2;
const SOUND_PITCH: f32 = 1.0;
/// Vanilla `tick`: the landing squish's pitch is divided by this.
const SQUISH_PITCH_DIVISOR: f32 = 0.8;
/// Vanilla `getSoundPitch`: tiny cubes squeak higher, larger ones lower.
const TINY_PITCH_ADJUSTER: f32 = 1.4;
const LARGE_PITCH_ADJUSTER: f32 = 0.8;
const ATTACK_SOUND_VOLUME: f32 = 1.0;
/// Vanilla `getPassengerAttachmentPoint`: riders sink this far into the top per size.
const PASSENGER_SINK_PER_SIZE: f64 = 0.015_625;
/// Vanilla `setSpawnSize`: sizes are `1 << scale` for a scale below this...
const SPAWN_SIZE_SCALES: i32 = 3;
/// ...bumped up one, short of the largest, with this chance times the difficulty's
/// special multiplier.
const SPAWN_SIZE_BUMP_CHANCE: f32 = 0.5;

/// Runtime state every cube mob shares.
pub struct CubeMobBase {
    move_control: SyncMutex<CubeMobMoveControl>,
    was_on_ground: SyncMutex<bool>,
}

impl CubeMobBase {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            move_control: SyncMutex::new(CubeMobMoveControl::new()),
            was_on_ground: SyncMutex::new(false),
        }
    }

    /// Registers the goals every cube mob has (vanilla `AbstractCubeMob.registerGoals`);
    /// the attack and targeting goals are each cube's own.
    pub(crate) fn register_goals(mob_base: &MobBase) {
        let mut goal_selector = mob_base.goal_selector().lock();
        goal_selector.add_goal(1, CubeMobFloatGoal::new(mob_base));
        goal_selector.add_goal(4, CubeMobRandomDirectionGoal::new());
        goal_selector.add_goal(5, CubeMobKeepOnJumpingGoal::new());
    }

    /// The direction and hop timer the cube moves by.
    pub const fn move_control(&self) -> &SyncMutex<CubeMobMoveControl> {
        &self.move_control
    }

    /// Whether the cube stood on the ground at the end of its last tick.
    #[must_use]
    pub fn was_on_ground(&self) -> bool {
        *self.was_on_ground.lock()
    }
}

impl Default for CubeMobBase {
    fn default() -> Self {
        Self::new()
    }
}

/// A cube mob (vanilla `AbstractCubeMob`).
///
/// Concrete cubes delegate their `Entity`, `LivingEntity` and `Mob` hooks to the
/// `_cube_mob` methods here.
pub trait AbstractCubeMob: AgeableMob + PathfinderMob {
    /// Returns the shared cube mob state.
    fn cube_mob_base(&self) -> &CubeMobBase;

    /// The cube size, where [`MIN_SIZE`] is the smallest.
    fn size(&self) -> i32;

    /// Writes the synced size (vanilla `ID_SIZE`).
    fn set_synced_size(&self, size: i32);

    /// The sound of each hop.
    fn jump_sound(&self) -> SoundEventRef;

    /// The sound of landing.
    fn squish_sound(&self) -> SoundEventRef;

    /// Resizes the cube, clamped to [`MIN_SIZE`]..=[`MAX_SIZE`], and scales its health and
    /// speed; `update_health` also heals it to full.
    fn set_size(&self, size: i32, update_health: bool) {
        self.default_set_size(size, update_health);
    }

    /// The default implementation of [`Self::set_size`] when not overridden.
    fn default_set_size(&self, size: i32, update_health: bool) {
        let actual_size = size.clamp(MIN_SIZE, MAX_SIZE);
        let previous_size = self.size();
        self.set_synced_size(actual_size);
        if previous_size != actual_size {
            // Vanilla `onSyncedDataUpdated(ID_SIZE)`, which runs as the value changes.
            self.refresh_dimensions();
            let y_head_rot = self.y_head_rot();
            self.base().set_y_rot(y_head_rot);
            self.set_y_body_rot(y_head_rot);
            if self.is_in_water() && rand::random_range(0..RESIZE_SPLASH_CHANCE) == 0 {
                self.do_water_splash_effect();
            }
        }
        self.refresh_dimensions();
        self.set_cube_mob_health(actual_size);
        self.attributes().lock().set_base_value(
            vanilla_attributes::MOVEMENT_SPEED,
            f64::from(BASE_MOVEMENT_SPEED + MOVEMENT_SPEED_PER_SIZE * actual_size as f32),
        );
        if update_health {
            self.set_health(self.get_max_health());
        }
    }

    /// Sets the maximum health for `size`: its square.
    fn set_cube_mob_health(&self, size: i32) {
        self.attributes()
            .lock()
            .set_base_value(vanilla_attributes::MAX_HEALTH, f64::from(size * size));
    }

    /// Whether this is a smallest cube.
    fn is_tiny(&self) -> bool {
        self.size() <= MIN_SIZE
    }

    /// Ticks to wait before the next hop.
    fn jump_delay(&self) -> i32 {
        self.default_jump_delay()
    }

    /// The default implementation of [`Self::jump_delay`] when not overridden.
    fn default_jump_delay(&self) -> i32 {
        rand::random_range(0..JUMP_DELAY_SPREAD) + MIN_JUMP_DELAY
    }

    /// How many smaller cubes this one splits into.
    fn split_count(&self) -> i32 {
        MIN_SPLIT_COUNT + rand::random_range(0..SPLIT_COUNT_SPREAD)
    }

    /// Sizes a freshly split `cube` and moves it to its offset from this one.
    fn set_up_split_cube(&self, cube: &dyn AbstractCubeMob, half_size: i32, xd: f32, zd: f32) {
        cube.set_size(half_size, true);
        let position = self.position();
        let split_position = DVec3::new(
            position.x + f64::from(xd),
            position.y + SPLIT_Y_OFFSET,
            position.z + f64::from(zd),
        );
        // The split cube is already in the world, so unlike vanilla's `snapTo` the move
        // can fail; it then stays where this cube is.
        if let Err(error) = cube.try_set_position(split_position) {
            log::debug!("split cube stays at its parent: {error}");
        }
        cube.set_rotation((rand::random::<f32>() * FULL_TURN_DEGREES, 0.0));
        cube.set_old_position_to_current();
    }

    /// Whether bumping into a player or iron golem hurts it.
    fn can_deal_damage(&self) -> bool {
        !self.is_tiny() && self.is_effective_ai()
    }

    /// The damage of each hit.
    fn attack_damage(&self) -> f32 {
        self.default_attack_damage()
    }

    /// The default implementation of [`Self::attack_damage`] when not overridden.
    fn default_attack_damage(&self) -> f32 {
        self.attributes()
            .lock()
            .required_value(vanilla_attributes::ATTACK_DAMAGE) as f32
    }

    /// Whether hopping plays [`Self::jump_sound`].
    fn do_play_jump_sound(&self) -> bool {
        self.size() > 0
    }

    /// The pitch of the jump sound.
    fn sound_pitch(&self) -> f32 {
        let pitch_adjuster = if self.is_tiny() {
            TINY_PITCH_ADJUSTER
        } else {
            LARGE_PITCH_ADJUSTER
        };
        random_pitch() * pitch_adjuster
    }

    /// Hits `target` as `attacker`, this cube shared as the world holds it, when it is
    /// alive, in reach and in sight (vanilla `dealDamage`).
    fn deal_damage(&self, attacker: &SharedEntity, target: &SharedEntity) {
        let Some(world) = self.level() else {
            return;
        };
        let Some(target_living) = target.as_living_entity() else {
            return;
        };
        // TODO: Also require vanilla `doTeamsAllowDamage(target)` once entities have teams.
        if !LivingEntity::is_alive(self)
            || !self.is_within_melee_attack_range(target_living)
            || !self.has_line_of_sight(target.as_ref())
        {
            return;
        }
        let damage_source =
            DamageSource::direct(&vanilla_damage_types::MOB_ATTACK, Arc::clone(attacker));
        if target.hurt(&world, &damage_source, self.attack_damage()) {
            self.play_sound(
                &sound_events::ENTITY_SLIME_ATTACK,
                ATTACK_SOUND_VOLUME,
                random_pitch(),
            );
            let context = EnchantmentPostAttackContext::new(target, &damage_source);
            enchantment_helper::do_post_attack_effects(&world, target.as_ref(), &context);
        }
    }

    /// Vanilla `push`: besides being pushed, bumping into an iron golem hurts it.
    fn push_entity_cube_mob(&self, entity: &dyn Entity) {
        self.default_push_entity(entity);
        if entity.entity_type() != &vanilla_entities::IRON_GOLEM || !self.can_deal_damage() {
            return;
        }
        let Some(world) = self.level() else {
            return;
        };
        if let (Some(attacker), Some(target)) = (
            world.get_entity_by_id(self.id()),
            world.get_entity_by_id(entity.id()),
        ) {
            self.deal_damage(&attacker, &target);
        }
    }

    /// Vanilla `getSoundVolume`.
    fn sound_volume_cube_mob(&self) -> f32 {
        SOUND_VOLUME_PER_SIZE * self.size() as f32
    }

    /// Vanilla `getDimensions`: the type's size scaled by the cube size, then by the
    /// scale attribute.
    fn dimensions_cube_mob(&self) -> EntityDimensions {
        let dimensions = self.entity_type().dimensions;
        if self.entity_type().fixed {
            return dimensions;
        }
        dimensions
            .scale(self.size() as f32)
            .scale(LivingEntity::get_scale(self))
    }

    /// Vanilla `refreshDimensions`: it refreshes, then restores the position, undoing the
    /// fudge out of blocks a grown entity would otherwise get.
    fn refresh_dimensions_cube_mob(&self) {
        let pose = self.pose();
        self.base()
            .set_pose_and_dimensions(pose, self.dimensions_for_pose(pose));
    }

    /// Vanilla `getPassengerAttachmentPoint`: riders sit in the top of the cube.
    fn passenger_attachment_point_cube_mob(&self) -> DVec3 {
        let height = f64::from(self.base().dimensions().height);
        let scale = f64::from(LivingEntity::get_scale(self) * self.get_age_scale());
        DVec3::new(
            0.0,
            height - PASSENGER_SINK_PER_SIZE * f64::from(self.size()) * scale,
            0.0,
        )
    }

    /// Vanilla `jumpFromGround`: the jump power replaces the vertical speed outright.
    fn jump_from_ground_cube_mob(&self, jump_power: f32) {
        let movement = self.velocity();
        self.set_velocity(DVec3::new(movement.x, f64::from(jump_power), movement.z));
        self.mark_velocity_sync();
    }

    /// The landing half of vanilla `tick`, run after the living tick: landing squishes.
    fn tick_cube_mob(&self) {
        let on_ground = self.on_ground();
        let was_on_ground =
            mem::replace(&mut *self.cube_mob_base().was_on_ground.lock(), on_ground);
        if on_ground && !was_on_ground {
            self.play_sound(
                self.squish_sound(),
                self.sound_volume(),
                random_pitch() / SQUISH_PITCH_DIVISOR,
            );
        }
    }

    /// The splitting half of vanilla `remove`: a dying cube larger than the smallest
    /// leaves smaller ones behind. Concrete cubes call it from `set_removed` before the
    /// default removal.
    fn split_cube_mob(&self)
    where
        Self: Sized,
    {
        let size = self.size();
        if size <= MIN_SIZE || !self.is_dead_or_dying() {
            return;
        }
        let x_z_cube_spawn_offset = self.dimensions_for_pose(self.pose()).width / 2.0;
        let half_size = size / 2;
        let params = ConversionParams {
            conversion_type: ConversionType::SplitOnDeath,
            keep_equipment: false,
            preserve_can_pick_up_loot: false,
        };
        // TODO: Join the split cubes to this cube's team once conversions carry teams.
        for i in 0..self.split_count() {
            let xd = ((i % 2) as f32 - 0.5) * x_z_cube_spawn_offset;
            let zd = ((i / 2) as f32 - 0.5) * x_z_cube_spawn_offset;
            let _split = self.convert_to(
                self.entity_type(),
                params,
                Some(&|mob: &dyn Mob| {
                    if let Some(cube) = mob.as_cube_mob() {
                        self.set_up_split_cube(cube, half_size, xd, zd);
                    }
                }),
            );
        }
    }

    /// Vanilla `AbstractCubeMob.finalizeSpawn`: the ageable spawn, then a random size.
    fn finalize_spawn_cube_mob(
        &self,
        level: &dyn ServerLevelAccessor,
        difficulty: DifficultyInstance,
        spawn_reason: EntitySpawnReason,
        group_data: Option<SpawnGroupData>,
    ) -> Option<SpawnGroupData> {
        let group_data =
            self.finalize_spawn_ageable_mob(level, difficulty, spawn_reason, group_data);
        self.set_spawn_size(difficulty);
        group_data
    }

    /// Picks a size of 1, 2 or 4, larger more often on harder local difficulty.
    fn set_spawn_size(&self, difficulty: DifficultyInstance) {
        let mut random = rand::rng();
        let mut size_scale = random.random_range(0..SPAWN_SIZE_SCALES);
        if size_scale < SPAWN_SIZE_SCALES - 1
            && random.random::<f32>() < SPAWN_SIZE_BUMP_CHANCE * difficulty.special_multiplier()
        {
            size_scale += 1;
        }
        self.set_size(1 << size_scale, true);
    }

    /// Saves the cube's own fields, after the mob and ageable fields.
    fn save_cube_mob(&self, nbt: &mut NbtCompound) {
        nbt.insert(SIZE_TAG, self.size() - 1);
        nbt.insert(
            WAS_ON_GROUND_TAG,
            i8::from(self.cube_mob_base().was_on_ground()),
        );
    }

    /// Loads the cube's own fields.
    ///
    /// Vanilla sizes the cube before `LivingEntity` reads the saved attributes and health,
    /// so those win over what the size sets; Steel loads them first, so this reads them
    /// again in vanilla's order.
    fn load_cube_mob(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.set_size(nbt.int_value(SIZE_TAG).unwrap_or(0) + 1, false);
        self.attributes().lock().load_vanilla_nbt(nbt);
        self.set_health(
            nbt.float_value(HEALTH_TAG)
                .unwrap_or_else(|| self.get_max_health()),
        );
        *self.cube_mob_base().was_on_ground.lock() = nbt
            .byte_value(WAS_ON_GROUND_TAG)
            .is_some_and(|value| value != 0);
    }
}

/// Vanilla's `(nextFloat() - nextFloat()) * 0.2F + 1.0F`.
fn random_pitch() -> f32 {
    (rand::random::<f32>() - rand::random::<f32>()) * SOUND_PITCH_SPREAD + SOUND_PITCH
}
