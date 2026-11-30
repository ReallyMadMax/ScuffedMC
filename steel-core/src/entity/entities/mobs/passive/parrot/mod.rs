//! Vanilla `Parrot`: a jungle bird tamed with seeds and killed by cookies, which flies
//! after its owner, rides on the owner's shoulder and imitates nearby monsters.
//!
//! VANILLA CLIENT-LOCAL: dancing to a nearby jukebox (`setRecordPlayingNearby` is only
//! called by the client's level renderer, and `isPartyParrot` only read by its model), the
//! wing flap animation, the taming hearts and smoke, and the leash offset.

mod goals;
#[cfg(test)]
mod tests;

use std::sync::{Arc, Weak};

use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_macros::entity_behavior;
use steel_protocol::packets::game::SoundSource;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::data_components::vanilla_components::PARROT_VARIANT;
use steel_registry::entity_data::EntityPose;
use steel_registry::entity_type::{EntityDimensions, EntityTypeRef};
use steel_registry::item_stack::ItemStack;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_block_tags::BlockTag;
use steel_registry::vanilla_entity_data::ParrotEntityData;
use steel_registry::vanilla_item_tags::ItemTag;
use steel_registry::{
    ParrotVariant, REGISTRY, TaggedRegistryExt as _, sound_events, vanilla_attributes,
    vanilla_damage_types, vanilla_entities, vanilla_mob_effects,
};
use steel_utils::locks::SyncMutex;
use steel_utils::random::{Random as _, RandomSource};
use steel_utils::types::{Difficulty, GameType, InteractionHand};
use steel_utils::{BlockPos, BlockStateId, DowncastType, DowncastTypeKey, Identifier};
use uuid::Uuid;

use crate::behavior::InteractionResult;
use crate::entity::ai::control::FlyingMoveControl;
use crate::entity::ai::goal::{
    FloatGoal, FollowMobGoal, FollowOwnerGoal, LandOnOwnersShoulderGoal, LookAtPlayerGoal,
    SitWhenOrderedToGoal, TamableAnimalPanicGoal,
};
use crate::entity::ai::navigation::NavigationType;
use crate::entity::ai::path::PathType;
use crate::entity::damage::DamageSource;
use crate::entity::entity::compute_modified_friction;
use crate::entity::pushing::EntityPush;
use crate::entity::{
    AgeableMob, AgeableMobBase, AgeableMobGroupData, Animal, AnimalBase, Entity, EntityBase,
    EntityBaseLoad, EntityReference, EntitySpawnReason, EntitySyncedData, LivingEntity,
    LivingEntityBase, Mob, MobBase, MobEffectInstance, OwnableEntity, PathfinderMob, SharedEntity,
    ShoulderRidingBase, ShoulderRidingEntity, SpawnGroupData, SpawnRule, TamableAnimal,
    TamableAnimalBase, runtime_random, sync_dirty_mob_effects,
};
use crate::physics::MoveResult;
use crate::player::Player;
use crate::world::{DifficultyInstance, ServerLevelAccessor, World};
use goals::ParrotWanderGoal;

