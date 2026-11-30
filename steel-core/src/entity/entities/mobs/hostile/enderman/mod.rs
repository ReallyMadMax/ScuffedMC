//! Vanilla `Enderman`: teleports away from projectiles, water and sunlight, angers at
//! whoever stares at it, and carries blocks around.

mod goals;
#[cfg(test)]
mod tests;

use std::sync::Weak;

use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_macros::entity_behavior;
use steel_protocol::packets::game::SoundSource;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::data_components::PotionContents;
use steel_registry::data_components::vanilla_components::POTION_CONTENTS;
use steel_registry::entity_type::{EntityDimensions, EntityTypeRef};
use steel_registry::item_stack::ItemStack;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_block_tags::BlockTag;
use steel_registry::vanilla_damage_type_tags::DamageTypeTag;
use steel_registry::vanilla_entity_data::EndermanEntityData;
use steel_registry::vanilla_fluid_tags::FluidTag;
use steel_registry::vanilla_item_tags::ItemTag;
use steel_registry::vanilla_potion_tags::PotionTag;
use steel_registry::{
    REGISTRY, level_events, sound_events, vanilla_attributes, vanilla_enchantment_providers,
    vanilla_entities, vanilla_game_events, vanilla_items,
};
use steel_utils::locks::SyncMutex;
use steel_utils::{BlockPos, DowncastType, DowncastTypeKey, Identifier, TICKS_PER_SECOND};

use self::goals::{
    EndermanFreezeWhenLookedAt, EndermanLeaveBlockGoal, EndermanLookForPlayerGoal,
    EndermanTakeBlockGoal,
};
use crate::behavior::BlockLootContext;
use crate::enchantment_helper;
use crate::entity::ai::goal::{
    FloatGoal, HurtByTargetGoal, LookAtPlayerGoal, MeleeAttackGoal, NearestAttackableTargetGoal,
    RandomLookAroundGoal, ResetUniversalAngerTargetGoal, WaterAvoidingRandomStrollGoal,
};
use crate::entity::ai::path::PathType;
use crate::entity::attribute::{AttributeModifier, AttributeModifierOperation};
use crate::entity::damage::DamageSource;
use crate::entity::entities::{LingeringPotionEntity, SplashPotionEntity};
use crate::entity::leash::Leashable as _;
use crate::entity::tamable_animal::runtime_random;
use crate::entity::{
    DefaultEntityPush, Entity, EntityBase, EntityBaseLoad, EntityPose, EntitySyncedData,
    LivingEntity, LivingEntityBase, Mob, MobBase, Monster, NeutralMob, PathfinderMob,
    PersistentAnger, SharedEntity, SpawnRule, ThrowableItemProjectile, sync_dirty_mob_effects,
};
use crate::inventory::equipment::EquipmentSlot;
use crate::physics::MoveResult;
use crate::player::Player;
use crate::world::game_event::GameEventContext;
use crate::world::{LevelReader, World};
use steel_utils::Downcast as _;

const DEFAULT_STEP_HEIGHT: f32 = 1.0;
const WATER_MALUS: f32 = -1.0;
const SPEED_MODIFIER_ATTACKING_ID: Identifier = Identifier::vanilla_static("attacking");
const SPEED_MODIFIER_ATTACKING: f64 = 0.15;
/// Vanilla `MAX_TELEPORT_DIAMETER`, and the vertical spread of a random teleport.
const TELEPORT_DIAMETER: f64 = 64.0;
const TELEPORT_HEIGHT_SPREAD: i32 = 64;
/// Teleporting towards a target: the spread around the spot and how far it jumps.
const TOWARDS_SPREAD: f64 = 8.0;
const TOWARDS_HEIGHT_SPREAD: i32 = 16;
const TOWARDS_DISTANCE: f64 = 16.0;
const TELEPORT_ATTEMPTS: i32 = 64;
/// Vanilla `MIN_DEAGGRESSION_TIME`: ticks after a target change before sunlight may make
/// it teleport away.
const MIN_DEAGGRESSION_TIME: i32 = 600;
const SUNLIGHT_TELEPORT_LIGHT: f32 = 0.5;
const SUNLIGHT_TELEPORT_ROLL: f32 = 30.0;
const SUNLIGHT_TELEPORT_OFFSET: f32 = 0.4;
/// Vanilla `PERSISTENT_ANGER_TIME`: 20 to 39 seconds.
const PERSISTENT_ANGER_SECONDS_MIN: i64 = 20;
const PERSISTENT_ANGER_SECONDS_MAX: i64 = 39;
/// Vanilla `isLookingAtMe(player, 0.025, true, false, eyeY)`.
const STARE_CONE: f64 = 0.025;
/// A non-entity hit makes it teleport unless this 1 in 10 roll comes up.
const STAY_AFTER_HIT_ROLL: u32 = 10;
/// The level event radius vanilla packs the teleport offset with.
const TELEPORT_PACK_RADIUS: i32 = 127;
const TAG_CARRIED_BLOCK_STATE: &str = "carriedBlockState";

