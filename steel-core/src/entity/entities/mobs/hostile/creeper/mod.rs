//! Vanilla `Creeper`: sneaks up on players and blows itself up. Lightning charges it
//! for a bigger blast and a mob head from what it kills; flint and steel lights it.

#[cfg(test)]
mod tests;

use std::sync::{Arc, Weak};

use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_macros::entity_behavior;
use steel_protocol::packets::game::SoundSource;
use steel_registry::data_components::PotionContents;
use steel_registry::entity_type::{EntityDimensions, EntityTypeRef};
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_entity_data::CreeperEntityData;
use steel_registry::vanilla_item_tags::ItemTag;
use steel_registry::{
    REGISTRY, TaggedRegistryExt as _, sound_events, vanilla_attributes, vanilla_entities,
    vanilla_game_events, vanilla_items,
};
use steel_utils::locks::SyncMutex;
use steel_utils::nbt::NbtValueInput as _;
use steel_utils::types::InteractionHand;
use steel_utils::{BlockPos, DowncastType, DowncastTypeKey};

use crate::behavior::InteractionResult;
use crate::entity::ai::goal::{
    AvoidEntityGoal, FloatGoal, HurtByTargetGoal, LookAtPlayerGoal, MeleeAttackGoal,
    NearestAttackableTargetGoal, RandomLookAroundGoal, SwellGoal, WaterAvoidingRandomStrollGoal,
};
use crate::entity::damage::DamageSource;
use crate::entity::entities::{AreaEffectCloudEntity, LightningBoltEntity};
use crate::entity::{
    DefaultEntityPush, Entity, EntityBase, EntityBaseLoad, EntityPose, EntitySyncedData,
    LivingEntity, LivingEntityBase, Mob, MobBase, MobEffectInstance, Monster, PathfinderMob,
    RemovalReason, SharedEntity, SpawnRule, next_entity_id, sync_dirty_mob_effects,
};
use crate::inventory::container::Container as _;
use crate::loot::vanilla_loot_tables;
use crate::physics::MoveResult;
use crate::player::Player;
use crate::world::explosion::{ExplosionInteraction, ExplosionOptions};
use crate::world::game_event::GameEventContext;
use crate::world::{LevelReader, World};

const DEFAULT_STEP_HEIGHT: f32 = 0.6;
/// Vanilla `DEFAULT_MAX_SWELL` and `DEFAULT_EXPLOSION_RADIUS`.
const DEFAULT_MAX_SWELL: i32 = 30;
const DEFAULT_EXPLOSION_RADIUS: i32 = 3;
const POWERED_EXPLOSION_MULTIPLIER: f32 = 2.0;
/// A fall adds this much swell per block, stopping this short of the fuse.
const FALL_SWELL_PER_BLOCK: f64 = 1.5;
const FALL_SWELL_MARGIN: i32 = 5;
/// Vanilla `getComfortableFallDistance`'s safe distance.
const COMFORTABLE_FALL_DISTANCE: f32 = 3.0;
const PRIMED_SOUND_PITCH: f32 = 0.5;
const IGNITE_PITCH_MIN: f32 = 0.8;
const IGNITE_PITCH_SPREAD: f32 = 0.4;

const AVOID_DISTANCE: f32 = 6.0;
const AVOID_WALK_SPEED: f64 = 1.0;
const AVOID_SPRINT_SPEED: f64 = 1.2;
const STROLL_SPEED: f64 = 0.8;
const LOOK_AT_PLAYER_DISTANCE: f64 = 8.0;

/// The lingering cloud a creeper with effects leaves behind.
const CLOUD_RADIUS: f32 = 2.5;
const CLOUD_RADIUS_ON_USE: f32 = -0.5;
const CLOUD_WAIT_TIME: i32 = 10;
const CLOUD_DURATION: i32 = 300;
const CLOUD_POTION_DURATION_SCALE: f32 = 0.25;

const TAG_POWERED: &str = "powered";
const TAG_FUSE: &str = "Fuse";
const TAG_EXPLOSION_RADIUS: &str = "ExplosionRadius";
const TAG_IGNITED: &str = "ignited";

#[derive(Debug)]
struct SwellState {
    old_swell: i32,
    swell: i32,
    max_swell: i32,
    explosion_radius: i32,
    dropped_skulls: bool,
}

/// Vanilla `Creeper`.
#[entity_behavior(class = "Creeper", spawn_rule)]
pub struct CreeperEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    entity_data: SyncMutex<CreeperEntityData>,
    state: SyncMutex<SwellState>,
}

// SAFETY: The owner-scoped type key uniquely identifies CreeperEntity.
unsafe impl DowncastType for CreeperEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/creeper");
}