const TAG_VARIANT: &str = "Variant";
/// Vanilla `FlyingMoveControl(this, 10, false)`.
const MAX_TURN: i32 = 10;
const HOVERS_IN_PLACE: bool = false;
/// Vanilla `mobInteract`: one seed in this many tames a parrot.
const TAMING_CHANCE: i32 = 10;
/// Vanilla `mobInteract`: a cookie poisons for this many ticks...
const COOKIE_POISON_TICKS: i32 = 900;
/// ...then deals this much damage.
const COOKIE_DAMAGE: f32 = f32::MAX;
/// Vanilla `aiStep`: one tick in this many a parrot tries to imitate a nearby mob.
const IMITATE_CHANCE: i32 = 400;
/// Vanilla `imitateNearbyMobs`: half its tries look for mobs...
const IMITATE_SEARCH_CHANCE: i32 = 2;
/// ...this far around it...
const IMITATE_RANGE: f64 = 20.0;
/// ...and imitate one at this volume.
const IMITATE_VOLUME: f32 = 0.7;
/// Vanilla `getAmbient`: one call in this many imitates a random mob, unless peaceful.
const RANDOM_IMITATION_CHANCE: i32 = 1000;
/// Vanilla `getPitch`: pitches spread by up to this either way.
const PITCH_SPREAD: f32 = 0.2;
const EAT_SOUND_VOLUME: f32 = 1.0;
/// Vanilla `playStepSound` and `onFlap`.
const STEP_SOUND_VOLUME: f32 = 0.15;
const FLY_SOUND_VOLUME: f32 = 0.15;
const SOUND_PITCH: f32 = 1.0;
/// Vanilla `calculateFlapping`: the flap speed gains this much a tick in the air, loses this
/// much on the ground or riding...
const FLAP_SPEED_AIR_GAIN: f32 = 4.0;
const FLAP_SPEED_GROUND_LOSS: f32 = 1.0;
/// ...scaled by this, and stays within zero to one...
const FLAP_SPEED_ADJUST_SCALE: f32 = 0.3;
const FLAP_SPEED_MIN: f32 = 0.0;
const FLAP_SPEED_MAX: f32 = 1.0;
/// ...and a falling parrot only keeps this much of its fall speed.
const FALL_DRAG_Y: f64 = 0.6_f32 as f64;
/// Vanilla `onFlap`: the next flap comes after half the flap speed's flight distance.
const NEXT_FLAP_SPEED_DIVISOR: f32 = 2.0;
/// Vanilla `omnidirectionalAirMover`: parrots keep the horizontal air drag vertically too.
const OMNIDIRECTIONAL_AIR_DRAG: f32 = 0.91;
/// Vanilla `Parrot`'s pathfinding: never through fire or cocoa.
const IMPASSABLE_MALUS: f32 = -1.0;

/// Vanilla `Parrot.registerGoals` priorities and speeds.
const PANIC_PRIORITY: i32 = 0;
const PANIC_SPEED: f64 = 1.25;
const FLOAT_PRIORITY: i32 = 0;
const LOOK_AT_PLAYER_PRIORITY: i32 = 1;
const LOOK_AT_PLAYER_DISTANCE: f64 = 8.0;
const SIT_PRIORITY: i32 = 2;
const FOLLOW_OWNER_PRIORITY: i32 = 2;
const FOLLOW_OWNER_SPEED: f64 = 1.0;
const FOLLOW_OWNER_START_DISTANCE: f32 = 5.0;
const FOLLOW_OWNER_STOP_DISTANCE: f32 = 1.0;
const WANDER_PRIORITY: i32 = 2;
const WANDER_SPEED: f64 = 1.0;
const LAND_ON_SHOULDER_PRIORITY: i32 = 3;
const FOLLOW_MOB_PRIORITY: i32 = 3;
const FOLLOW_MOB_SPEED: f64 = 1.0;
const FOLLOW_MOB_STOP_DISTANCE: f32 = 3.0;
const FOLLOW_MOB_AREA_SIZE: f32 = 7.0;

