//! Vanilla `Camel`: a tall, always-tamed mount for two that sits down, stands up slowly,
//! dashes instead of jumping and eats cactus. Its AI runs on a brain.
//!
//! Vanilla `CamelHusk` subclasses it; both share the [`Camel`] trait and the
//! `camel_entity!` glue.

mod ai;
mod camel_husk;
mod glue;

use std::sync::{Arc, Weak};

use ai::CamelAi;
pub use camel_husk::CamelHuskEntity;
use glam::DVec3;
use glue::camel_entity;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_macros::entity_behavior;
use steel_math::trig;
use steel_protocol::packets::game::SoundSource;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::entity_data::EntityPose;
use steel_registry::entity_type::{EntityDimensions, EntityTypeRef};
use steel_registry::item_stack::ItemStack;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_block_tags::BlockTag;
use steel_registry::vanilla_entity_data::CamelEntityData;
use steel_registry::vanilla_item_tags::ItemTag;
use steel_registry::{
    REGISTRY, TaggedRegistryExt, sound_events, vanilla_attributes, vanilla_entities,
    vanilla_game_events, vanilla_items,
};
use steel_utils::locks::SyncMutex;
use steel_utils::nbt::NbtValueInput as _;
use steel_utils::types::InteractionHand;
use steel_utils::{BlockStateId, DowncastType, DowncastTypeKey, WorldAabb};

use crate::behavior::InteractionResult;
use crate::entity::abstract_horse::{equippable_equip_sound, held_item, jittered_pitch};
use crate::entity::ai::brain::BrainProvider;
use crate::entity::ai::brain::sensing::SensorType;
use crate::entity::{
    AbstractHorse, AbstractHorseBase, AgeableMob, AgeableMobBase, Animal, AnimalBase, ENTITIES,
    Entity, EntityBase, EntityBaseLoad, EntitySpawnReason, LivingEntity, LivingEntityBase, Mob,
    MobBase, PathfinderMob, SharedEntity, SpawnGroupData, SpawnRule,
};
use crate::inventory::equipment::EquipmentSlot;
use crate::physics::{WorldCollisionProvider, has_block_collision};
use crate::player::Player;
use crate::world::{DifficultyInstance, ServerLevelAccessor, World};