#[derive(Debug)]
struct EndermanState {
    target_change_time: i32,
}

/// Vanilla `Enderman`.
#[entity_behavior(class = "Enderman", spawn_rule)]
pub struct EndermanEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    entity_data: SyncMutex<EndermanEntityData>,
    persistent_anger: SyncMutex<PersistentAnger>,
    state: SyncMutex<EndermanState>,
}

// SAFETY: The owner-scoped type key uniquely identifies EndermanEntity.
unsafe impl DowncastType for EndermanEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/enderman");
}

/// Vanilla `BlockUtil.clampedPackDifferenceInPosition` with radius 127 on every axis.
fn pack_teleport_offset(from: BlockPos, to: BlockPos) -> i32 {
    let pack = |delta: i32| {
        (delta.clamp(-TELEPORT_PACK_RADIUS, TELEPORT_PACK_RADIUS) + TELEPORT_PACK_RADIUS) & 0xFF
    };
    pack(to.x() - from.x()) << 16 | pack(to.y() - from.y()) << 8 | pack(to.z() - from.z())
}

impl EndermanEntity {
    pub(crate) const SPAWN_RULE: SpawnRule = <Self as Monster>::check_monster_spawn_rules;

    /// Creates a new enderman.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Loads a saved enderman.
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
        mob_base
            .pathfinding_malus()
            .lock()
            .set(PathType::Water, WATER_MALUS);
        let mut entity_data = EndermanEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);
        {
            let mut goals = mob_base.goal_selector().lock();
            goals.add_goal(0, FloatGoal::new(&mob_base));
            goals.add_goal(1, EndermanFreezeWhenLookedAt::new());
            goals.add_goal(2, MeleeAttackGoal::new(1.0, false));
            goals.add_goal(7, WaterAvoidingRandomStrollGoal::with_probability(1.0, 0.0));
            goals.add_goal(8, LookAtPlayerGoal::new(8.0));
            goals.add_goal(8, RandomLookAroundGoal::new());
            goals.add_goal(10, EndermanLeaveBlockGoal::new());
            goals.add_goal(11, EndermanTakeBlockGoal::new());
        }
        {
            let mut targets = mob_base.target_selector().lock();
            targets.add_goal(1, EndermanLookForPlayerGoal::new());
            targets.add_goal(2, HurtByTargetGoal::new());
            targets.add_goal(
                3,
                NearestAttackableTargetGoal::new(true, |target, _| {
                    target.entity_type() == &vanilla_entities::ENDERMITE
                }),
            );
            targets.add_goal(4, ResetUniversalAngerTargetGoal::new(false));
        }

        let enderman = Self {
            base,
            entity_type,
            living_base,
            mob_base,
            entity_data: SyncMutex::new(entity_data),
            persistent_anger: SyncMutex::new(PersistentAnger::new()),
            state: SyncMutex::new(EndermanState {
                target_change_time: 0,
            }),
        };
        enderman.set_xp_reward(enderman.default_xp_reward_monster());
        enderman
    }

    /// Vanilla `getCarriedBlock`.
    pub fn carried_block(&self) -> Option<steel_utils::BlockStateId> {
        *self.entity_data.lock().carry_state.get()
    }

    /// Vanilla `setCarriedBlock`.
    pub fn set_carried_block(&self, state: Option<steel_utils::BlockStateId>) {
        self.entity_data.lock().carry_state.set(state);
    }

    /// Vanilla `isCreepy`: screaming at a target.
    pub fn is_creepy(&self) -> bool {
        *self.entity_data.lock().creepy.get()
    }

    /// Vanilla `hasBeenStaredAt`.
    pub fn has_been_stared_at(&self) -> bool {
        *self.entity_data.lock().stared_at.get()
    }

    /// Vanilla `setBeingStaredAt`.
    pub fn set_being_stared_at(&self) {
        self.entity_data.lock().stared_at.set(true);
    }

    /// Vanilla `isBeingStaredBy`: `player` looks it in the eyes, no pumpkin on.
    pub fn is_being_stared_by(&self, player: &Player) -> bool {
        let mut disguised = false;
        player.with_equipment_slot(EquipmentSlot::Head, &mut |helmet: &ItemStack| {
            disguised = helmet.item().has_tag(&ItemTag::GAZE_DISGUISE_EQUIPMENT);
        });
        !disguised && self.is_looking_at_me(player, STARE_CONE, true, false, &[self.get_eye_y()])
    }

    /// Vanilla `teleport()`: somewhere within 32 blocks.
    pub fn teleport(&self) -> bool {
        if !LivingEntity::is_alive(self) {
            return false;
        }
        let position = self.position();
        let x = position.x + (rand::random::<f64>() - 0.5) * TELEPORT_DIAMETER;
        let y = position.y
            + f64::from(rand::random_range(0..TELEPORT_HEIGHT_SPREAD) - TELEPORT_HEIGHT_SPREAD / 2);
        let z = position.z + (rand::random::<f64>() - 0.5) * TELEPORT_DIAMETER;
        self.teleport_to_xyz(x, y, z)
    }

    /// Vanilla `teleportTowards`: about 16 blocks closer to `entity`.
    pub fn teleport_towards(&self, entity: &dyn Entity) -> bool {
        let position = self.position();
        let target = entity.position();
        let height = f64::from(self.base.dimensions().height);
        let dir = DVec3::new(
            position.x - target.x,
            position.y + height * 0.5 - entity.get_eye_y(),
            position.z - target.z,
        )
        .normalize_or_zero();
        let x =
            position.x + (rand::random::<f64>() - 0.5) * TOWARDS_SPREAD - dir.x * TOWARDS_DISTANCE;
        let y = position.y
            + f64::from(rand::random_range(0..TOWARDS_HEIGHT_SPREAD) - TOWARDS_HEIGHT_SPREAD / 2)
            - dir.y * TOWARDS_DISTANCE;
        let z =
            position.z + (rand::random::<f64>() - 0.5) * TOWARDS_SPREAD - dir.z * TOWARDS_DISTANCE;
        self.teleport_to_xyz(x, y, z)
    }

    /// Vanilla `teleport(x, y, z)`: a random teleport that avoids
    /// `#enderman_does_not_teleport_to`, with its particles and sounds.
    fn teleport_to_xyz(&self, x: f64, y: f64, z: f64) -> bool {
        if self.is_passenger() {
            return false;
        }
        let Some(world) = self.level() else {
            return false;
        };
        let old_position = self.position();
        if !self.random_teleport(
            &world,
            x,
            y,
            z,
            true,
            Some(&BlockTag::ENDERMAN_DOES_NOT_TELEPORT_TO),
        ) {
            return false;
        }
        world.game_event_at(
            &vanilla_game_events::TELEPORT,
            old_position,
            &GameEventContext::new(Some(self), None),
        );
        if !self.is_silent() {
            let old_block = BlockPos::containing(old_position.x, old_position.y, old_position.z);
            world.level_event(
                level_events::PARTICLES_ENDERMAN_TELEPORT,
                old_block,
                pack_teleport_offset(old_block, self.block_position()),
                None,
            );
            world.play_sound_at(
                &sound_events::ENTITY_ENDERMAN_TELEPORT,
                self.sound_source(),
                old_position,
                1.0,
                1.0,
                None,
            );
            self.play_sound(&sound_events::ENTITY_ENDERMAN_TELEPORT, 1.0, 1.0);
        }
        true
    }

    /// Vanilla `repeatedlyTryToTeleport`.
    fn repeatedly_try_to_teleport(&self) {
        if self.is_passenger() {
            return;
        }
        for _ in 0..TELEPORT_ATTEMPTS {
            if self.teleport() {
                return;
            }
        }
    }

    /// Vanilla `Enderman.hurtServer`: projectiles never land, thrown potions only hurt as
    /// water, and anything but a living attacker usually makes it teleport.
    fn hurt_server_enderman(&self, world: &World, source: &DamageSource, amount: f32) -> bool {
        if self.is_invulnerable_to(world, source) {
            return false;
        }
        let thrown_potion = source.direct_entity().and_then(|entity| {
            entity
                .downcast_ref::<SplashPotionEntity>()
                .map(ThrowableItemProjectile::get_item)
                .or_else(|| {
                    entity
                        .downcast_ref::<LingeringPotionEntity>()
                        .map(ThrowableItemProjectile::get_item)
                })
        });
        if source.is(&DamageTypeTag::IS_PROJECTILE) && !self.is_passenger() {
            self.repeatedly_try_to_teleport();
            return false;
        }
        if let Some(potion) = thrown_potion {
            let hurts = potion
                .get_or_default(POTION_CONTENTS, PotionContents::empty())
                .is_in_tag(&PotionTag::HURTS_WATER_SENSITIVE_ENTITIES)
                && self.default_hurt_server(world, source, amount);
            self.repeatedly_try_to_teleport();
            return hurts;
        }
        let hurt = self.default_hurt_server(world, source, amount);
        let by_living = source
            .causing_entity()
            .is_some_and(|entity| entity.as_living_entity().is_some());
        if !by_living && rand::random_range(0..STAY_AFTER_HIT_ROLL) != 0 {
            let _ = self.teleport();
        }
        hurt
    }

    /// Vanilla `Enderman.customServerAiStep`: in bright sunlight under open sky it may
    /// drop its target and teleport away.
    fn sunlight_teleport(&self) {
        let Some(world) = self.level() else {
            return;
        };
        let target_change_time = self.state.lock().target_change_time;
        if !world.is_bright_outside()
            || self.tick_count() < target_change_time + MIN_DEAGGRESSION_TIME
        {
            return;
        }
        let br = self.get_light_level_dependent_magic_value();
        if br > SUNLIGHT_TELEPORT_LIGHT
            && world.can_see_sky(self.block_position())
            && rand::random::<f32>() * SUNLIGHT_TELEPORT_ROLL
                < (br - SUNLIGHT_TELEPORT_OFFSET) * 2.0
        {
            let _ = self.set_target(None);
            let _ = self.teleport();
        }
    }

    /// Vanilla `Enderman.setTarget`: a target makes it scream and walk faster.
    fn set_target_enderman(&self, target: Option<&SharedEntity>) -> bool {
        let set = self
            .mob_base()
            .set_target(target, |target| self.is_valid_target(target));
        let mut attributes = self.attributes().lock();
        if target.is_none() {
            self.state.lock().target_change_time = 0;
            {
                let mut data = self.entity_data.lock();
                data.creepy.set(false);
                data.stared_at.set(false);
            }
            attributes.remove_modifier(
                vanilla_attributes::MOVEMENT_SPEED,
                &SPEED_MODIFIER_ATTACKING_ID,
            );
        } else {
            self.state.lock().target_change_time = self.tick_count();
            self.entity_data.lock().creepy.set(true);
            if !attributes.has_modifier(
                vanilla_attributes::MOVEMENT_SPEED,
                &SPEED_MODIFIER_ATTACKING_ID,
            ) {
                let _ = attributes.add_modifier(
                    vanilla_attributes::MOVEMENT_SPEED,
                    AttributeModifier {
                        id: SPEED_MODIFIER_ATTACKING_ID,
                        amount: SPEED_MODIFIER_ATTACKING,
                        operation: AttributeModifierOperation::AddValue,
                    },
                    false,
                );
            }
        }
        set
    }

    /// The carried-block part of vanilla `Enderman.dropCustomDeathLoot`: the block's own
    /// drops, as mined with a diamond axe rolled from `enderman_loot_drop`.
    fn drop_carried_block(&self) {
        let (Some(state), Some(world)) = (self.carried_block(), self.level()) else {
            return;
        };
        let mut tool = ItemStack::new(&vanilla_items::DIAMOND_AXE);
        enchantment_helper::enchant_item_from_provider(
            &mut tool,
            &vanilla_enchantment_providers::ENDERMAN_LOOT_DROP,
            world.get_current_difficulty_at(self.block_position()),
            &mut runtime_random(),
        );
        let context = BlockLootContext::new(&world, self.block_position())
            .with_tool(&tool)
            .with_entity(Some(self));
        for item in World::block_drops(state, &context) {
            let _ = self.spawn_at_location(item, 0.0);
        }
    }
}