/// Vanilla `MOB_SOUND_MAP`: the mobs parrots imitate, with their imitations.
static MOB_SOUND_MAP: [(EntityTypeRef, SoundEventRef); 42] = [
    (
        &vanilla_entities::BLAZE,
        &sound_events::ENTITY_PARROT_IMITATE_BLAZE,
    ),
    (
        &vanilla_entities::BOGGED,
        &sound_events::ENTITY_PARROT_IMITATE_BOGGED,
    ),
    (
        &vanilla_entities::BREEZE,
        &sound_events::ENTITY_PARROT_IMITATE_BREEZE,
    ),
    (
        &vanilla_entities::CAMEL_HUSK,
        &sound_events::ENTITY_PARROT_IMITATE_CAMEL_HUSK,
    ),
    (
        &vanilla_entities::CAVE_SPIDER,
        &sound_events::ENTITY_PARROT_IMITATE_SPIDER,
    ),
    (
        &vanilla_entities::CREAKING,
        &sound_events::ENTITY_PARROT_IMITATE_CREAKING,
    ),
    (
        &vanilla_entities::CREEPER,
        &sound_events::ENTITY_PARROT_IMITATE_CREEPER,
    ),
    (
        &vanilla_entities::DROWNED,
        &sound_events::ENTITY_PARROT_IMITATE_DROWNED,
    ),
    (
        &vanilla_entities::ELDER_GUARDIAN,
        &sound_events::ENTITY_PARROT_IMITATE_ELDER_GUARDIAN,
    ),
    (
        &vanilla_entities::ENDER_DRAGON,
        &sound_events::ENTITY_PARROT_IMITATE_ENDER_DRAGON,
    ),
    (
        &vanilla_entities::ENDERMITE,
        &sound_events::ENTITY_PARROT_IMITATE_ENDERMITE,
    ),
    (
        &vanilla_entities::EVOKER,
        &sound_events::ENTITY_PARROT_IMITATE_EVOKER,
    ),
    (
        &vanilla_entities::GHAST,
        &sound_events::ENTITY_PARROT_IMITATE_GHAST,
    ),
    (
        &vanilla_entities::HAPPY_GHAST,
        &sound_events::INTENTIONALLY_EMPTY,
    ),
    (
        &vanilla_entities::GUARDIAN,
        &sound_events::ENTITY_PARROT_IMITATE_GUARDIAN,
    ),
    (
        &vanilla_entities::HOGLIN,
        &sound_events::ENTITY_PARROT_IMITATE_HOGLIN,
    ),
    (
        &vanilla_entities::HUSK,
        &sound_events::ENTITY_PARROT_IMITATE_HUSK,
    ),
    (
        &vanilla_entities::ILLUSIONER,
        &sound_events::ENTITY_PARROT_IMITATE_ILLUSIONER,
    ),
    (
        &vanilla_entities::MAGMA_CUBE,
        &sound_events::ENTITY_PARROT_IMITATE_MAGMA_CUBE,
    ),
    (
        &vanilla_entities::PARCHED,
        &sound_events::ENTITY_PARROT_IMITATE_PARCHED,
    ),
    (
        &vanilla_entities::PHANTOM,
        &sound_events::ENTITY_PARROT_IMITATE_PHANTOM,
    ),
    (
        &vanilla_entities::PIGLIN,
        &sound_events::ENTITY_PARROT_IMITATE_PIGLIN,
    ),
    (
        &vanilla_entities::PIGLIN_BRUTE,
        &sound_events::ENTITY_PARROT_IMITATE_PIGLIN_BRUTE,
    ),
    (
        &vanilla_entities::PILLAGER,
        &sound_events::ENTITY_PARROT_IMITATE_PILLAGER,
    ),
    (
        &vanilla_entities::RAVAGER,
        &sound_events::ENTITY_PARROT_IMITATE_RAVAGER,
    ),
    (
        &vanilla_entities::SHULKER,
        &sound_events::ENTITY_PARROT_IMITATE_SHULKER,
    ),
    (
        &vanilla_entities::SILVERFISH,
        &sound_events::ENTITY_PARROT_IMITATE_SILVERFISH,
    ),
    (
        &vanilla_entities::SKELETON,
        &sound_events::ENTITY_PARROT_IMITATE_SKELETON,
    ),
    (
        &vanilla_entities::SLIME,
        &sound_events::ENTITY_PARROT_IMITATE_SLIME,
    ),
    (
        &vanilla_entities::SPIDER,
        &sound_events::ENTITY_PARROT_IMITATE_SPIDER,
    ),
    (
        &vanilla_entities::STRAY,
        &sound_events::ENTITY_PARROT_IMITATE_STRAY,
    ),
    (
        &vanilla_entities::VEX,
        &sound_events::ENTITY_PARROT_IMITATE_VEX,
    ),
    (
        &vanilla_entities::VINDICATOR,
        &sound_events::ENTITY_PARROT_IMITATE_VINDICATOR,
    ),
    (
        &vanilla_entities::WARDEN,
        &sound_events::ENTITY_PARROT_IMITATE_WARDEN,
    ),
    (
        &vanilla_entities::WITCH,
        &sound_events::ENTITY_PARROT_IMITATE_WITCH,
    ),
    (
        &vanilla_entities::WITHER,
        &sound_events::ENTITY_PARROT_IMITATE_WITHER,
    ),
    (
        &vanilla_entities::WITHER_SKELETON,
        &sound_events::ENTITY_PARROT_IMITATE_WITHER_SKELETON,
    ),
    (
        &vanilla_entities::ZOGLIN,
        &sound_events::ENTITY_PARROT_IMITATE_ZOGLIN,
    ),
    (
        &vanilla_entities::ZOMBIE,
        &sound_events::ENTITY_PARROT_IMITATE_ZOMBIE,
    ),
    (
        &vanilla_entities::ZOMBIE_HORSE,
        &sound_events::ENTITY_PARROT_IMITATE_ZOMBIE_HORSE,
    ),
    (
        &vanilla_entities::ZOMBIE_NAUTILUS,
        &sound_events::ENTITY_PARROT_IMITATE_ZOMBIE_NAUTILUS,
    ),
    (
        &vanilla_entities::ZOMBIE_VILLAGER,
        &sound_events::ENTITY_PARROT_IMITATE_ZOMBIE_VILLAGER,
    ),
];