/// Vanilla `BABY_SCALE`, the camel's `getAgeScale` for calves.
const BABY_AGE_SCALE: f32 = 0.6;
/// Vanilla `DASH_COOLDOWN_TICKS`.
const DASH_COOLDOWN_TICKS: i32 = 55;
/// Vanilla `tick`: a dash ends on landing once the cooldown dropped below this.
const DASH_END_COOLDOWN: i32 = 50;
/// Vanilla `MAX_HEAD_Y_ROT`.
const MAX_HEAD_Y_ROT: f32 = 30.0;
/// Vanilla `RUNNING_SPEED_BONUS`: sprinting riders add this to the speed.
const RUNNING_SPEED_BONUS: f32 = 0.1;
/// Vanilla `DASH_VERTICAL_MOMENTUM`.
const DASH_VERTICAL_MOMENTUM: f32 = 1.4285;
/// Vanilla `DASH_HORIZONTAL_MOMENTUM`.
const DASH_HORIZONTAL_MOMENTUM: f32 = 22.2222;
/// Vanilla `SITDOWN_DURATION_TICKS`.
const SITDOWN_DURATION_TICKS: i64 = 40;
/// Vanilla `STANDUP_DURATION_TICKS`.
const STANDUP_DURATION_TICKS: i64 = 52;
/// Vanilla `SITTING_HEIGHT_DIFFERENCE`.
const SITTING_HEIGHT_DIFFERENCE: f32 = 1.43;
/// Vanilla `BABY_STANDING_DIMENSIONS`.
const BABY_STANDING_DIMENSIONS: EntityDimensions = EntityDimensions::new(0.95, 1.4, 1.38);
/// Vanilla `BABY_SITTING_DIMENSIONS`.
const BABY_SITTING_DIMENSIONS: EntityDimensions = EntityDimensions::new(0.95, 0.425, 0.41);
/// Vanilla `ADULT_SITTING_DIMENSIONS`' eye height.
const ADULT_SITTING_EYE_HEIGHT: f32 = 0.845;
/// Vanilla `handleEating`: health a cactus restores.
const CACTUS_HEAL: f32 = 2.0;
/// Vanilla `handleEating`: seconds a calf grows per cactus.
const CACTUS_AGE_UP_SECONDS: i32 = 10;
/// Vanilla `mobInteract`: a camel seats this many players.
const MAX_PLAYER_RIDERS: usize = 2;
/// Vanilla `canAddPassenger`: it accepts a passenger while it carries at most this many.
const MAX_PASSENGERS_BEFORE_ADDING: usize = 2;
/// Vanilla eating sounds: the pitch varies by up to this much each way.
const EATING_PITCH_SPREAD: f32 = 0.2;
/// Vanilla `getPassengerAttachmentPoint`: the driver sits this far forward...
const DRIVER_SEAT_OFFSET: f32 = 0.5;
/// ...a second rider this far back...
const BACK_SEAT_OFFSET: f32 = -0.7;
/// ...and animal riders this much further forward.
const ANIMAL_RIDER_SEAT_SHIFT: f32 = 0.2;
/// Vanilla `getPassengerAttachmentPoint`: where a removed camel holds its riders.
const REMOVED_SEAT_HEIGHT: f64 = 0.01;
/// Vanilla `getBodyAnchorAnimationYOffset`: the seat sits this far below a calf's top...
const BABY_SIT_Y_OFFSET: f64 = 0.093_75;
/// ...and this far below an adult's.
const ADULT_SIT_Y_OFFSET: f64 = 0.375;
/// Vanilla `getBodyAnchorAnimationYOffset`: the seat's lowest point above the floor.
const SEAT_BOTTOM_HEIGHT: f32 = 0.2;
/// Vanilla `getBodyAnchorAnimationYOffset`: the sitting animation's turning tick...
const SITTING_HALF_POINT: f32 = 28.0;
/// ...and how far the front and back seats flex on the way down...
const SITTING_FRONT_FLEX: f32 = 0.5;
const SITTING_BACK_FLEX: f32 = 0.1;
/// ...the standing animation's turning ticks for the front and back seats...
const STANDING_FRONT_HALF_POINT: f32 = 24.0;
const STANDING_BACK_HALF_POINT: f32 = 32.0;
/// ...and how far they flex on the way up.
const STANDING_FRONT_FLEX: f32 = 0.6;
const STANDING_BACK_FLEX: f32 = 0.35;

/// The sounds a kind of camel makes (vanilla's `get*Sound` and `playStepSound`).
pub struct CamelSounds {
    /// Vanilla `getAmbientSound`.
    pub ambient: SoundEventRef,
    /// Vanilla `getHurtSound`.
    pub hurt: SoundEventRef,
    /// Vanilla `getDeathSound`.
    pub death: SoundEventRef,
    /// Vanilla `playStepSound` off sand...
    pub step: SoundEventRef,
    /// ...on `#camel_sand_step_sound_blocks`...
    pub step_sand: SoundEventRef,
    /// ...and the volume of both.
    pub step_volume: f32,
    /// Vanilla `getDashingSound`.
    pub dash: SoundEventRef,
    /// Vanilla `getDashReadySound`.
    pub dash_ready: SoundEventRef,
    /// Vanilla `getEatingSound`.
    pub eat: SoundEventRef,
    /// Vanilla `getStandUpSound`.
    pub stand: SoundEventRef,
    /// Vanilla `getSitDownSound`.
    pub sit: SoundEventRef,
    /// Vanilla `getSaddleSound`.
    pub saddle: SoundEventRef,
}

/// The camel's sounds.
static CAMEL_SOUNDS: CamelSounds = CamelSounds {
    ambient: &sound_events::ENTITY_CAMEL_AMBIENT,
    hurt: &sound_events::ENTITY_CAMEL_HURT,
    death: &sound_events::ENTITY_CAMEL_DEATH,
    step: &sound_events::ENTITY_CAMEL_STEP,
    step_sand: &sound_events::ENTITY_CAMEL_STEP_SAND,
    step_volume: 1.0,
    dash: &sound_events::ENTITY_CAMEL_DASH,
    dash_ready: &sound_events::ENTITY_CAMEL_DASH_READY,
    eat: &sound_events::ENTITY_CAMEL_EAT,
    stand: &sound_events::ENTITY_CAMEL_STAND,
    sit: &sound_events::ENTITY_CAMEL_SIT,
    saddle: &sound_events::ENTITY_CAMEL_SADDLE,
};