impl NeutralMob for EndermanEntity {
    fn persistent_anger(&self) -> &SyncMutex<PersistentAnger> {
        &self.persistent_anger
    }

    fn start_persistent_anger_timer(&self) {
        let ticks_per_second = i64::from(TICKS_PER_SECOND);
        self.set_time_to_remain_angry(rand::random_range(
            PERSISTENT_ANGER_SECONDS_MIN * ticks_per_second
                ..=PERSISTENT_ANGER_SECONDS_MAX * ticks_per_second,
        ));
    }
}

impl DefaultEntityPush for EndermanEntity {}

impl Entity for EndermanEntity {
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

    /// Vanilla `projectileReceivesSideEffectsOnHit`: a dodged projectile does nothing.
    fn projectile_receives_side_effects_on_hit(&self, was_hurt: bool) -> bool {
        was_hurt
    }

    fn save_additional(&self, nbt: &mut NbtCompound) {
        self.save_mob(nbt);
        if let Some(state) = self.carried_block() {
            nbt.insert(TAG_CARRIED_BLOCK_STATE, REGISTRY.blocks.state_to_nbt(state));
        }
        self.add_persistent_anger_save_data(nbt);
    }

    fn load_additional(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.load_mob(nbt);
        let carried = nbt
            .get(TAG_CARRIED_BLOCK_STATE)
            .and_then(|state| REGISTRY.blocks.state_from_nbt(state).ok())
            .filter(|state| !state.is_air());
        self.set_carried_block(carried);
        self.read_persistent_anger_save_data(nbt);
    }
}