/// Parrot state kept outside the synced data.
struct ParrotState {
    /// Vanilla `flapSpeed`: how hard the parrot flaps, from zero on the ground to one aloft.
    flap_speed: f32,
    /// Vanilla `nextFlap`: the flight distance of its next wing beat.
    next_flap: f32,
}

/// A parrot.
#[entity_behavior(class = "Parrot", spawn_rule)]
pub struct ParrotEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    ageable_base: AgeableMobBase,
    animal_base: AnimalBase,
    tamable_base: TamableAnimalBase,
    shoulder_riding_base: ShoulderRidingBase,
    entity_data: SyncMutex<ParrotEntityData>,
    move_control: FlyingMoveControl,
    state: SyncMutex<ParrotState>,
}

// SAFETY: The owner-scoped type key uniquely identifies ParrotEntity.
unsafe impl DowncastType for ParrotEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/parrot");
}

impl ParrotEntity {
    /// Vanilla `Parrot.checkParrotSpawnRules`: parrot ground, in the light.
    pub(crate) const SPAWN_RULE: SpawnRule = |_entity_type, level, _spawn_reason, pos, _random| {
        level
            .get_block_state(pos.below())
            .get_block()
            .has_tag(&BlockTag::PARROTS_SPAWNABLE_ON)
            && <Self as Animal>::is_bright_enough_to_spawn(level, pos)
    };

