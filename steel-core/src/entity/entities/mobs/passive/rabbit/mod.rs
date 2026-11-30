//! Vanilla `Rabbit`: a hopping animal that raids carrot farms, flees players, wolves and
//! monsters, and in its evil variant (the killer bunny) attacks them instead.
//!
//! VANILLA CLIENT-LOCAL: the hop and head-tilt animation states, sprint particles and the
//! leash offset only matter to the client.

mod controls;
mod goals;
#[cfg(test)]
mod tests;

use std::sync::{Arc, Weak};

use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_macros::entity_behavior;
use steel_protocol::packets::game::SoundSource;
use steel_registry::RabbitVariant;
use steel_registry::biome::BiomeRef;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::data_components::vanilla_components::RABBIT_VARIANT;
use steel_registry::entity_data::EntityPose;
use steel_registry::entity_type::{EntityDimensions, EntityTypeRef};
use steel_registry::item_stack::ItemStack;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_biome_tags::BiomeTag;
use steel_registry::vanilla_block_tags::BlockTag;
use steel_registry::vanilla_entity_data::RabbitEntityData;
use steel_registry::vanilla_item_tags::ItemTag;
use steel_registry::{REGISTRY, TaggedRegistryExt as _, sound_events, vanilla_attributes};
use steel_utils::entity_events::EntityStatus;
use steel_utils::locks::SyncMutex;
use steel_utils::nbt::NbtValueInput as _;
use steel_utils::random::Random;
use steel_utils::random::legacy_random::LegacyRandom;
use steel_utils::translations;
use steel_utils::types::InteractionHand;
use steel_utils::{Downcast as _, DowncastType, DowncastTypeKey, Identifier};

use crate::behavior::InteractionResult;
use crate::entity::ai::goal::{
    BreedGoal, ClimbOnTopOfPowderSnowGoal, FloatGoal, HurtByTargetGoal, LookAtPlayerGoal,
    MeleeAttackGoal, NearestAttackableTargetGoal, TemptGoal, WaterAvoidingRandomStrollGoal,
};
use crate::entity::ai::navigation::path_move_target;
use crate::entity::attribute::{AttributeModifier, AttributeModifierOperation};
use crate::entity::damage::DamageSource;
use crate::entity::entities::WolfEntity;
use crate::entity::{
    AgeableMob, AgeableMobBase, AgeableMobGroupData, Animal, AnimalBase, DefaultEntityPush, Entity,
    EntityBase, EntityBaseLoad, EntitySpawnReason, EntitySyncedData, LivingEntity,
    LivingEntityBase, Mob, MobBase, PathfinderMob, SharedEntity, SpawnGroupData, SpawnRule,
    sync_dirty_mob_effects,
};
use crate::physics::MoveResult;
use crate::player::Player;
use crate::world::{DifficultyInstance, ServerLevelAccessor, World};
use controls::RabbitMoveControl;
use goals::{RabbitAvoidEntityGoal, RabbitPanicGoal, RaidGardenGoal};

const RABBIT_TYPE_TAG: &str = "RabbitType";
const MORE_CARROT_TICKS_TAG: &str = "MoreCarrotTicks";
/// Vanilla `BABY_DIMENSIONS`.
const BABY_DIMENSIONS: EntityDimensions = EntityDimensions::new(0.24, 0.4, 0.39);

/// Vanilla `getRandomRabbitVariant` rolls out of this many...
const VARIANT_ROLL_BOUND: i32 = 100;
/// ...giving white rabbits below this in snowy biomes, white splotched ones otherwise...
const WHITE_BELOW: i32 = 80;
/// ...and elsewhere brown rabbits below this, salt and pepper ones below the next, black
/// ones otherwise.
const BROWN_BELOW: i32 = 50;
const SALT_BELOW: i32 = 90;
/// Vanilla `getBreedOffspring`: one baby in this many gets a wild coat for its biome.
const WILD_COAT_CHANCE: i32 = 20;