impl CreeperEntity {
    pub(crate) const SPAWN_RULE: SpawnRule = <Self as Monster>::check_monster_spawn_rules;

    /// Creates a new creeper.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Loads a saved creeper.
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
        let mut entity_data = CreeperEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);
        {
            let mut goals = mob_base.goal_selector().lock();
            goals.add_goal(1, FloatGoal::new(&mob_base));
            goals.add_goal(2, SwellGoal::new());
            for avoided in [&vanilla_entities::OCELOT, &vanilla_entities::CAT] {
                goals.add_goal(
                    3,
                    AvoidEntityGoal::with_selector(
                        AVOID_DISTANCE,
                        AVOID_WALK_SPEED,
                        AVOID_SPRINT_SPEED,
                        move |target, _| target.entity_type() == avoided,
                    ),
                );
            }
            goals.add_goal(4, MeleeAttackGoal::new(1.0, false));
            goals.add_goal(5, WaterAvoidingRandomStrollGoal::new(STROLL_SPEED));
            goals.add_goal(6, LookAtPlayerGoal::new(LOOK_AT_PLAYER_DISTANCE));
            goals.add_goal(6, RandomLookAroundGoal::new());
        }
        {
            let mut targets = mob_base.target_selector().lock();
            targets.add_goal(
                1,
                NearestAttackableTargetGoal::new_for_players(true, |_, _| true),
            );
            targets.add_goal(2, HurtByTargetGoal::new());
        }

        let creeper = Self {
            base,
            entity_type,
            living_base,
            mob_base,
            entity_data: SyncMutex::new(entity_data),
            state: SyncMutex::new(SwellState {
                old_swell: 0,
                swell: 0,
                max_swell: DEFAULT_MAX_SWELL,
                explosion_radius: DEFAULT_EXPLOSION_RADIUS,
                dropped_skulls: false,
            }),
        };
        creeper.set_xp_reward(creeper.default_xp_reward_monster());
        creeper
    }

    /// Vanilla `getSwellDir`: 1 while the fuse burns, -1 while it backs off.
    pub fn swell_dir(&self) -> i32 {
        *self.entity_data.lock().swell_dir.get()
    }

    /// Vanilla `setSwellDir`.
    pub fn set_swell_dir(&self, dir: i32) {
        self.entity_data.lock().swell_dir.set(dir);
    }

    /// How far the fuse has burnt, in ticks.
    pub fn swell(&self) -> i32 {
        self.state.lock().swell
    }

    /// Vanilla `isPowered`: charged by lightning.
    pub fn is_powered(&self) -> bool {
        *self.entity_data.lock().is_powered.get()
    }

    /// Sets the charged flag.
    pub fn set_powered(&self, powered: bool) {
        self.entity_data.lock().is_powered.set(powered);
    }

    /// Vanilla `isIgnited`.
    pub fn is_ignited(&self) -> bool {
        *self.entity_data.lock().is_ignited.get()
    }

    /// Vanilla `ignite`: the fuse burns down whatever happens.
    pub fn ignite(&self) {
        self.entity_data.lock().is_ignited.set(true);
    }

    /// The fuse part of vanilla `Creeper.tick`, run before the living tick.
    pub fn tick_swell(self: &Arc<Self>) {
        if !LivingEntity::is_alive(self.as_ref()) {
            return;
        }
        if self.is_ignited() {
            self.set_swell_dir(1);
        }
        let swell_dir = self.swell_dir();
        let explode = {
            let mut state = self.state.lock();
            state.old_swell = state.swell;
            if swell_dir > 0 && state.swell == 0 {
                drop(state);
                self.play_sound(
                    &sound_events::ENTITY_CREEPER_PRIMED,
                    1.0,
                    PRIMED_SOUND_PITCH,
                );
                if let Some(world) = self.level() {
                    world.game_event(
                        &vanilla_game_events::PRIME_FUSE,
                        self.block_position(),
                        &GameEventContext::new(Some(self.as_ref()), None),
                    );
                }
                state = self.state.lock();
            }
            state.swell = (state.swell + swell_dir).max(0);
            if state.swell >= state.max_swell {
                state.swell = state.max_swell;
                true
            } else {
                false
            }
        };
        if explode {
            self.explode_creeper();
        }
    }

    /// Vanilla `explodeCreeper`.
    fn explode_creeper(self: &Arc<Self>) {
        let Some(world) = self.level() else {
            return;
        };
        let multiplier = if self.is_powered() {
            POWERED_EXPLOSION_MULTIPLIER
        } else {
            1.0
        };
        let radius = self.state.lock().explosion_radius as f32 * multiplier;
        let _ = self.living_base.mark_death_processed();
        let entity: SharedEntity = Arc::<Self>::clone(self);
        let _ = world.explode(ExplosionOptions {
            source: Some(entity),
            ..ExplosionOptions::new(self.position(), radius, ExplosionInteraction::Mob)
        });
        self.spawn_lingering_cloud(&world);
        self.trigger_on_death_mob_effects(RemovalReason::Killed);
        self.set_removed(RemovalReason::Discarded);
    }

    /// Vanilla `spawnLingeringCloud`: the creeper's effects linger where it blew up.
    fn spawn_lingering_cloud(&self, world: &Arc<World>) {
        let effects = self
            .active_mob_effects()
            .iter()
            .map(MobEffectInstance::to_saved)
            .collect::<Vec<_>>();
        if effects.is_empty() {
            return;
        }
        let cloud = AreaEffectCloudEntity::new(
            &vanilla_entities::AREA_EFFECT_CLOUD,
            next_entity_id(),
            self.position(),
            Arc::downgrade(world),
        );
        cloud.set_radius(CLOUD_RADIUS);
        cloud.set_radius_on_use(CLOUD_RADIUS_ON_USE);
        cloud.set_wait_time(CLOUD_WAIT_TIME);
        cloud.set_duration(CLOUD_DURATION);
        cloud.set_potion_duration_scale(CLOUD_POTION_DURATION_SCALE);
        cloud.set_radius_per_tick(-cloud.radius() / cloud.duration() as f32);
        cloud.set_potion_contents(PotionContents::new(None, None, effects, None));
        if let Err(error) = world.try_add_entity(Arc::new(cloud)) {
            log::debug!("failed to add a creeper's lingering cloud: {error}");
        }
    }

    /// Vanilla `Creeper.mobInteract`: a creeper igniter lights the fuse.
    fn interact_creeper(&self, player: &Player, hand: InteractionHand) -> InteractionResult {
        let item = player.inventory.lock().get_item_in_hand(hand).clone();
        if !REGISTRY
            .items
            .is_in_tag(item.item(), &ItemTag::CREEPER_IGNITERS)
        {
            return InteractionResult::Pass;
        }
        let sound = if item.is(&vanilla_items::FIRE_CHARGE) {
            &sound_events::ITEM_FIRECHARGE_USE
        } else {
            &sound_events::ITEM_FLINTANDSTEEL_USE
        };
        if let Some(world) = self.level() {
            world.play_sound_at(
                sound,
                self.sound_source(),
                self.position(),
                1.0,
                rand::random::<f32>() * IGNITE_PITCH_SPREAD + IGNITE_PITCH_MIN,
                Some(player.id()),
            );
        }
        self.ignite();
        let has_infinite_materials = player.has_infinite_materials();
        let mut inventory = player.inventory.lock();
        let held = inventory.get_item_in_hand_mut(hand);
        if held.is_damageable_item() {
            let _ = player.ancestry_wear(held, 1, has_infinite_materials);
        } else {
            held.shrink(1);
        }
        inventory.set_changed();
        InteractionResult::Success
    }

    /// Vanilla `Creeper.killedEntity`: a charged creeper's victim drops its head, once.
    fn killed_entity_creeper(
        &self,
        world: &World,
        entity: &dyn LivingEntity,
        source: &DamageSource,
    ) -> bool {
        if self.should_drop_loot(world) && self.is_powered() && !self.state.lock().dropped_skulls {
            for item in entity.death_loot_from_table(
                &vanilla_loot_tables::CHARGED_CREEPER_ROOT,
                source,
                false,
            ) {
                entity.spawn_at_location(item, 0.0);
                self.state.lock().dropped_skulls = true;
            }
        }
        true
    }
}