    /// Creates a new parrot.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Loads a saved parrot.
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
            malus.set(PathType::FireInNeighbor, IMPASSABLE_MALUS);
            malus.set(PathType::Fire, IMPASSABLE_MALUS);
            malus.set(PathType::Cocoa, IMPASSABLE_MALUS);
        }
        {
            let mut navigation = mob_base.navigation().lock();
            navigation.set_navigation_type(NavigationType::Flying);
            navigation.set_can_open_doors(false);
            navigation.set_can_float(true);
        }
        Self::register_goals(&mob_base);
        let mut entity_data = ParrotEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);
        Self {
            base,
            entity_type,
            living_base,
            mob_base,
            ageable_base: AgeableMobBase::new(),
            animal_base: AnimalBase::new(),
            tamable_base: TamableAnimalBase::new(),
            shoulder_riding_base: ShoulderRidingBase::new(),
            entity_data: SyncMutex::new(entity_data),
            move_control: FlyingMoveControl::new(MAX_TURN, HOVERS_IN_PLACE),
            state: SyncMutex::new(ParrotState {
                flap_speed: 0.0,
                next_flap: 1.0,
            }),
        }
    }

    fn register_goals(mob_base: &MobBase) {
        let mut goal_selector = mob_base.goal_selector().lock();
        goal_selector.add_goal(PANIC_PRIORITY, TamableAnimalPanicGoal::new(PANIC_SPEED));
        goal_selector.add_goal(FLOAT_PRIORITY, FloatGoal::new(mob_base));
        goal_selector.add_goal(
            LOOK_AT_PLAYER_PRIORITY,
            LookAtPlayerGoal::new(LOOK_AT_PLAYER_DISTANCE),
        );
        goal_selector.add_goal(SIT_PRIORITY, SitWhenOrderedToGoal::new());
        goal_selector.add_goal(
            FOLLOW_OWNER_PRIORITY,
            FollowOwnerGoal::new(
                FOLLOW_OWNER_SPEED,
                FOLLOW_OWNER_START_DISTANCE,
                FOLLOW_OWNER_STOP_DISTANCE,
            ),
        );
        goal_selector.add_goal(WANDER_PRIORITY, ParrotWanderGoal::new(WANDER_SPEED));
        goal_selector.add_goal(LAND_ON_SHOULDER_PRIORITY, LandOnOwnersShoulderGoal::new());
        goal_selector.add_goal(
            FOLLOW_MOB_PRIORITY,
            FollowMobGoal::new(
                FOLLOW_MOB_SPEED,
                FOLLOW_MOB_STOP_DISTANCE,
                FOLLOW_MOB_AREA_SIZE,
                |parrot, other| parrot.entity_type() != other.entity_type(),
            ),
        );
    }

    /// The parrot's feathers.
    #[must_use]
    pub fn variant(&self) -> ParrotVariant {
        ParrotVariant::by_id(*self.entity_data.lock().variant.get())
    }

    /// Sets the parrot's feathers.
    pub fn set_variant(&self, variant: ParrotVariant) {
        self.entity_data.lock().variant.set(variant.id());
    }

    /// Vanilla `isFlying`: off the ground.
    #[must_use]
    pub fn is_flying(&self) -> bool {
        !self.on_ground()
    }

    /// Vanilla `getImitatedSound`: the parrot's imitation of `entity_type`, or its own call.
    fn imitated_sound(entity_type: EntityTypeRef) -> SoundEventRef {
        MOB_SOUND_MAP
            .iter()
            .find(|(imitated, _)| *imitated == entity_type)
            .map_or(&sound_events::ENTITY_PARROT_AMBIENT, |(_, sound)| *sound)
    }

    /// Vanilla `imitateNearbyMobs`: half the time, `entity` imitates a random mob parrots
    /// imitate within 20 blocks, unless either is silent; returns whether it did.
    pub(crate) fn imitate_nearby_mobs(
        world: &World,
        entity: &dyn Entity,
        random: &mut RandomSource,
    ) -> bool {
        if !entity.is_alive()
            || entity.is_silent()
            || random.next_i32_bounded(IMITATE_SEARCH_CHANCE) != 0
        {
            return false;
        }
        let area = entity.bounding_box().inflate(IMITATE_RANGE);
        let mobs = world.get_entities_in_aabb_matching(&area, |candidate| {
            candidate.as_mob().is_some()
                && MOB_SOUND_MAP
                    .iter()
                    .any(|(imitated, _)| *imitated == candidate.entity_type())
        });
        let Some(bound) = i32::try_from(mobs.len()).ok().filter(|&bound| bound > 0) else {
            return false;
        };
        let mob = &mobs[random.next_i32_bounded(bound) as usize];
        if mob.is_silent() {
            return false;
        }
        world.play_sound_at(
            Self::imitated_sound(mob.entity_type()),
            entity.sound_source(),
            entity.position(),
            IMITATE_VOLUME,
            Self::pitch(random),
            None,
        );
        true
    }

    /// Vanilla `getAmbient`: now and then, unless peaceful, an imitation of a random mob
    /// parrots imitate; otherwise its own call.
    pub(crate) fn ambient_sound_for(world: &World, random: &mut RandomSource) -> SoundEventRef {
        if world.difficulty() != Difficulty::Peaceful
            && random.next_i32_bounded(RANDOM_IMITATION_CHANCE) == 0
        {
            let index = random.next_i32_bounded(MOB_SOUND_MAP.len() as i32) as usize;
            return Self::imitated_sound(MOB_SOUND_MAP[index].0);
        }
        &sound_events::ENTITY_PARROT_AMBIENT
    }

    /// Vanilla `getPitch`.
    pub(crate) fn pitch(random: &mut RandomSource) -> f32 {
        (random.next_f32() - random.next_f32()) * PITCH_SPREAD + 1.0
    }

    /// The seed branch of vanilla `mobInteract`: a seed tames an untamed parrot one time in
    /// [`TAMING_CHANCE`]; returns whether it was tamed.
    pub(crate) fn try_to_tame(&self, player: &Player, random: &mut RandomSource) -> bool {
        let tamed = self.tame_with_chance(player, TAMING_CHANCE, random);
        self.broadcast_taming_result(tamed);
        tamed
    }

    /// The cookie branch of vanilla `mobInteract`: poison, then a deadly blow from the
    /// feeding player, unless the parrot is invulnerable to a survival player.
    fn eat_cookie(&self, player: &Player, hand: InteractionHand) {
        Mob::use_player_item(self, player, hand);
        let _ = self.add_mob_effect(MobEffectInstance::with_duration(
            vanilla_mob_effects::POISON,
            COOKIE_POISON_TICKS,
            0,
        ));
        if player.game_mode() != GameType::Creative && self.is_invulnerable() {
            return;
        }
        let (Some(world), Some(attacker)) = (
            self.level(),
            self.level()
                .and_then(|world| world.players.get_by_uuid(&player.uuid())),
        ) else {
            return;
        };
        let attacker: SharedEntity = attacker;
        let _ = self.hurt_server(
            &world,
            &DamageSource::direct(&vanilla_damage_types::PLAYER_ATTACK, attacker),
            COOKIE_DAMAGE,
        );
    }

    /// The end of vanilla `aiStep`: the flap speed follows being aloft, and a falling
    /// parrot glides.
    fn calculate_flapping(&self) {
        let aloft = !self.on_ground() && !self.is_passenger();
        {
            let mut state = self.state.lock();
            let adjustment = if aloft {
                FLAP_SPEED_AIR_GAIN
            } else {
                -FLAP_SPEED_GROUND_LOSS
            };
            state.flap_speed = (state.flap_speed + adjustment * FLAP_SPEED_ADJUST_SCALE)
                .clamp(FLAP_SPEED_MIN, FLAP_SPEED_MAX);
        }
        let velocity = self.velocity();
        if !self.on_ground() && velocity.y < 0.0 {
            self.set_velocity(DVec3::new(velocity.x, velocity.y * FALL_DRAG_Y, velocity.z));
        }
        // VANILLA CLIENT-LOCAL: the wing angle `flap` and its `flapping` speed.
    }
}