/// Vanilla `Rabbit.registerGoals` priorities and speeds.
const FLOAT_PRIORITY: i32 = 1;
const CLIMB_POWDER_SNOW_PRIORITY: i32 = 1;
const PANIC_PRIORITY: i32 = 1;
/// Vanilla `FLEE_SPEED_MOD`: how fast a rabbit panics and flees.
const FLEE_SPEED: f64 = 2.2;
const BREED_PRIORITY: i32 = 2;
/// Vanilla `BREED_SPEED_MOD`.
const BREED_SPEED: f64 = 0.8;
const TEMPT_PRIORITY: i32 = 3;
const TEMPT_SPEED: f64 = 1.0;
const AVOID_PRIORITY: i32 = 4;
const RAID_GARDEN_PRIORITY: i32 = 5;
const STROLL_PRIORITY: i32 = 6;
/// Vanilla `STROLL_SPEED_MOD`.
const STROLL_SPEED: f64 = 0.6;
const LOOK_AT_PLAYER_PRIORITY: i32 = 11;
const LOOK_AT_PLAYER_DISTANCE: f64 = 10.0;

/// Vanilla `getJumpPower`: hop this high at walking speed, lower when strolling, higher
/// up a step, as a fraction of vanilla's `0.42F` jump strength...
const JUMP_POWER: f32 = 0.3;
const STROLL_JUMP_POWER: f32 = 0.2;
const CLIMB_JUMP_POWER: f32 = 0.5;
const DEFAULT_JUMP_STRENGTH: f32 = 0.42;
/// ...strolling at or below this speed...
const STROLL_JUMP_SPEED: f64 = 0.6;
/// ...climbing when the next spot is more than this above the rabbit.
const CLIMB_HEIGHT: f64 = 0.5;
/// Vanilla `jumpFromGround`: a rabbit hopping from nearly standing still (below this
/// horizontal speed, squared) pushes off forward and up, less so as a baby.
const STANDING_HOP_SPEED_SQR: f64 = 0.01;
const STANDING_HOP_PUSH: f32 = 0.1;
const STANDING_HOP_UP: f64 = 1.5;
const BABY_STANDING_HOP_UP: f64 = 0.5;
/// Vanilla `setJumping`'s jump sound pitch: the usual spread, lowered.
const JUMP_SOUND_PITCH_SPREAD: f32 = 0.2;
const JUMP_SOUND_PITCH_SCALE: f32 = 0.8;

/// Vanilla `EVIL_ARMOR_VALUE`.
const EVIL_ARMOR: f64 = 8.0;
/// Vanilla `EVIL_ATTACK_POWER_INCREMENT`, applied under `EVIL_ATTACK_POWER_MODIFIER`.
const EVIL_ATTACK_POWER_INCREMENT: f64 = 5.0;
const EVIL_ATTACK_POWER_MODIFIER: Identifier = Identifier::vanilla_static("evil");
/// Vanilla `setVariant(EVIL)` goal priorities and the attack's speed.
const EVIL_ATTACK_PRIORITY: i32 = 4;
const EVIL_ATTACK_SPEED: f64 = 1.4;
const EVIL_HURT_BY_PRIORITY: i32 = 1;
const EVIL_PLAYER_TARGET_PRIORITY: i32 = 2;
/// Vanilla `playAttackSound`'s volume and pitch spread around 1.
const ATTACK_SOUND_VOLUME: f32 = 1.0;
const ATTACK_SOUND_PITCH_SPREAD: f32 = 0.2;

/// Vanilla `Rabbit.RabbitGroupData`: a natural spawn group of rabbits sharing one variant.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RabbitGroupData {
    /// Vanilla `super(1.0F)`: every group member after the first is a baby.
    ageable: AgeableMobGroupData,
    variant: RabbitVariant,
}

impl RabbitGroupData {
    /// Vanilla `AgeableMobGroupData(1.0F)`'s baby chance.
    const BABY_SPAWN_CHANCE: f32 = 1.0;

    const fn new(variant: RabbitVariant) -> Self {
        Self {
            ageable: AgeableMobGroupData::with_baby_spawn_chance(Self::BABY_SPAWN_CHANCE),
            variant,
        }
    }

    /// The group's shared variant.
    #[must_use]
    pub const fn variant(&self) -> RabbitVariant {
        self.variant
    }

    /// The group's ageable part.
    pub(crate) const fn ageable_mut(&mut self) -> &mut AgeableMobGroupData {
        &mut self.ageable
    }
}