impl DefaultEntityPush for CreeperEntity {}

impl Entity for CreeperEntity {
    fn as_default_entity_push(&self) -> Option<&dyn DefaultEntityPush> {
        Some(self)
    }

    fn base(&self) -> &EntityBase {
        &self.base
    }

    fn entity_type(&self) -> EntityTypeRef {
        self.entity_type
    }

    fn tick(self: Arc<Self>) {
        self.tick_swell();
        if self.is_removed() {
            return;
        }
        let entity: SharedEntity = Arc::<Self>::clone(&self);
        self.tick_living_entity(&entity);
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

    fn max_up_step(&self) -> f32 {
        self.attributes()
            .lock()
            .get_value(vanilla_attributes::STEP_HEIGHT)
            .unwrap_or(f64::from(DEFAULT_STEP_HEIGHT)) as f32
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

    /// Vanilla `Creeper.causeFallDamage`: a fall burns some of the fuse.
    fn cause_fall_damage(
        self: Arc<Self>,
        fall_distance: f64,
        damage_modifier: f32,
        source: &DamageSource,
    ) -> bool {
        let damaged = self.cause_living_fall_damage(fall_distance, damage_modifier, source);
        let mut state = self.state.lock();
        state.swell += (fall_distance * FALL_SWELL_PER_BLOCK) as i32;
        if state.swell > state.max_swell - FALL_SWELL_MARGIN {
            state.swell = state.max_swell - FALL_SWELL_MARGIN;
        }
        damaged
    }

    /// Vanilla `Creeper.thunderHit`: lightning charges it.
    fn thunder_hit(&self, world: &Arc<World>, lightning_bolt: &LightningBoltEntity) {
        self.default_thunder_hit(world, lightning_bolt);
        self.set_powered(true);
    }

    fn killed_entity(
        &self,
        world: &World,
        entity: &dyn LivingEntity,
        source: &DamageSource,
    ) -> bool {
        self.killed_entity_creeper(world, entity, source)
    }

    fn save_additional(&self, nbt: &mut NbtCompound) {
        self.save_mob(nbt);
        let state = self.state.lock();
        nbt.insert(TAG_POWERED, self.is_powered());
        nbt.insert(TAG_FUSE, state.max_swell as i16);
        nbt.insert(TAG_EXPLOSION_RADIUS, state.explosion_radius as i8);
        nbt.insert(TAG_IGNITED, self.is_ignited());
    }

    fn load_additional(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.load_mob(nbt);
        self.set_powered(nbt.byte_value(TAG_POWERED).is_some_and(|value| value != 0));
        {
            let mut state = self.state.lock();
            state.max_swell = nbt
                .short_value(TAG_FUSE)
                .map_or(DEFAULT_MAX_SWELL, i32::from);
            state.explosion_radius = nbt
                .byte_value(TAG_EXPLOSION_RADIUS)
                .map_or(DEFAULT_EXPLOSION_RADIUS, i32::from);
        }
        if nbt.byte_value(TAG_IGNITED).is_some_and(|value| value != 0) {
            self.ignite();
        }
    }
}

impl LivingEntity for CreeperEntity {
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
        Some(&sound_events::ENTITY_CREEPER_HURT)
    }

    fn death_sound(&self) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_CREEPER_DEATH)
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

impl Mob for CreeperEntity {
    fn mob_base(&self) -> &MobBase {
        &self.mob_base
    }