impl Entity for ParrotEntity {
    fn base(&self) -> &EntityBase {
        &self.base
    }

    fn entity_type(&self) -> EntityTypeRef {
        self.entity_type
    }

    fn tick(self: Arc<Self>) {
        self.tick_ride_cooldown();
        let entity: SharedEntity = Arc::<Self>::clone(&self);
        self.tick_living_entity(&entity);
    }

    fn base_tick(&self) {
        Mob::base_tick_mob(self);
    }

    fn apply_implicit_item_components(&self, item_stack: &ItemStack) {
        if let Some(variant) = item_stack.get(PARROT_VARIANT) {
            self.set_variant(*variant);
        }
    }

    fn dimensions_for_pose(&self, _pose: EntityPose) -> EntityDimensions {
        let scale = LivingEntity::get_scale(self);
        if self.entity_type.fixed {
            self.entity_type.dimensions
        } else {
            self.entity_type.dimensions.scale(scale)
        }
    }

    fn sound_source(&self) -> SoundSource {
        SoundSource::Neutral
    }

    /// Vanilla `Parrot.isPushable`: always, even dead or climbing.
    fn is_pushable(&self) -> bool {
        true
    }

    fn play_step_sound(&self, _pos: BlockPos, _block_state: BlockStateId) {
        self.play_sound(
            &sound_events::ENTITY_PARROT_STEP,
            STEP_SOUND_VOLUME,
            SOUND_PITCH,
        );
    }