/// Rabbit state kept outside the synced data.
struct RabbitState {
    /// Ticks the rabbit waits after eating a carrot before raiding again.
    more_carrot_ticks: i32,
    jump_ticks: i32,
    jump_duration: i32,
    was_on_ground: bool,
    /// Ticks the landed rabbit rests before its next hop.
    jump_delay_ticks: i32,
    /// Vanilla `RabbitMoveControl.nextJumpSpeed`: the speed of the next hop.
    next_jump_speed: f64,
}

/// A rabbit.
#[entity_behavior(class = "Rabbit", spawn_rule)]
pub struct RabbitEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    ageable_base: AgeableMobBase,
    animal_base: AnimalBase,
    entity_data: SyncMutex<RabbitEntityData>,
    state: SyncMutex<RabbitState>,
}

// SAFETY: The owner-scoped type key uniquely identifies RabbitEntity.
unsafe impl DowncastType for RabbitEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/rabbit");
}

impl RabbitEntity {
    /// Vanilla `Rabbit.checkRabbitSpawnRules`: on lit grass, snow or sand.
    pub(crate) const SPAWN_RULE: SpawnRule = |_entity_type, level, _spawn_reason, pos, _random| {
        level
            .get_block_state(pos.below())
            .get_block()
            .has_tag(&BlockTag::RABBITS_SPAWNABLE_ON)
            && <Self as Animal>::is_bright_enough_to_spawn(level, pos)
    };