static BRAIN_SENSORS: [SensorType<CamelEntity>; 4] = [
    SensorType::nearest_living_entities(),
    SensorType::hurt_by(),
    SensorType::food_temptations(),
    SensorType::nearest_adult(),
];
static BRAIN_PROVIDER: BrainProvider<CamelEntity> =
    BrainProvider::new(&BRAIN_SENSORS, CamelAi::activities);
/// Vanilla `CamelHusk` inherits the camel's brain.
static BRAIN_SENSORS_HUSK: [SensorType<CamelHuskEntity>; 4] = [
    SensorType::nearest_living_entities(),
    SensorType::hurt_by(),
    SensorType::food_temptations(),
    SensorType::nearest_adult(),
];
static BRAIN_PROVIDER_HUSK: BrainProvider<CamelHuskEntity> =
    BrainProvider::new(&BRAIN_SENSORS_HUSK, CamelAi::activities);

/// Vanilla `Mth.lerp`.
fn lerp(delta: f32, start: f32, end: f32) -> f32 {
    start + delta * (end - start)
}

/// Vanilla `Camel`, the logic camels and camel husks share.
///
/// The `camel_entity!` glue routes the `AbstractHorse` and entity hooks here; each kind
/// supplies its state, its sounds and the vanilla methods its class overrides.
pub trait Camel: AbstractHorse + PathfinderMob + DowncastType + Sized + 'static {
    /// Vanilla `dashCooldown`.
    fn dash_cooldown(&self) -> &SyncMutex<i32>;

    /// Runs `f` on the synced camel data.
    fn with_camel_data<R>(&self, f: impl FnOnce(&mut CamelEntityData) -> R) -> R;

    /// The sounds this kind makes.
    fn camel_sounds(&self) -> &'static CamelSounds {
        &CAMEL_SOUNDS
    }

    /// Vanilla `isFood`.
    fn camel_is_food(&self, item_stack: &ItemStack) -> bool {
        REGISTRY
            .items
            .is_in_tag(item_stack.item(), &ItemTag::CAMEL_FOOD)
    }

    /// Vanilla `Camel.canMate`: with another camel, both ready to parent.
    fn camel_can_mate(&self, partner: &dyn Animal) -> bool {
        partner.id() != self.id()
            && partner
                .as_abstract_horse()
                .filter(|_| is_camel_type(partner.entity_type()))
                .is_some_and(|partner| self.can_parent() && partner.can_parent())
    }

    /// Vanilla `Camel.getBreedOffspring`: a calf, without inherited attributes.
    fn camel_breed_offspring(
        &self,
        world: &Arc<World>,
        _partner: &dyn AgeableMob,
    ) -> Option<SharedEntity> {
        ENTITIES.create(
            &vanilla_entities::CAMEL,
            self.position(),
            Arc::downgrade(world),
        )
    }

    /// The brain's current game time, or zero outside a world.
    fn camel_game_time(&self) -> i64 {
        self.level().map_or(0, |world| world.game_time())
    }

    /// Vanilla `getLastPoseChangeTick`.
    fn last_pose_change_tick(&self) -> i64 {
        self.with_camel_data(|data| *data.last_pose_change_tick.get())
    }

    /// Vanilla `resetLastPoseChangeTick`.
    fn reset_last_pose_change_tick(&self, synced_pose_tick_time: i64) {
        self.with_camel_data(|data| data.last_pose_change_tick.set(synced_pose_tick_time));
    }

    /// Vanilla `resetLastPoseChangeTickToFullStand`: as if it stood up long ago.
    fn reset_last_pose_change_tick_to_full_stand(&self, current_time: i64) {
        self.reset_last_pose_change_tick((current_time - STANDUP_DURATION_TICKS - 1).max(0));
    }

    /// Vanilla `isCamelSitting`.
    fn is_camel_sitting(&self) -> bool {
        self.last_pose_change_tick() < 0
    }

    /// Vanilla `getPoseTime`: ticks since the last pose change.
    fn pose_time(&self) -> i64 {
        self.camel_game_time() - self.last_pose_change_tick().abs()
    }

    /// Vanilla `isInPoseTransition`.
    fn is_in_pose_transition(&self) -> bool {
        let duration = if self.is_camel_sitting() {
            SITDOWN_DURATION_TICKS
        } else {
            STANDUP_DURATION_TICKS
        };
        self.pose_time() < duration
    }

    /// Vanilla `refuseToMove`: seated or getting up or down.
    fn refuse_to_move(&self) -> bool {
        self.is_camel_sitting() || self.is_in_pose_transition()
    }

    /// Vanilla `sitDown`.
    fn sit_down(&self) {
        if self.is_camel_sitting() {
            return;
        }
        self.make_sound(Some(self.camel_sounds().sit));
        self.set_pose(EntityPose::Sitting);
        self.game_event(&vanilla_game_events::ENTITY_ACTION);
        self.reset_last_pose_change_tick(-self.camel_game_time());
    }

    /// Vanilla `standUp`.
    fn stand_up(&self) {
        if !self.is_camel_sitting() {
            return;
        }
        self.make_sound(Some(self.camel_sounds().stand));
        self.set_pose(EntityPose::Standing);
        self.game_event(&vanilla_game_events::ENTITY_ACTION);
        self.reset_last_pose_change_tick(self.camel_game_time());
    }

    /// Vanilla `standUpInstantly`.
    fn stand_up_instantly(&self) {
        self.set_pose(EntityPose::Standing);
        self.game_event(&vanilla_game_events::ENTITY_ACTION);
        self.reset_last_pose_change_tick_to_full_stand(self.camel_game_time());
    }

    /// Vanilla `wouldNotSuffocateAtTargetPose`: no block overlaps the box of `pose`.
    fn would_not_suffocate_at_target_pose(&self, pose: EntityPose) -> bool {
        let Some(world) = self.level() else {
            return false;
        };
        let dimensions = self.dimensions_for_pose(pose);
        let position = self.position();
        let half_width = f64::from(dimensions.width) / 2.0;
        let target = WorldAabb::new(
            position.x - half_width,
            position.y,
            position.z - half_width,
            position.x + half_width,
            position.y + f64::from(dimensions.height),
            position.z + half_width,
        );
        !has_block_collision(&WorldCollisionProvider::for_entity(&world, self), target)
    }

    /// Vanilla `canCamelChangePose`.
    fn can_camel_change_pose(&self) -> bool {
        self.would_not_suffocate_at_target_pose(if self.is_camel_sitting() {
            EntityPose::Standing
        } else {
            EntityPose::Sitting
        })
    }

    /// Vanilla `isDashing`.
    fn is_dashing(&self) -> bool {
        self.with_camel_data(|data| *data.dash.get())
    }

    /// Vanilla `setDashing`, with `onSyncedDataUpdated`: a new dash starts the
    /// cooldown unless one is already running.
    fn set_dashing(&self, dashing: bool) {
        let changed = self.with_camel_data(|data| {
            let changed = *data.dash.get() != dashing;
            data.dash.set(dashing);
            changed
        });
        if changed && !self.is_first_tick() {
            let mut cooldown = self.dash_cooldown().lock();
            if *cooldown == 0 {
                *cooldown = DASH_COOLDOWN_TICKS;
            }
        }
    }

    /// Vanilla `Camel.tick` after `super.tick()`: the dash, its cooldown, and standing up
    /// in water.
    fn tick_camel(&self) {
        if self.is_dashing()
            && *self.dash_cooldown().lock() < DASH_END_COOLDOWN
            && (self.on_ground() || self.is_in_liquid() || self.is_passenger())
        {
            self.set_dashing(false);
        }
        let dash_ready = {
            let mut cooldown = self.dash_cooldown().lock();
            if *cooldown > 0 {
                *cooldown -= 1;
                *cooldown == 0
            } else {
                false
            }
        };
        if dash_ready && let Some(world) = self.level() {
            world.play_sound_at(
                self.camel_sounds().dash_ready,
                SoundSource::Neutral,
                self.block_position().get_center(),
                1.0,
                1.0,
                None,
            );
        }
        // VANILLA CLIENT-LOCAL: `setupAnimationStates`.
        if self.refuse_to_move() {
            self.clamp_head_rotation_to_body();
        }
        if self.is_camel_sitting() && self.is_in_water() {
            self.stand_up_instantly();
        }
    }

    /// Vanilla `getBodyAnchorAnimationYOffset`: the seat height as the camel sits down
    /// or gets up.
    fn body_anchor_animation_y_offset(
        &self,
        is_front: bool,
        partial_ticks: f32,
        dimensions: EntityDimensions,
        scale: f32,
    ) -> f64 {
        let age_sit_y_offset = if AgeableMob::is_baby(self) {
            BABY_SIT_Y_OFFSET
        } else {
            ADULT_SIT_Y_OFFSET
        };
        let mut base_sit_offset = f64::from(dimensions.height) - age_sit_y_offset;
        let sitting_height_difference = scale * SITTING_HEIGHT_DIFFERENCE;
        let vertical_drop = sitting_height_difference - scale * SEAT_BOTTOM_HEIGHT;
        let bottom_point = sitting_height_difference - vertical_drop;
        let is_in_transition = self.is_in_pose_transition();
        let is_sitting = self.is_camel_sitting();
        if is_in_transition {
            let animation_duration = if is_sitting {
                SITDOWN_DURATION_TICKS
            } else {
                STANDUP_DURATION_TICKS
            } as f32;
            let (half_point, flex_point_offset) = if is_sitting {
                (
                    SITTING_HALF_POINT,
                    if is_front {
                        SITTING_FRONT_FLEX
                    } else {
                        SITTING_BACK_FLEX
                    },
                )
            } else if is_front {
                (STANDING_FRONT_HALF_POINT, STANDING_FRONT_FLEX)
            } else {
                (STANDING_BACK_HALF_POINT, STANDING_BACK_FLEX)
            };
            let pose_time =
                (self.pose_time() as f32 + partial_ticks).clamp(0.0, animation_duration);
            let is_first_part = pose_time < half_point;
            let part = if is_first_part {
                pose_time / half_point
            } else {
                (pose_time - half_point) / (animation_duration - half_point)
            };
            let flex_point = sitting_height_difference - flex_point_offset * vertical_drop;
            base_sit_offset += f64::from(if is_sitting {
                lerp(
                    part,
                    if is_first_part {
                        sitting_height_difference
                    } else {
                        flex_point
                    },
                    if is_first_part {
                        flex_point
                    } else {
                        bottom_point
                    },
                )
            } else {
                lerp(
                    part,
                    if is_first_part {
                        bottom_point - sitting_height_difference
                    } else {
                        bottom_point - flex_point
                    },
                    if is_first_part {
                        bottom_point - flex_point
                    } else {
                        0.0
                    },
                )
            });
        }
        if is_sitting && !is_in_transition {
            base_sit_offset += f64::from(bottom_point);
        }
        base_sit_offset
    }

    /// Vanilla `Camel.handleEating`: food heals, breeds and grows camels.
    fn handle_camel_eating(&self, player: &Player, item_stack: &ItemStack) -> bool {
        if !self.horse_is_food(item_stack) {
            return false;
        }
        let could_heal = self.get_health() < self.get_max_health();
        if could_heal {
            self.heal(CACTUS_HEAL);
        }
        let could_set_in_love = self.is_tamed() && self.get_age() == 0 && self.can_fall_in_love();
        if could_set_in_love {
            self.set_in_love(Some(player));
        }
        let could_age_up = self.can_age_up();
        if could_age_up {
            // VANILLA CLIENT-LOCAL: the happy villager particle.
            self.age_up(CACTUS_AGE_UP_SECONDS, false);
        }
        if !could_heal && !could_set_in_love && !could_age_up {
            return false;
        }
        if !self.is_silent()
            && let Some(world) = self.level()
        {
            world.play_sound_at(
                self.camel_sounds().eat,
                self.sound_source(),
                self.position(),
                1.0,
                jittered_pitch(EATING_PITCH_SPREAD),
                None,
            );
        }
        self.game_event(&vanilla_game_events::EAT);
        true
    }

    /// Vanilla `Camel.getDefaultDimensions`: sitting camels are lower.
    fn camel_default_dimensions(&self, pose: EntityPose) -> EntityDimensions {
        let baby = AgeableMob::is_baby(self);
        match (pose == EntityPose::Sitting, baby) {
            (true, true) => BABY_SITTING_DIMENSIONS,
            (true, false) => {
                let standing = self.entity_type().dimensions;
                EntityDimensions::new(
                    standing.width,
                    standing.height - SITTING_HEIGHT_DIFFERENCE,
                    ADULT_SITTING_EYE_HEIGHT,
                )
            }
            (false, true) => BABY_STANDING_DIMENSIONS,
            (false, false) => self.entity_type().dimensions,
        }
    }

    /// Vanilla `Camel.getAgeScale`.
    fn camel_age_scale(&self) -> f32 {
        if AgeableMob::is_baby(self) {
            BABY_AGE_SCALE
        } else {
            1.0
        }
    }

    /// Vanilla `Camel.playStepSound`: softer on sand.
    fn camel_step_sound(&self, block_state: BlockStateId) {
        let sounds = self.camel_sounds();
        let sound = if block_state
            .get_block()
            .has_tag(&BlockTag::CAMEL_SAND_STEP_SOUND_BLOCKS)
        {
            sounds.step_sand
        } else {
            sounds.step
        };
        self.play_sound(sound, sounds.step_volume, 1.0);
    }

    /// Vanilla `Camel.getEquipSound`.
    fn camel_equip_sound(&self, slot: EquipmentSlot, stack: &ItemStack) -> Option<SoundEventRef> {
        if slot == EquipmentSlot::Saddle {
            return Some(self.camel_sounds().saddle);
        }
        equippable_equip_sound(slot, stack)
    }

    /// Vanilla `Camel.mobInteract`.
    fn camel_mob_interact(&self, player: &Player, hand: InteractionHand) -> InteractionResult {
        let item_stack = held_item(player, hand);
        let baby = AgeableMob::is_baby(self);
        if player.is_secondary_use_active() && !baby {
            self.open_custom_inventory_screen(player);
            return InteractionResult::Success;
        }
        let result = self.interact_with_held_item(player, hand);
        if result.consumes_action() {
            return result;
        }
        if self.horse_is_food(&item_stack) {
            return self.fed_food(player, hand, &item_stack);
        }
        if self.passengers().len() < MAX_PLAYER_RIDERS && !baby {
            self.do_player_ride(player);
            return InteractionResult::Consume;
        }
        if baby && player.is_holding(&mut |item| item.is(&vanilla_items::GOLDEN_DANDELION)) {
            return Animal::mob_interact_animal(self, player, hand);
        }
        InteractionResult::Fail
    }

    /// Vanilla `Camel.finalizeSpawn`: it spawns standing.
    fn finalize_camel_spawn(
        &self,
        level: &dyn ServerLevelAccessor,
        difficulty: DifficultyInstance,
        spawn_reason: EntitySpawnReason,
        group_data: Option<SpawnGroupData>,
    ) -> Option<SpawnGroupData> {
        self.reset_last_pose_change_tick_to_full_stand(level.get_level().game_time());
        self.finalize_spawn_abstract_horse(level, difficulty, spawn_reason, group_data)
    }

    /// Vanilla `Camel.tickRidden`: urging a seated camel forward stands it up.
    fn tick_camel_ridden(&self, controller: &Player, ridden_input: DVec3) {
        self.tick_abstract_horse_ridden(controller, ridden_input);
        if controller.travel_input().forward() > 0.0
            && self.is_camel_sitting()
            && !self.is_in_pose_transition()
        {
            self.stand_up();
        }
    }

    /// Vanilla `Camel.getRiddenRotation`: a resting camel keeps its own.
    fn camel_ridden_rotation(&self, controller: &Player) -> (f32, f32) {
        if self.refuse_to_move() {
            let (yaw, pitch) = self.rotation();
            return (pitch, yaw);
        }
        self.abstract_horse_ridden_rotation(controller)
    }

    /// Vanilla `Camel.getRiddenInput`.
    fn camel_ridden_input(&self, controller: &Player) -> DVec3 {
        if self.refuse_to_move() {
            return DVec3::ZERO;
        }
        self.abstract_horse_ridden_input(controller)
    }

    /// Vanilla `Camel.getRiddenSpeed`: sprinting riders go faster while the dash is ready.
    fn camel_ridden_speed(&self, controller: &Player) -> f32 {
        let bonus = if controller.is_sprinting() && self.jump_cooldown() == 0 {
            RUNNING_SPEED_BONUS
        } else {
            0.0
        };
        self.attributes()
            .lock()
            .required_value(vanilla_attributes::MOVEMENT_SPEED) as f32
            + bonus
    }

    /// Vanilla `Camel.onPlayerJump`: only grounded, saddled camels with the dash ready.
    fn camel_on_player_jump(&self, jump_amount: i32) {
        if self.is_saddled() && *self.dash_cooldown().lock() <= 0 && self.on_ground() {
            self.queue_riders_jump(jump_amount);
        }
    }

    /// Vanilla `Camel.executeRidersJump`: a dash along the look direction.
    fn execute_camel_riders_jump(&self, amount: f32) {
        let jump_momentum = f64::from(self.get_jump_power());
        let speed = self
            .attributes()
            .lock()
            .required_value(vanilla_attributes::MOVEMENT_SPEED);
        let look = self.look_angle();
        let horizontal = DVec3::new(look.x, 0.0, look.z).normalize_or_zero()
            * (f64::from(DASH_HORIZONTAL_MOMENTUM * amount)
                * speed
                * f64::from(self.block_speed_factor()));
        let impulse = horizontal
            + DVec3::new(
                0.0,
                f64::from(DASH_VERTICAL_MOMENTUM * amount) * jump_momentum,
                0.0,
            );
        self.set_velocity(self.velocity() + impulse);
        *self.dash_cooldown().lock() = DASH_COOLDOWN_TICKS;
        self.set_dashing(true);
        self.mark_velocity_sync();
    }

    /// Vanilla `Camel.handleStartJump`: the rider charges a dash.
    fn handle_camel_start_jump(&self) {
        self.make_sound(Some(self.camel_sounds().dash));
        self.game_event(&vanilla_game_events::ENTITY_ACTION);
        self.set_dashing(true);
    }

    /// Vanilla `Camel.onElasticLeashPull`: a pulled camel gets up.
    fn camel_on_elastic_leash_pull(&self) {
        self.on_elastic_leash_pull_abstract_horse();
        if self.is_camel_sitting() && !self.is_in_pose_transition() && self.can_camel_change_pose()
        {
            self.stand_up();
        }
    }

    /// Vanilla `Camel.getPassengerAttachmentPoint`: the driver up front, a second rider
    /// behind, both following the sitting animation.
    fn camel_passenger_attachment_point(&self, passenger: &dyn Entity) -> DVec3 {
        let passengers = self.passengers();
        let index = passengers
            .iter()
            .position(|rider| rider.id() == passenger.id())
            .unwrap_or(0);
        let driver = index == 0;
        let scale = LivingEntity::get_scale(self) * self.horse_age_scale();
        let mut offset = DRIVER_SEAT_OFFSET;
        let height = if self.is_removed() {
            REMOVED_SEAT_HEIGHT
        } else {
            self.body_anchor_animation_y_offset(driver, 0.0, self.base().dimensions(), scale)
        };
        if passengers.len() > 1 {
            if !driver {
                offset = BACK_SEAT_OFFSET;
            }
            if passenger.is_animal() {
                offset += ANIMAL_RIDER_SEAT_SHIFT;
            }
        }
        let z = f64::from(offset * scale);
        let yaw = (-self.rotation().0).to_radians();
        let (sin, cos) = (f64::from(trig::sin(yaw)), f64::from(trig::cos(yaw)));
        DVec3::new(z * sin, height, z * cos)
    }

    /// Vanilla `Camel.addAdditionalSaveData`.
    fn save_camel(&self, nbt: &mut NbtCompound) {
        self.save_abstract_horse(nbt);
        nbt.insert("LastPoseTick", self.last_pose_change_tick());
    }

    /// Vanilla `Camel.readAdditionalSaveData`: a negative pose tick loads sitting.
    fn load_camel(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.load_abstract_horse(nbt);
        let pose_tick = nbt.long_value("LastPoseTick").unwrap_or(0);
        if pose_tick < 0 {
            self.set_pose(EntityPose::Sitting);
        }
        self.reset_last_pose_change_tick(pose_tick);
    }

    /// Vanilla `Camel.canAddPassenger`.
    fn camel_can_add_passenger(&self) -> bool {
        self.passengers().len() <= MAX_PASSENGERS_BEFORE_ADDING
    }

    /// Vanilla `CamelMoveControl.tick`: heading somewhere stands a free camel up.
    fn camel_wants_to_stand_for_move(&self) -> bool {
        !self.is_leashed()
            && self.is_camel_sitting()
            && !self.is_in_pose_transition()
            && self.can_camel_change_pose()
    }
}