    fn is_flapping(&self) -> bool {
        self.base().movement_progress().fly_dist() > self.state.lock().next_flap
    }

    fn on_flap(&self) {
        self.play_sound(
            &sound_events::ENTITY_PARROT_FLY,
            FLY_SOUND_VOLUME,
            SOUND_PITCH,
        );
        let fly_dist = self.base().movement_progress().fly_dist();
        let mut state = self.state.lock();
        state.next_flap = fly_dist + state.flap_speed / NEXT_FLAP_SPEED_DIVISOR;
    }

    /// Vanilla `Parrot.checkFallDamage` does nothing: parrots never take fall damage.
    fn check_fall_damage(
        self: Arc<Self>,
        _vertical_movement: f64,
        _on_ground: bool,
        _on_state: BlockStateId,
        _pos: BlockPos,
        _world: &Arc<World>,
    ) {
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
        self.save_tamable_animal(nbt);
        nbt.insert(TAG_VARIANT, self.variant().id());
    }

    fn load_additional(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.load_mob(nbt);
        self.load_ageable_mob(nbt);
        self.load_animal(nbt);
        self.load_tamable_animal(nbt);
        self.set_variant(
            nbt.int(TAG_VARIANT)
                .map_or(ParrotVariant::default(), ParrotVariant::by_id),
        );
    }
}

impl LivingEntity for ParrotEntity {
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
        Some(&sound_events::ENTITY_PARROT_HURT)
    }

    fn death_sound(&self) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_PARROT_DEATH)
    }

    fn voice_pitch(&self) -> f32 {
        Self::pitch(&mut runtime_random())
    }

    fn hurt_server(&self, world: &World, source: &DamageSource, amount: f32) -> bool {
        if self.is_invulnerable_to(world, source) {
            return false;
        }
        self.set_ordered_to_sit(false);
        self.default_hurt_server(world, source, amount)
    }

    fn die(&self, source: &DamageSource) {
        self.tamable_die(source);
    }

    /// Parrots do not push players.
    fn push_entities_in_order(&self, entities: &[SharedEntity]) {
        let pushed: Vec<SharedEntity> = entities
            .iter()
            .filter(|entity| entity.as_player().is_none())
            .cloned()
            .collect();
        EntityPush::push_entities_in_order(self, &pushed);
    }

    fn server_ai_step(&self, entity: &SharedEntity) {
        Mob::mob_server_ai_step(self, entity);
    }

    fn ai_step(&self, entity: &SharedEntity) -> Option<MoveResult> {
        if let Some(world) = self.level() {
            let mut random = runtime_random();
            if random.next_i32_bounded(IMITATE_CHANCE) == 0 {
                let _ = Self::imitate_nearby_mobs(&world, self, &mut random);
            }
        }
        let result = Mob::mob_ai_step(self, entity);
        AgeableMob::tick_ageable_mob(self);
        Animal::tick_animal_love(self);
        self.calculate_flapping();
        result
    }

    /// Vanilla `omnidirectionalAirMover`: the horizontal air drag applies vertically too.
    fn air_travel_vertical_friction(&self, _horizontal_friction: f32) -> f32 {
        compute_modified_friction(
            OMNIDIRECTIONAL_AIR_DRAG,
            self.attributes()
                .lock()
                .required_value(vanilla_attributes::AIR_DRAG_MODIFIER) as f32,
        )
    }
}

impl AgeableMob for ParrotEntity {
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

    fn can_be_a_baby(&self) -> bool {
        false
    }
}

/// Vanilla `Parrot.isFood` is always false and `canMate` too: parrots cannot be bred.
impl Animal for ParrotEntity {
    fn animal_base(&self) -> &AnimalBase {
        &self.animal_base
    }

    fn can_mate(&self, _partner: &dyn Animal) -> bool {
        false
    }
}