    fn tick_goal_selectors(&self, entity: &SharedEntity) {
        PathfinderMob::tick_pathfinder_goal_selectors(self, entity);
    }

    fn tick_path_navigation(&self) {
        PathfinderMob::tick_pathfinder_path_navigation(self);
    }

    fn mob_flags(&self) -> i8 {
        *self.entity_data.lock().mob().mob_flags.get()
    }

    fn set_mob_flags(&self, flags: i8) {
        self.entity_data.lock().mob_mut().mob_flags.set(flags);
    }

    fn ambient_sound(&self) -> Option<SoundEventRef> {
        None
    }

    /// Vanilla `Creeper.getMaxFallDistance`: it risks all but one health on a target.
    fn max_fall_distance(&self) -> i32 {
        let allowed_damage = if self.target().is_none() {
            0.0
        } else {
            self.get_health() - 1.0
        };
        (allowed_damage + COMFORTABLE_FALL_DISTANCE).floor() as i32
    }

    /// Vanilla `Creeper.setTarget`: goats are never targets.
    fn set_target(&self, target: Option<&SharedEntity>) -> bool {
        if target.is_some_and(|target| target.entity_type() == &vanilla_entities::GOAT) {
            return false;
        }
        self.mob_base()
            .set_target(target, |target| self.is_valid_target(target))
    }

    /// Vanilla `Creeper.doHurtTarget`: the blast is the attack, so a hit does nothing.
    fn do_hurt_target(
        &self,
        _entity: &SharedEntity,
        _world: &World,
        _target: &SharedEntity,
    ) -> bool {
        true
    }

    fn mob_interact(&self, player: &Player, hand: InteractionHand) -> InteractionResult {
        self.interact_creeper(player, hand)
    }
}

impl Monster for CreeperEntity {}

impl PathfinderMob for CreeperEntity {
    fn get_walk_target_value_in(&self, pos: BlockPos, level: &dyn LevelReader) -> f32 {
        Monster::get_walk_target_value_monster(self, pos, level)
    }
}