    /// Creates a new rabbit.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Loads a saved rabbit.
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
        Self::register_goals(&mob_base);
        let mut entity_data = RabbitEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);
        let rabbit = Self {
            base,
            entity_type,
            living_base,
            mob_base,
            ageable_base: AgeableMobBase::new(),
            animal_base: AnimalBase::new(),
            entity_data: SyncMutex::new(entity_data),
            state: SyncMutex::new(RabbitState {
                more_carrot_ticks: 0,
                jump_ticks: 0,
                jump_duration: 0,
                was_on_ground: false,
                jump_delay_ticks: 0,
                next_jump_speed: 0.0,
            }),
        };
        rabbit.set_speed_modifier(0.0);
        rabbit
    }

    fn register_goals(mob_base: &MobBase) {
        let mut goal_selector = mob_base.goal_selector().lock();
        goal_selector.add_goal(FLOAT_PRIORITY, FloatGoal::new(mob_base));
        goal_selector.add_goal(
            CLIMB_POWDER_SNOW_PRIORITY,
            ClimbOnTopOfPowderSnowGoal::new(),
        );
        goal_selector.add_goal(PANIC_PRIORITY, RabbitPanicGoal::new(FLEE_SPEED));
        goal_selector.add_goal(BREED_PRIORITY, BreedGoal::new(BREED_SPEED));
        goal_selector.add_goal(
            TEMPT_PRIORITY,
            TemptGoal::new(TEMPT_SPEED, Self::is_rabbit_food, false),
        );
        goal_selector.add_goal(AVOID_PRIORITY, RabbitAvoidEntityGoal::players());
        goal_selector.add_goal(AVOID_PRIORITY, RabbitAvoidEntityGoal::wolves());
        goal_selector.add_goal(AVOID_PRIORITY, RabbitAvoidEntityGoal::monsters());
        goal_selector.add_goal(RAID_GARDEN_PRIORITY, RaidGardenGoal::new());
        goal_selector.add_goal(
            STROLL_PRIORITY,
            WaterAvoidingRandomStrollGoal::new(STROLL_SPEED),
        );
        goal_selector.add_goal(
            LOOK_AT_PLAYER_PRIORITY,
            LookAtPlayerGoal::new(LOOK_AT_PLAYER_DISTANCE),
        );
    }

    fn runtime_random() -> LegacyRandom {
        LegacyRandom::from_seed(rand::random())
    }

    /// The rabbit's coat, or the killer bunny.
    #[must_use]
    pub fn variant(&self) -> RabbitVariant {
        RabbitVariant::by_id(*self.entity_data.lock().variant_type.get())
    }

    /// Sets the rabbit's variant. The killer bunny gets armor, a stronger bite, a name and
    /// goals to hunt players; each call adds those goals anew, as in vanilla. Becoming any
    /// other variant takes only the bite back.
    pub fn set_variant(&self, variant: RabbitVariant) {
        if variant == RabbitVariant::Evil {
            self.arm_killer_bunny();
        } else {
            self.attributes().lock().remove_modifier(
                vanilla_attributes::ATTACK_DAMAGE,
                &EVIL_ATTACK_POWER_MODIFIER,
            );
        }
        self.entity_data.lock().variant_type.set(variant.id());
    }

    fn arm_killer_bunny(&self) {
        {
            let mut attributes = self.attributes().lock();
            attributes.set_base_value(vanilla_attributes::ARMOR, EVIL_ARMOR);
            attributes.set_modifier(
                vanilla_attributes::ATTACK_DAMAGE,
                AttributeModifier {
                    id: EVIL_ATTACK_POWER_MODIFIER,
                    amount: EVIL_ATTACK_POWER_INCREMENT,
                    operation: AttributeModifierOperation::AddValue,
                },
                false,
            );
        }
        self.mob_base.goal_selector().lock().add_goal(
            EVIL_ATTACK_PRIORITY,
            MeleeAttackGoal::new(EVIL_ATTACK_SPEED, true),
        );
        {
            let mut target_selector = self.mob_base.target_selector().lock();
            target_selector.add_goal(
                EVIL_HURT_BY_PRIORITY,
                HurtByTargetGoal::new().set_alert_others([]),
            );
            target_selector.add_goal(
                EVIL_PLAYER_TARGET_PRIORITY,
                NearestAttackableTargetGoal::new_for_players(true, |_, _| true),
            );
            target_selector.add_goal(
                EVIL_PLAYER_TARGET_PRIORITY,
                NearestAttackableTargetGoal::new(true, |target, _| {
                    target.downcast_ref::<WolfEntity>().is_some()
                }),
            );
        }
        if self.custom_name().is_none() {
            self.set_custom_name(Some(
                translations::ENTITY_MINECRAFT_KILLER_BUNNY
                    .msg()
                    .component(),
            ));
        }
    }

    /// Vanilla `getRandomRabbitVariant`: the coat a wild rabbit of `biome` has.
    pub(crate) fn random_variant(
        biome: Option<BiomeRef>,
        random: &mut impl Random,
    ) -> RabbitVariant {
        let roll = random.next_i32_bounded(VARIANT_ROLL_BOUND);
        if biome.is_some_and(|biome| biome.has_tag(&BiomeTag::SPAWNS_WHITE_RABBITS)) {
            if roll < WHITE_BELOW {
                RabbitVariant::White
            } else {
                RabbitVariant::WhiteSplotched
            }
        } else if biome.is_some_and(|biome| biome.has_tag(&BiomeTag::SPAWNS_GOLD_RABBITS)) {
            RabbitVariant::Gold
        } else if roll < BROWN_BELOW {
            RabbitVariant::Brown
        } else if roll < SALT_BELOW {
            RabbitVariant::Salt
        } else {
            RabbitVariant::Black
        }
    }

    /// Vanilla `getBreedOffspring`'s coat: usually a parent's, the partner's on a coin flip
    /// when it is a rabbit, and one in [`WILD_COAT_CHANCE`] times the `wild` coat of the
    /// biome.
    pub(crate) fn breed_variant(
        own: RabbitVariant,
        partner: Option<RabbitVariant>,
        wild: RabbitVariant,
        random: &mut impl Random,
    ) -> RabbitVariant {
        if random.next_i32_bounded(WILD_COAT_CHANCE) == 0 {
            return wild;
        }
        match partner {
            Some(partner) if random.next_bool() => partner,
            _ => own,
        }
    }

    pub(crate) fn more_carrot_ticks(&self) -> i32 {
        self.state.lock().more_carrot_ticks
    }

    pub(crate) fn set_more_carrot_ticks(&self, ticks: i32) {
        self.state.lock().more_carrot_ticks = ticks;
    }

    /// Whether the rabbit's carrot cooldown has run out.
    fn wants_more_food(&self) -> bool {
        self.more_carrot_ticks() <= 0
    }

    fn next_jump_speed(&self) -> f64 {
        self.state.lock().next_jump_speed
    }

    fn set_next_jump_speed(&self, speed: f64) {
        self.state.lock().next_jump_speed = speed;
    }

    fn is_rabbit_food(item_stack: &ItemStack) -> bool {
        REGISTRY
            .items
            .is_in_tag(item_stack.item(), &ItemTag::RABBIT_FOOD)
    }
}

impl DefaultEntityPush for RabbitEntity {}