impl LivingEntity for EndermanEntity {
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
        Some(&sound_events::ENTITY_ENDERMAN_HURT)
    }

    fn death_sound(&self) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_ENDERMAN_DEATH)
    }

    fn hurt_server(&self, world: &World, source: &DamageSource, amount: f32) -> bool {
        self.hurt_server_enderman(world, source, amount)
    }

    fn drop_custom_death_loot(&self, source: &DamageSource, killed_by_player: bool) {
        self.drop_custom_death_loot_mob(source, killed_by_player);
        self.drop_carried_block();
    }

    /// Vanilla `Enderman.canRandomlyTeleportTo`: never onto water.
    fn can_randomly_teleport_to(&self, x: f64, y: f64, z: f64) -> bool {
        let Some(world) = self.level() else {
            return false;
        };
        let below = BlockPos::containing(x, y, z).below();
        !world
            .get_block_state(below)
            .get_fluid_state()
            .fluid_id
            .has_tag(&FluidTag::WATER)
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

    /// Vanilla `Enderman.aiStep`: no jumping, and the anger timer runs.
    fn ai_step(&self, entity: &SharedEntity) -> Option<MoveResult> {
        self.set_jumping(false);
        if let Some(world) = self.level() {
            self.update_persistent_anger(&world, true);
        }
        Monster::monster_ai_step(self, entity)
    }
}

impl Mob for EndermanEntity {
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

    /// Vanilla `getAmbientSound`: a scream while creepy.
    fn ambient_sound(&self) -> Option<SoundEventRef> {
        Some(if self.is_creepy() {
            &sound_events::ENTITY_ENDERMAN_SCREAM
        } else {
            &sound_events::ENTITY_ENDERMAN_AMBIENT
        })
    }

    fn set_target(&self, target: Option<&SharedEntity>) -> bool {
        self.set_target_enderman(target)
    }

    fn custom_server_ai_step(&self, _entity: &SharedEntity) {
        self.sunlight_teleport();
    }

    /// Vanilla `requiresCustomPersistence`: an enderman carrying a block stays.
    fn requires_custom_persistence(&self) -> bool {
        self.is_passenger() || self.is_leashed() || self.carried_block().is_some()
    }
}

impl Monster for EndermanEntity {}

impl PathfinderMob for EndermanEntity {
    /// Vanilla `Enderman.getWalkTargetValue`: every spot is as good as another.
    fn get_walk_target_value_in(&self, _pos: BlockPos, _level: &dyn LevelReader) -> f32 {
        0.0
    }
}