/// Vanilla's `instanceof Camel`: camels and camel husks.
fn is_camel_type(entity_type: EntityTypeRef) -> bool {
    entity_type == &vanilla_entities::CAMEL || entity_type == &vanilla_entities::CAMEL_HUSK
}

/// A camel.
#[entity_behavior(class = "Camel", spawn_rule)]
pub struct CamelEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    ageable_base: AgeableMobBase,
    animal_base: AnimalBase,
    horse_base: AbstractHorseBase,
    /// Vanilla `dashCooldown`.
    dash_cooldown: SyncMutex<i32>,
    entity_data: SyncMutex<CamelEntityData>,
}

// SAFETY: This key is owned by Steel and uniquely identifies `CamelEntity`.
unsafe impl DowncastType for CamelEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/camel");
}

impl CamelEntity {
    /// Vanilla `checkCamelSpawnRules`: on lit sand.
    pub(crate) const SPAWN_RULE: SpawnRule = |_entity_type, level, _spawn_reason, pos, _random| {
        level
            .get_block_state(pos.below())
            .get_block()
            .has_tag(&BlockTag::CAMELS_SPAWNABLE_ON)
            && <Self as Animal>::is_bright_enough_to_spawn(level, pos)
    };

    /// Creates a new camel.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Creates a camel from saved base data.
    #[must_use]
    pub fn from_saved(entity_type: EntityTypeRef, load: EntityBaseLoad) -> Self {
        Self::new_with_base(
            EntityBase::from_load(load, entity_type.dimensions),
            entity_type,
        )
    }