impl Entity for RabbitEntity {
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
            BABY_DIMENSIONS.scale(scale)
        } else if self.entity_type.fixed {
            self.entity_type.dimensions
        } else {
            self.entity_type.dimensions.scale(scale)
        }
    }

    fn apply_implicit_item_components(&self, item_stack: &ItemStack) {
        if let Some(variant) = item_stack.get(RABBIT_VARIANT) {
            self.set_variant(*variant);
        }
    }

    fn synced_data(&self) -> Option<&dyn EntitySyncedData> {
        Some(&self.entity_data)
    }

    fn update_data_before_sync(&self) {
        sync_dirty_mob_effects(&self.living_base, &self.entity_data);
    }

    fn sound_source(&self) -> SoundSource {
        if self.variant() == RabbitVariant::Evil {
            SoundSource::Hostile
        } else {
            SoundSource::Neutral
        }
    }

    /// Vanilla stores the type under its legacy numeric codec.
    fn save_additional(&self, nbt: &mut NbtCompound) {
        self.save_mob(nbt);
        self.save_ageable_mob(nbt);
        self.save_animal(nbt);
        nbt.insert(RABBIT_TYPE_TAG, self.variant().id());
        nbt.insert(MORE_CARROT_TICKS_TAG, self.more_carrot_ticks());
    }

    fn load_additional(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.load_mob(nbt);
        self.load_ageable_mob(nbt);
        self.load_animal(nbt);
        self.set_variant(
            nbt.int_value(RABBIT_TYPE_TAG)
                .map_or(RabbitVariant::Brown, RabbitVariant::by_id),
        );
        self.set_more_carrot_ticks(nbt.int_value(MORE_CARROT_TICKS_TAG).unwrap_or(0));
    }
}

impl LivingEntity for RabbitEntity {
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

    fn hurt_sound(&self, _source: &DamageSource) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_RABBIT_HURT)
    }

    fn death_sound(&self) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_RABBIT_DEATH)
    }

    /// Vanilla `Rabbit.setJumping`: every hop starts with the jump sound.
    fn set_jumping(&self, jumping: bool) {
        self.living_base.set_jumping(jumping);
        if jumping {
            let pitch = ((rand::random::<f32>() - rand::random::<f32>()) * JUMP_SOUND_PITCH_SPREAD
                + 1.0)
                * JUMP_SOUND_PITCH_SCALE;
            self.play_sound(
                &sound_events::ENTITY_RABBIT_JUMP,
                self.sound_volume(),
                pitch,
            );
        }
    }

    fn get_jump_power(&self) -> f32 {
        let (speed, wanted_y) = {
            let controls = self.mob_base.controls().lock();
            (
                controls.move_control.speed_modifier(),
                controls.move_control.wanted_position().y,
            )
        };
        let mut jump_power = if speed <= STROLL_JUMP_SPEED {
            STROLL_JUMP_POWER
        } else {
            JUMP_POWER
        };
        let width = self.base().dimensions().width;
        let climbing_path = self
            .mob_base
            .navigation()
            .lock()
            .path()
            .filter(|path| !path.is_done())
            .and_then(|path| path_move_target(path, width))
            .is_some_and(|next| next.y > self.position().y + CLIMB_HEIGHT);
        if climbing_path {
            jump_power = CLIMB_JUMP_POWER;
        }
        if self.horizontal_collision()
            || self.is_jumping() && wanted_y > self.position().y + CLIMB_HEIGHT
        {
            jump_power = CLIMB_JUMP_POWER;
        }
        self.get_jump_power_with_multiplier(jump_power / DEFAULT_JUMP_STRENGTH)
    }

    fn jump_from_ground(&self) {
        self.default_jump_from_ground();
        let speed = self
            .mob_base
            .controls()
            .lock()
            .move_control
            .speed_modifier();
        if speed > 0.0 {
            let velocity = self.velocity();
            if velocity.x.mul_add(velocity.x, velocity.z * velocity.z) < STANDING_HOP_SPEED_SQR {
                let up = if AgeableMob::is_baby(self) {
                    BABY_STANDING_HOP_UP
                } else {
                    STANDING_HOP_UP
                };
                self.move_relative(STANDING_HOP_PUSH, DVec3::new(0.0, up, 1.0));
            }
        }
        self.broadcast_entity_event(EntityStatus::Jump);
    }

    fn server_ai_step(&self, entity: &SharedEntity) {
        Mob::mob_server_ai_step(self, entity);
    }

    fn ai_step(&self, entity: &SharedEntity) -> Option<MoveResult> {
        let result = Mob::mob_ai_step(self, entity);
        AgeableMob::tick_ageable_mob(self);
        Animal::tick_animal_love(self);
        self.tick_jump_duration();
        result
    }
}