impl Mob for ParrotEntity {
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
        self.move_control.tick(self);
    }

    fn custom_server_ai_step(&self, _entity: &SharedEntity) {
        Animal::custom_server_ai_step_animal(self);
    }

    fn can_attack(&self, target: &dyn LivingEntity) -> bool {
        self.tamable_can_attack(target)
    }

    fn ambient_sound(&self) -> Option<SoundEventRef> {
        let world = self.level()?;
        Some(Self::ambient_sound_for(&world, &mut runtime_random()))
    }

    fn mob_can_be_leashed(&self) -> bool {
        true
    }

    /// Vanilla `Parrot.finalizeSpawn`: random feathers, and a group of grown parrots.
    fn finalize_spawn(
        &self,
        level: &dyn ServerLevelAccessor,
        difficulty: DifficultyInstance,
        spawn_reason: EntitySpawnReason,
        group_data: Option<SpawnGroupData>,
    ) -> Option<SpawnGroupData> {
        let mut random = runtime_random();
        let variants = ParrotVariant::VALUES;
        self.set_variant(variants[random.next_i32_bounded(variants.len() as i32) as usize]);
        let group_data = group_data.unwrap_or(SpawnGroupData::AgeableMob(
            AgeableMobGroupData::with_should_spawn_baby(false),
        ));
        self.finalize_spawn_ageable_mob(level, difficulty, spawn_reason, Some(group_data))
    }

    /// Vanilla `Parrot.mobInteract`: seeds may tame an untamed parrot, a cookie kills any,
    /// and the owner sits a landed parrot down or up.
    fn mob_interact(&self, player: &Player, hand: InteractionHand) -> InteractionResult {
        let item_stack = {
            let inventory = player.inventory.lock();
            let item_stack = inventory.get_item_in_hand(hand);
            item_stack.copy_with_count(item_stack.count())
        };
        let in_tag = |tag: &Identifier| REGISTRY.items.is_in_tag(item_stack.item(), tag);
        if !self.is_tame() && in_tag(&ItemTag::PARROT_FOOD) {
            Mob::use_player_item(self, player, hand);
            if !self.is_silent() {
                let pitch = 1.0 + (rand::random::<f32>() - rand::random::<f32>()) * PITCH_SPREAD;
                self.play_sound(&sound_events::ENTITY_PARROT_EAT, EAT_SOUND_VOLUME, pitch);
            }
            let _ = self.try_to_tame(player, &mut runtime_random());
            return InteractionResult::Success;
        }
        if in_tag(&ItemTag::PARROT_POISONOUS_FOOD) {
            self.eat_cookie(player, hand);
            return InteractionResult::Success;
        }
        if !self.is_flying() && self.is_tame() && self.is_owned_by(player) {
            self.set_ordered_to_sit(!self.is_ordered_to_sit());
            return InteractionResult::Success;
        }
        Animal::mob_interact_animal(self, player, hand)
    }
}

impl PathfinderMob for ParrotEntity {}

impl OwnableEntity for ParrotEntity {
    fn owner_reference(&self) -> Option<EntityReference> {
        self.tamable_base.owner_reference()
    }
}

impl TamableAnimal for ParrotEntity {
    fn tamable_base(&self) -> &TamableAnimalBase {
        &self.tamable_base
    }

    fn tamable_flags(&self) -> i8 {
        *self.entity_data.lock().tamable_animal().flags.get()
    }

    fn set_tamable_flags(&self, flags: i8) {
        self.entity_data
            .lock()
            .tamable_animal_mut()
            .flags
            .set(flags);
    }

    fn set_synced_owner(&self, owner: Option<Uuid>) {
        self.entity_data
            .lock()
            .tamable_animal_mut()
            .owneruuid
            .set(owner);
    }

    fn can_fly_to_owner(&self) -> bool {
        true
    }
}

impl ShoulderRidingEntity for ParrotEntity {
    fn shoulder_riding_base(&self) -> &ShoulderRidingBase {
        &self.shoulder_riding_base
    }
}