    fn new_with_base(base: EntityBase, entity_type: EntityTypeRef) -> Self {
        let horse_base = AbstractHorseBase::new();
        let living_base = horse_base.new_living_base(entity_type);
        let mob_base = new_camel_mob_base();
        let mut entity_data = CamelEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);
        let camel = Self {
            base,
            entity_type,
            living_base,
            mob_base,
            ageable_base: AgeableMobBase::new(),
            animal_base: AnimalBase::new(),
            horse_base,
            dash_cooldown: SyncMutex::new(0),
            entity_data: SyncMutex::new(entity_data),
        };
        BRAIN_PROVIDER.make_brain(camel.living_base.brain());
        camel
    }
}

/// Vanilla `Camel`'s constructor and `createNavigation`: a floating navigation that
/// walks over fences. Vanilla `Camel.registerGoals` registers nothing: the brain
/// drives it.
fn new_camel_mob_base() -> MobBase {
    let mob_base = MobBase::new();
    AnimalBase::initialize_pathfinding_malus(&mob_base);
    {
        let mut navigation = mob_base.navigation().lock();
        navigation.set_can_float(true);
        navigation.set_can_walk_over_fences(true);
    }
    mob_base
}

impl Camel for CamelEntity {
    fn dash_cooldown(&self) -> &SyncMutex<i32> {
        &self.dash_cooldown
    }

    fn with_camel_data<R>(&self, f: impl FnOnce(&mut CamelEntityData) -> R) -> R {
        f(self.entity_data.lock().camel_mut())
    }
}

camel_entity! {
    CamelEntity;
    horse {}
    entity {}
    ageable {}
    mob {}
}

#[cfg(test)]
mod tests;