impl AgeableMob for RabbitEntity {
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

    /// Vanilla `Rabbit.getBreedOffspring`: the wild coat is rolled from the level's random
    /// first, then the parent's coat from the rabbit's own; Steel draws both from its
    /// runtime random.
    fn get_breed_offspring(
        &self,
        world: &Arc<World>,
        partner: &dyn AgeableMob,
    ) -> Option<SharedEntity> {
        let offspring = self.create_breed_offspring(world)?;
        let Some(baby) = offspring.downcast_ref::<Self>() else {
            log::error!("rabbit breeding created a {}", offspring.entity_type().key);
            return None;
        };
        let mut random = Self::runtime_random();
        let wild = Self::random_variant(world.biome_at(self.block_position()), &mut random);
        let partner_variant = partner.downcast_ref::<Self>().map(Self::variant);
        baby.set_variant(Self::breed_variant(
            self.variant(),
            partner_variant,
            wild,
            &mut random,
        ));
        Some(offspring)
    }
}

impl Animal for RabbitEntity {
    fn animal_base(&self) -> &AnimalBase {
        &self.animal_base
    }

    fn is_food(&self, item_stack: &ItemStack) -> bool {
        Self::is_rabbit_food(item_stack)
    }
}

impl Mob for RabbitEntity {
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

    /// Vanilla `Rabbit.customServerAiStep` replaces `Animal`'s without calling it; the
    /// love reset it skips also runs in `Animal.aiStep`.
    fn custom_server_ai_step(&self, _entity: &SharedEntity) {
        self.tick_hopping();
    }

    fn tick_move_control(&self) {
        RabbitMoveControl::tick(self);
    }

    /// Vanilla `RabbitJumpControl.tick`: a wanted jump starts a hop.
    fn tick_jump_control(&self) {
        let jump = self.mob_base.controls().lock().jump_control.tick();
        if jump {
            self.start_jumping();
        }
    }

    fn set_wanted_position(&self, position: DVec3, speed_modifier: f64) {
        if let Some(vehicle) = self.controlled_mob_vehicle()
            && let Some(mob) = vehicle.as_mob()
        {
            mob.set_wanted_position(position, speed_modifier);
            return;
        }
        RabbitMoveControl::set_wanted_position(self, position, speed_modifier);
    }

    fn ambient_sound(&self) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_RABBIT_AMBIENT)
    }

    fn play_attack_sound(&self) {
        if self.variant() == RabbitVariant::Evil {
            let pitch =
                1.0 + (rand::random::<f32>() - rand::random::<f32>()) * ATTACK_SOUND_PITCH_SPREAD;
            self.play_sound(
                &sound_events::ENTITY_RABBIT_ATTACK,
                ATTACK_SOUND_VOLUME,
                pitch,
            );
        }
    }

    /// Vanilla `Rabbit.finalizeSpawn`: a natural group shares the first member's coat for
    /// its biome, though each member still rolls one.
    fn finalize_spawn(
        &self,
        level: &dyn ServerLevelAccessor,
        difficulty: DifficultyInstance,
        spawn_reason: EntitySpawnReason,
        group_data: Option<SpawnGroupData>,
    ) -> Option<SpawnGroupData> {
        let rolled = Self::random_variant(
            level.biome_at(self.block_position()),
            &mut Self::runtime_random(),
        );
        let group = match group_data {
            Some(SpawnGroupData::Rabbit(group)) => group,
            _ => RabbitGroupData::new(rolled),
        };
        self.set_variant(group.variant());
        self.finalize_spawn_ageable_mob(
            level,
            difficulty,
            spawn_reason,
            Some(SpawnGroupData::Rabbit(group)),
        )
    }

    fn mob_interact(&self, player: &Player, hand: InteractionHand) -> InteractionResult {
        Animal::mob_interact_animal(self, player, hand)
    }
}

impl PathfinderMob for RabbitEntity {}
