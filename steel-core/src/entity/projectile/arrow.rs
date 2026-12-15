//! Vanilla `AbstractArrow`: arrows that fly under gravity, stick in blocks and can be
//! picked back up.
//!
//! Concrete arrows embed [`ArrowBase`] for the unsynced fields and expose their
//! generated `AbstractArrowEntityData` layer through [`AbstractArrowSyncedData`].

use std::sync::Arc;

use glam::DVec3;
use rustc_hash::FxHashSet;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_math::{RAD_TO_DEG_F64, trig, vector};
use steel_protocol::packets::game::{CGameEvent, CTakeItemEntity, GameEventType};
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::data_components::vanilla_components::INTANGIBLE_PROJECTILE;
use steel_registry::item_stack::ItemStack;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_entity_data::{
    AbstractArrowEntityData, ArrowEntityData, SpectralArrowEntityData, TridentEntityData,
};
use steel_registry::vanilla_entity_type_tags::EntityTypeTag;
use steel_registry::{
    REGISTRY, RegistryExt as _, TaggedRegistryExt as _, sound_events, vanilla_damage_types,
    vanilla_entities,
};
use steel_utils::locks::SyncMutex;
use steel_utils::nbt::NbtValueInput as _;
use steel_utils::{BlockStateId, ChunkPos, Identifier, WorldAabb};

use super::{
    ProjectileDeflection, ProjectileHit, compute_margin, get_many_entity_hit_result,
    triangle_random,
};
use crate::behavior::BLOCK_BEHAVIORS;
use crate::behavior::BlockCollisionContext;
use crate::enchantment_helper::{self, EnchantmentDamageContext, EnchantmentPostAttackContext};
use crate::entity::damage::DamageSource;
use crate::entity::spawn::apply_implicit_item_stack_components_to;
use crate::entity::{Entity, LivingEntity, Projectile, RemovalReason, SharedEntity};
use crate::inventory::container::Container as _;
use crate::player::Player;
use crate::portal::PortalProcessor;
use crate::world::ServerLevelAccessor as _;
use crate::world::{ClipBlockShape, ClipFluid, ClipHitResult};

/// Vanilla `AbstractArrow.ARROW_BASE_DAMAGE`.
pub const ARROW_BASE_DAMAGE: f64 = 2.0;
/// Vanilla `AbstractArrow.SHAKE_TIME`.
pub const SHAKE_TIME: i32 = 7;
/// Vanilla `AbstractArrow.getWaterInertia`.
pub const WATER_INERTIA: f32 = 0.6;
/// Vanilla `AbstractArrow.getAirDrag`.
const AIR_DRAG: f32 = 0.99;
/// Vanilla `AbstractArrow.getDefaultGravity`.
pub const ARROW_GRAVITY: f64 = 0.05;
/// Vanilla `AbstractArrow.tickDespawn`: a stuck arrow despawns after a minute.
pub const DESPAWN_LIFE: i32 = 1200;
/// Vanilla `AbstractArrow.shouldFall` probe half-size around the arrow tip.
const FALL_PROBE_INFLATE: f64 = 0.06;
/// Vanilla `AbstractArrow.startFalling` random scale on each axis.
const FALL_VELOCITY_SCALE: f32 = 0.2;
/// Vanilla `AbstractArrow.onHitBlock` backs off the hit by this much along each axis.
const BLOCK_HIT_BACKOFF: f32 = 0.05;
/// Vanilla `AbstractArrow.onHitEntity` sets burning targets alight for five seconds.
const BURNING_HIT_IGNITE_SECONDS: f32 = 5.0;
/// Vanilla `AbstractArrow.onHitEntity` deflects a hit that did no harm at a fifth of
/// the reverse speed.
const HARMLESS_HIT_DEFLECT_POWER: f64 = 0.2;
/// Vanilla `AbstractArrow.onHitEntity` drops the arrow when a harmless hit leaves it
/// slower than this squared speed.
const DEFLECTED_STOP_SPEED_SQR: f64 = 1.0e-7;
/// Vanilla `AbstractArrow.onHitEntity` pickup drop height.
const DEFLECTED_DROP_Y_OFFSET: f64 = 0.1;
/// Vanilla `AbstractArrow.doKnockback` horizontal scale.
const KNOCKBACK_SCALE: f64 = 0.6;
/// Vanilla `AbstractArrow.doKnockback` upward push.
const KNOCKBACK_LIFT: f64 = 0.1;
/// Vanilla `AbstractArrow.FLAG_CRIT`.
const FLAG_CRIT: i8 = 1;
/// Vanilla `setBaseDamageFromMob`: damage per point of draw power, and the triangle bonus
/// (mode per difficulty id, deviation).
const MOB_DAMAGE_PER_POWER: f32 = 2.0;
const MOB_DAMAGE_BONUS_PER_DIFFICULTY: f64 = 0.11;
const MOB_DAMAGE_BONUS_DEVIATION: f64 = 0.574_25;
/// Vanilla `AbstractArrow.FLAG_NOPHYSICS`.
const FLAG_NOPHYSICS: i8 = 2;
/// Vanilla `Mth.clamp(pow * damage, 0.0, 2.147483647E9)` upper bound.
const MAX_ARROW_DAMAGE: f64 = 2.147_483_647e9;

const TAG_LIFE: &str = "life";
const TAG_IN_BLOCK_STATE: &str = "inBlockState";
const TAG_SHAKE: &str = "shake";
const TAG_IN_GROUND: &str = "inGround";
const TAG_PICKUP: &str = "pickup";
const TAG_DAMAGE: &str = "damage";
const TAG_CRIT: &str = "crit";
const TAG_PIERCE_LEVEL: &str = "PierceLevel";
const TAG_SOUND_EVENT: &str = "SoundEvent";
const TAG_ITEM: &str = "item";
const TAG_WEAPON: &str = "weapon";

/// Vanilla `AbstractArrow.Pickup`.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ArrowPickup {
    /// The arrow can never be picked up.
    #[default]
    Disallowed,
    /// Any player can pick the arrow up into their inventory.
    Allowed,
    /// Only players with infinite materials can pick the arrow up (and get nothing).
    CreativeOnly,
}

impl ArrowPickup {
    /// Vanilla `Pickup.byOrdinal`: unknown ordinals read as `DISALLOWED`.
    #[must_use]
    pub const fn by_ordinal(ordinal: i8) -> Self {
        match ordinal {
            1 => Self::Allowed,
            2 => Self::CreativeOnly,
            _ => Self::Disallowed,
        }
    }

    /// The ordinal vanilla's `LEGACY_CODEC` stores.
    #[must_use]
    pub const fn ordinal(self) -> i8 {
        match self {
            Self::Disallowed => 0,
            Self::Allowed => 1,
            Self::CreativeOnly => 2,
        }
    }
}

/// Access to the generated `AbstractArrow` synced data layer of a concrete arrow.
pub trait AbstractArrowSyncedData: Send + Sync {
    /// Vanilla `ID_FLAGS`.
    fn arrow_flags(&self) -> i8;
    /// Sets vanilla `ID_FLAGS`.
    fn set_arrow_flags(&self, flags: i8);
    /// Vanilla `PIERCE_LEVEL`.
    fn pierce_level(&self) -> i8;
    /// Sets vanilla `PIERCE_LEVEL`.
    fn set_pierce_level(&self, pierce_level: i8);
    /// Vanilla `IN_GROUND`.
    fn in_ground(&self) -> bool;
    /// Sets vanilla `IN_GROUND`.
    fn set_in_ground(&self, in_ground: bool);
}

/// Generated entity data that carries the `AbstractArrow` layer.
pub trait HasAbstractArrowData: Send + Sync {
    /// The `AbstractArrow` layer.
    fn arrow_layer(&self) -> &AbstractArrowEntityData;
    /// The mutable `AbstractArrow` layer.
    fn arrow_layer_mut(&mut self) -> &mut AbstractArrowEntityData;
}

macro_rules! impl_has_abstract_arrow_data {
    ($($data:ty),* $(,)?) => {$(
        impl HasAbstractArrowData for $data {
            fn arrow_layer(&self) -> &AbstractArrowEntityData {
                self.abstract_arrow()
            }

            fn arrow_layer_mut(&mut self) -> &mut AbstractArrowEntityData {
                self.abstract_arrow_mut()
            }
        }
    )*};
}

impl_has_abstract_arrow_data!(ArrowEntityData, SpectralArrowEntityData, TridentEntityData);

impl<T: HasAbstractArrowData> AbstractArrowSyncedData for SyncMutex<T> {
    fn arrow_flags(&self) -> i8 {
        *self.lock().arrow_layer().id_flags.get()
    }

    fn set_arrow_flags(&self, flags: i8) {
        self.lock().arrow_layer_mut().id_flags.set(flags);
    }

    fn pierce_level(&self) -> i8 {
        *self.lock().arrow_layer().pierce_level.get()
    }

    fn set_pierce_level(&self, pierce_level: i8) {
        self.lock().arrow_layer_mut().pierce_level.set(pierce_level);
    }

    fn in_ground(&self) -> bool {
        *self.lock().arrow_layer().in_ground.get()
    }

    fn set_in_ground(&self, in_ground: bool) {
        self.lock().arrow_layer_mut().in_ground.set(in_ground);
    }
}

struct ArrowState {
    last_state: Option<BlockStateId>,
    in_ground_time: i32,
    pickup: ArrowPickup,
    shake_time: i32,
    life: i32,
    base_damage: f64,
    sound_event: SoundEventRef,
    piercing_ignore_entity_ids: Option<FxHashSet<i32>>,
    pickup_item_stack: ItemStack,
    fired_from_weapon: Option<ItemStack>,
}

/// The unsynced fields of vanilla `AbstractArrow`.
pub struct ArrowBase {
    state: SyncMutex<ArrowState>,
}

impl ArrowBase {
    /// Vanilla `AbstractArrow` field defaults, with `default_pickup_item` as the pickup
    /// stack and `default_sound` as the hit sound.
    #[must_use]
    pub const fn new(default_pickup_item: ItemStack, default_sound: SoundEventRef) -> Self {
        Self {
            state: SyncMutex::new(ArrowState {
                last_state: None,
                in_ground_time: 0,
                pickup: ArrowPickup::Disallowed,
                shake_time: 0,
                life: 0,
                base_damage: ARROW_BASE_DAMAGE,
                sound_event: default_sound,
                piercing_ignore_entity_ids: None,
                pickup_item_stack: default_pickup_item,
                fired_from_weapon: None,
            }),
        }
    }
}

/// Vanilla `AbstractArrow`.
pub trait AbstractArrow: Projectile {
    /// The arrow's unsynced fields.
    fn arrow_base(&self) -> &ArrowBase;

    /// The arrow's `AbstractArrow` synced data layer.
    fn arrow_synced_data(&self) -> &dyn AbstractArrowSyncedData;

    /// Vanilla `getDefaultPickupItem`.
    fn get_default_pickup_item(&self) -> ItemStack;

    /// Vanilla `getDefaultHitGroundSoundEvent`.
    fn get_default_hit_ground_sound_event(&self) -> SoundEventRef {
        &sound_events::ENTITY_ARROW_HIT
    }

    /// Vanilla `doPostHurtEffects`: runs after the arrow hurts `mob`.
    fn do_post_hurt_effects(&self, _mob: &dyn LivingEntity) {}

    /// Vanilla `getWaterInertia`: the speed kept per tick in water.
    fn water_inertia(&self) -> f32 {
        WATER_INERTIA
    }

    /// Vanilla `setPickupItemStack`. Overrides call
    /// [`Self::arrow_set_pickup_item_stack`] for `super`.
    fn set_pickup_item_stack(&self, stack: ItemStack) {
        self.arrow_set_pickup_item_stack(stack);
    }

    /// Base vanilla `setPickupItemStack`: empty stacks fall back to the default item.
    fn arrow_set_pickup_item_stack(&self, stack: ItemStack) {
        let stack = if stack.is_empty() {
            self.get_default_pickup_item()
        } else {
            stack
        };
        self.arrow_base().state.lock().pickup_item_stack = stack;
    }

    /// Vanilla `getPickupItemStackOrigin`, as a copy.
    fn pickup_item_stack_origin(&self) -> ItemStack {
        self.arrow_base().state.lock().pickup_item_stack.clone()
    }

    /// Vanilla `getPickupItem`.
    fn get_pickup_item(&self) -> ItemStack {
        self.pickup_item_stack_origin()
    }

    /// Vanilla `getWeaponItem`.
    fn weapon_item(&self) -> Option<ItemStack> {
        self.arrow_base().state.lock().fired_from_weapon.clone()
    }

    /// Vanilla `pickup`.
    fn pickup(&self) -> ArrowPickup {
        self.arrow_base().state.lock().pickup
    }

    /// Sets vanilla `pickup`.
    fn set_pickup(&self, pickup: ArrowPickup) {
        self.arrow_base().state.lock().pickup = pickup;
    }

    /// Vanilla `shakeTime`.
    fn shake_time(&self) -> i32 {
        self.arrow_base().state.lock().shake_time
    }

    /// Vanilla `inGroundTime`.
    fn in_ground_time(&self) -> i32 {
        self.arrow_base().state.lock().in_ground_time
    }

    /// Vanilla `life`.
    fn life(&self) -> i32 {
        self.arrow_base().state.lock().life
    }

    /// Vanilla `baseDamage`.
    fn base_damage(&self) -> f64 {
        self.arrow_base().state.lock().base_damage
    }

    /// Vanilla `setBaseDamage`.
    fn set_base_damage(&self, base_damage: f64) {
        self.arrow_base().state.lock().base_damage = base_damage;
    }

    /// Vanilla `setBaseDamageFromMob`: twice the draw `power`, plus a random bonus that
    /// grows with the difficulty.
    fn set_base_damage_from_mob(&self, power: f32) {
        let difficulty = self.level().map_or(0, |world| world.difficulty() as i32);
        self.set_base_damage(
            f64::from(power * MOB_DAMAGE_PER_POWER)
                + triangle_random(
                    f64::from(difficulty) * MOB_DAMAGE_BONUS_PER_DIFFICULTY,
                    MOB_DAMAGE_BONUS_DEVIATION,
                ),
        );
    }

    /// Vanilla `setSoundEvent`.
    fn set_sound_event(&self, sound_event: SoundEventRef) {
        self.arrow_base().state.lock().sound_event = sound_event;
    }

    /// Vanilla `getHitGroundSoundEvent`.
    fn hit_ground_sound_event(&self) -> SoundEventRef {
        self.arrow_base().state.lock().sound_event
    }

    /// Vanilla `isInGround`.
    fn is_in_ground(&self) -> bool {
        self.arrow_synced_data().in_ground()
    }

    /// Vanilla `setInGround`.
    fn set_in_ground(&self, in_ground: bool) {
        self.arrow_synced_data().set_in_ground(in_ground);
    }

    /// Vanilla `isCritArrow`.
    fn is_crit_arrow(&self) -> bool {
        self.arrow_synced_data().arrow_flags() & FLAG_CRIT != 0
    }

    /// Vanilla `setCritArrow`.
    fn set_crit_arrow(&self, crit: bool) {
        self.set_arrow_flag(FLAG_CRIT, crit);
    }

    /// Vanilla `getPierceLevel`.
    fn pierce_level(&self) -> i8 {
        self.arrow_synced_data().pierce_level()
    }

    /// Vanilla `setPierceLevel`.
    fn set_pierce_level(&self, pierce_level: i8) {
        self.arrow_synced_data().set_pierce_level(pierce_level);
    }

    /// Vanilla `setNoPhysics`.
    fn set_arrow_no_physics(&self, no_physics: bool) {
        self.set_no_physics(no_physics);
        self.set_arrow_flag(FLAG_NOPHYSICS, no_physics);
    }

    /// Vanilla `setFlag`.
    fn set_arrow_flag(&self, flag: i8, value: bool) {
        let flags = self.arrow_synced_data().arrow_flags();
        let flags = if value { flags | flag } else { flags & !flag };
        self.arrow_synced_data().set_arrow_flags(flags);
    }

    /// The constructor half of vanilla `AbstractArrow(type, x, y, z, level, pickup,
    /// weapon)` that follows `this(type, level)`: stores the pickup stack, applies its
    /// components, and reads intangibility and the weapon's piercing.
    fn init_arrow(&self, pickup_item_stack: &ItemStack, fired_from_weapon: Option<&ItemStack>) {
        self.arrow_base().state.lock().pickup_item_stack = pickup_item_stack.clone();
        apply_implicit_item_stack_components_to(self.as_entity_event_source(), pickup_item_stack);
        if pickup_item_stack.has(INTANGIBLE_PROJECTILE) {
            self.set_pickup(ArrowPickup::CreativeOnly);
        }
        let Some(weapon) = fired_from_weapon.filter(|weapon| !weapon.is_empty()) else {
            return;
        };
        self.arrow_base().state.lock().fired_from_weapon = Some(weapon.clone());
        let pierce_level = enchantment_helper::piercing_count(weapon, self.entity_type());
        if pierce_level > 0 {
            // Vanilla `(byte)pierceLevel`.
            self.set_pierce_level(pierce_level as i8);
        }
    }

    /// Vanilla `AbstractArrow.setOwner(Entity)`: player owners make a disallowed arrow
    /// pickable, ominous item spawners make it unpickable. Concrete arrows route
    /// [`Projectile::set_owner_entity`] here.
    fn set_arrow_owner(&self, owner: Option<&SharedEntity>) {
        self.projectile_set_owner_entity(owner);
        let Some(owner) = owner else {
            return;
        };
        if owner.as_player().is_some() && self.pickup() == ArrowPickup::Disallowed {
            self.set_pickup(ArrowPickup::Allowed);
        } else if owner.entity_type() == &vanilla_entities::OMINOUS_ITEM_SPAWNER {
            self.set_pickup(ArrowPickup::Disallowed);
        }
    }

    /// Vanilla `AbstractArrow.shoot`: shoots, then restarts the despawn timer.
    fn arrow_shoot(&self, direction: DVec3, power: f32, uncertainty: f32) {
        self.projectile_shoot(direction, power, uncertainty);
        self.arrow_base().state.lock().life = 0;
    }

    /// Vanilla `AbstractArrow.tick`.
    fn arrow_tick(self: Arc<Self>)
    where
        Self: Sized,
    {
        let Some(world) = self.level() else {
            return;
        };
        let physics_enabled = !self.no_physics();
        let movement = self.velocity();
        let block_pos = self.block_position();
        let block_state = world.get_block_state(block_pos);
        if !block_state.is_air() && physics_enabled {
            let shape = BLOCK_BEHAVIORS
                .get_behavior(block_state.get_block())
                .get_collision_shape(
                    block_state,
                    world.as_ref(),
                    block_pos,
                    BlockCollisionContext::empty(),
                );
            let position = self.position();
            if shape
                .iter()
                .any(|aabb| aabb.at_block(block_pos).contains(position))
            {
                self.set_velocity(DVec3::ZERO);
                self.set_in_ground(true);
            }
        }

        {
            let mut state = self.arrow_base().state.lock();
            if state.shake_time > 0 {
                state.shake_time -= 1;
            }
        }

        if self.is_in_water_or_rain() {
            self.clear_fire();
        }

        if self.is_in_ground() && physics_enabled {
            let last_state = self.arrow_base().state.lock().last_state;
            if last_state != Some(block_state) && self.should_fall() {
                self.start_falling();
            } else {
                self.tick_despawn();
            }

            self.arrow_base().state.lock().in_ground_time += 1;
            if self.is_alive() {
                self.apply_effects_from_blocks();
            }
            self.sync_base_fire_freeze_entity_data();
            return;
        }

        self.arrow_base().state.lock().in_ground_time = 0;
        let original_position = self.position();
        if self.is_in_water() {
            self.apply_arrow_inertia(self.water_inertia());
            // VANILLA CLIENT-LOCAL: `addBubbleParticles` spawns client particles only.
        }
        // VANILLA CLIENT-LOCAL: crit arrows add `CRIT` particles client-side only.

        let y_rot = if physics_enabled {
            (trig::atan2(movement.x, movement.z) * RAD_TO_DEG_F64) as f32
        } else {
            (trig::atan2(-movement.x, -movement.z) * RAD_TO_DEG_F64) as f32
        };
        let horizontal = (movement.x * movement.x + movement.z * movement.z).sqrt();
        let x_rot = (trig::atan2(movement.y, horizontal) * RAD_TO_DEG_F64) as f32;
        let (yaw, pitch) = self.rotation();
        self.set_rotation((
            super::lerp_rotation(yaw, y_rot),
            super::lerp_rotation(pitch, x_rot),
        ));
        self.check_left_owner();
        if physics_enabled {
            let block_hit = world.clip_including_border(
                original_position,
                original_position + movement,
                ClipBlockShape::Collider,
                ClipFluid::None,
            );
            self.step_move_and_hit(&block_hit);
        } else {
            self.set_arrow_position(original_position + movement);
            self.apply_effects_from_blocks();
        }

        if !self.is_in_water() {
            self.apply_arrow_inertia(AIR_DRAG);
        }

        if physics_enabled && !self.is_in_ground() {
            self.apply_gravity();
        }

        self.projectile_base_tick();
    }

    /// Moves the arrow to `position` like vanilla `setPos`.
    fn set_arrow_position(&self, position: DVec3) {
        if let Err(error) = self.try_set_position(position) {
            log::debug!("failed to move arrow {}: {error}", self.id());
        }
    }

    /// Vanilla `stepMoveAndHit`: moves to each entity it hits in turn (piercing ones
    /// keep going), else to the block it hits.
    fn step_move_and_hit(self: &Arc<Self>, block_hit: &ClipHitResult)
    where
        Self: Sized,
    {
        while self.is_alive() {
            let initial_position = self.position();
            let mut entities_hit = self.find_hit_entities(initial_position, block_hit.location);
            entities_hit.sort_by(|first, second| {
                initial_position
                    .distance_squared(first.entity.position())
                    .total_cmp(&initial_position.distance_squared(second.entity.position()))
            });
            let next_location = entities_hit
                .first()
                .map_or(block_hit.location, |hit| hit.location);
            self.set_arrow_position(next_location);
            self.apply_effects_from_blocks_between(initial_position, next_location);
            if self
                .base()
                .portal_process()
                .is_some_and(PortalProcessor::is_inside_portal_this_tick)
            {
                self.handle_portal();
            }

            if entities_hit.is_empty() {
                if self.is_alive() && !block_hit.is_miss() {
                    Arc::clone(self).hit_target_or_deflect_self(&ProjectileHit::Block {
                        location: block_hit.location,
                        hit: *block_hit,
                    });
                    self.mark_velocity_sync();
                }
                break;
            } else if self.is_alive() && !self.no_physics() {
                let deflection = self.hit_targets_or_deflect_self(entities_hit);
                self.mark_velocity_sync();
                if self.pierce_level() > 0 && deflection == ProjectileDeflection::None {
                    continue;
                }
                break;
            }
        }
    }

    /// Vanilla `hitTargetsOrDeflectSelf`.
    fn hit_targets_or_deflect_self(
        self: &Arc<Self>,
        entities_hit: Vec<super::EntityHitResult>,
    ) -> ProjectileDeflection
    where
        Self: Sized,
    {
        for hit in entities_hit {
            let deflection =
                Arc::clone(self).hit_target_or_deflect_self(&ProjectileHit::Entity(hit));
            if !self.is_alive() || deflection != ProjectileDeflection::None {
                return deflection;
            }
        }
        ProjectileDeflection::None
    }

    /// Vanilla `findHitEntities`.
    fn find_hit_entities(&self, from: DVec3, to: DVec3) -> Vec<super::EntityHitResult> {
        let Some(world) = self.level() else {
            return Vec::new();
        };
        let search_box = self
            .bounding_box()
            .expand_towards(self.velocity())
            .inflate(1.0);
        let self_id = self.id();
        get_many_entity_hit_result(
            &world,
            from,
            to,
            search_box,
            compute_margin(self.tick_count()),
            |entity| entity.id() != self_id && self.can_hit_entity(entity),
        )
    }

    /// Vanilla `applyInertia`.
    fn apply_arrow_inertia(&self, inertia: f32) {
        self.set_velocity(self.velocity() * f64::from(inertia));
    }

    /// Vanilla `shouldFall`.
    fn should_fall(&self) -> bool {
        let Some(world) = self.level() else {
            return false;
        };
        let position = self.position();
        self.is_in_ground()
            && world.no_collision(WorldAabb::new(
                position.x - FALL_PROBE_INFLATE,
                position.y - FALL_PROBE_INFLATE,
                position.z - FALL_PROBE_INFLATE,
                position.x + FALL_PROBE_INFLATE,
                position.y + FALL_PROBE_INFLATE,
                position.z + FALL_PROBE_INFLATE,
            ))
    }

    /// Vanilla `startFalling`.
    fn start_falling(&self) {
        self.set_in_ground(false);
        let movement = self.velocity();
        self.set_velocity(DVec3::new(
            movement.x * f64::from(rand::random::<f32>() * FALL_VELOCITY_SCALE),
            movement.y * f64::from(rand::random::<f32>() * FALL_VELOCITY_SCALE),
            movement.z * f64::from(rand::random::<f32>() * FALL_VELOCITY_SCALE),
        ));
        self.arrow_base().state.lock().life = 0;
    }

    /// Vanilla `tickDespawn`.
    fn tick_despawn(&self) {
        self.arrow_tick_despawn();
    }

    /// Vanilla `AbstractArrow.tickDespawn`, for overrides of [`Self::tick_despawn`].
    fn arrow_tick_despawn(&self) {
        let life = {
            let mut state = self.arrow_base().state.lock();
            state.life += 1;
            state.life
        };
        if life >= DESPAWN_LIFE {
            self.set_removed(RemovalReason::Discarded);
        }
    }

    /// Vanilla `resetPiercedEntities`.
    fn reset_pierced_entities(&self) {
        if let Some(ids) = &mut self.arrow_base().state.lock().piercing_ignore_entity_ids {
            ids.clear();
        }
    }

    /// Vanilla `AbstractArrow.onHitEntity`.
    fn arrow_on_hit_entity(self: Arc<Self>, entity: &SharedEntity)
    where
        Self: Sized + 'static,
    {
        let Some(world) = self.level() else {
            return;
        };
        let pow = self.velocity().length() as f32;
        let mut arrow_damage = self.base_damage();
        let current_owner = self.get_owner();
        if entity.entity_type() == &steel_registry::vanilla_entities::PARROT
            && let Some(player) = current_owner.as_ref().and_then(|owner| owner.as_player())
            && let Some(server) = player.server.upgrade()
            && let Some(store) = &server.heritage
            && store.powers.shoot_bird(player, entity.id())
        {
            self.set_removed(RemovalReason::Discarded);
            return;
        }
        let this: SharedEntity = Arc::<Self>::clone(&self);
        let damage_source = DamageSource::environment(&vanilla_damage_types::ARROW)
            .with_direct_entity(Arc::clone(&this))
            .with_causing_entity(current_owner.clone().unwrap_or_else(|| Arc::clone(&this)));
        let weapon = self.weapon_item();
        if let Some(weapon) = &weapon {
            arrow_damage = f64::from(enchantment_helper::modify_damage(
                weapon,
                &EnchantmentDamageContext::from_damage_source(entity.entity_type(), &damage_source),
                arrow_damage as f32,
            ));
        }

        let mut damage = (f64::from(pow) * arrow_damage)
            .clamp(0.0, MAX_ARROW_DAMAGE)
            .ceil() as i32;
        let pierce_level = self.pierce_level();
        if pierce_level > 0 {
            let mut state = self.arrow_base().state.lock();
            let ids = state
                .piercing_ignore_entity_ids
                .get_or_insert_with(FxHashSet::default);
            if ids.len() > usize::from(pierce_level.unsigned_abs()) {
                drop(state);
                self.set_removed(RemovalReason::Discarded);
                return;
            }
            ids.insert(entity.id());
        }

        if self.is_crit_arrow() {
            let increase = i64::from(rand::random_range(0..damage / 2 + 2));
            damage = (increase + i64::from(damage)).min(i64::from(i32::MAX)) as i32;
        }

        if let Some(owner) = &current_owner
            && let Some(living_owner) = owner.as_living_entity()
        {
            living_owner.set_last_hurt_mob(Some(entity));
        }

        let remaining_fire_ticks = entity.remaining_fire_ticks();
        if self.is_on_fire() {
            entity.ignite_for_ticks((BURNING_HIT_IGNITE_SECONDS * 20.0).floor() as i32);
        }

        if entity.hurt(&world, &damage_source, damage as f32) {
            if let Some(player) = current_owner.as_ref().and_then(|owner| owner.as_player())
                && let Some(server) = player.server.upgrade()
                && let Some(store) = &server.heritage
            {
                store.powers.arrow_mark(player, entity);
                store.powers.eye_hit(player, self.id(), self.position());
                store.powers.discharge(player, self.id(), entity);
            }
            if let Some(mob) = entity.as_living_entity() {
                if pierce_level <= 0 {
                    mob.set_arrow_count(mob.arrow_count() + 1);
                }
                self.do_knockback(mob, &damage_source);
                if let Some(weapon) = &weapon {
                    enchantment_helper::do_post_attack_effects_with_item_source(
                        &world,
                        entity.as_ref(),
                        weapon.clone(),
                        &EnchantmentPostAttackContext::new(entity, &damage_source),
                    );
                }
                self.do_post_hurt_effects(mob);
                if mob.as_player().is_some()
                    && let Some(owner) = &current_owner
                    && let Some(owner_player) = owner.as_player()
                    && !self.is_silent()
                    && !Arc::ptr_eq(owner, entity)
                {
                    owner_player.send_packet(CGameEvent {
                        event: GameEventType::PlayArrowHitSound,
                        data: 0.0,
                    });
                }
                // TODO(advancements): trigger KILLED_BY_ARROW for player owners.
            }

            self.play_sound(
                self.hit_ground_sound_event(),
                1.0,
                1.2 / (rand::random::<f32>() * 0.2 + 0.9),
            );
            if pierce_level <= 0 {
                self.set_removed(RemovalReason::Discarded);
            }
        } else if entity.projectile_receives_side_effects_on_hit(false) {
            entity.set_remaining_fire_ticks(remaining_fire_ticks);
            let owner = self.projectile_owner_reference();
            if self.deflect(
                ProjectileDeflection::Reverse,
                Some(entity.as_ref()),
                owner,
                false,
            ) {
                self.set_velocity(self.velocity() * HARMLESS_HIT_DEFLECT_POWER);
            }
            if self.velocity().length_squared() < DEFLECTED_STOP_SPEED_SQR {
                if self.pickup() == ArrowPickup::Allowed {
                    let _ = self.spawn_at_location(self.get_pickup_item(), DEFLECTED_DROP_Y_OFFSET);
                }
                self.set_removed(RemovalReason::Discarded);
            }
        }
    }

    /// Vanilla `doKnockback`.
    fn do_knockback(&self, mob: &dyn LivingEntity, damage_source: &DamageSource) {
        let knockback = self.weapon_item().map_or(0.0, |weapon| {
            f64::from(enchantment_helper::modify_knockback(
                &weapon,
                &EnchantmentDamageContext::from_damage_source(mob.entity_type(), damage_source),
                0.0,
            ))
        });
        if knockback <= 0.0 {
            return;
        }
        let resistance = (1.0 - mob.knockback_resistance()).max(0.0);
        let movement = self.velocity();
        let movement = vector::normalize(DVec3::new(movement.x, 0.0, movement.z))
            * (knockback * KNOCKBACK_SCALE * resistance);
        if movement.length_squared() > 0.0 {
            mob.push_impulse(DVec3::new(movement.x, KNOCKBACK_LIFT, movement.z));
        }
    }

    /// Vanilla `AbstractArrow.onHitBlock`.
    fn arrow_on_hit_block(&self, hit: &ClipHitResult) {
        let Some(world) = self.level() else {
            return;
        };
        self.arrow_base().state.lock().last_state = Some(world.get_block_state(hit.block_pos));
        self.projectile_on_hit_block(hit);
        if let Some(owner) = self.get_owner()
            && let Some(player) = owner.as_player()
            && Arc::ptr_eq(&player.get_world(), &world)
            && let Some(server) = player.server.upgrade()
            && let Some(store) = &server.heritage
        {
            store.powers.flashpoint(player, &world, hit.block_pos);
            if store.powers.eye_impact(player, self.id(), hit) {
                let normal = hit.direction.offset_vec().as_dvec3();
                let velocity = self.velocity();
                self.set_arrow_position(hit.location + normal * 0.05);
                self.set_velocity(velocity - 2.0 * normal * velocity.dot(normal));
                self.set_base_damage(self.base_damage() * 2.0);
                self.play_sound(self.hit_ground_sound_event(), 1.0, 1.6);
                return;
            }
            store.powers.hatch(player, self.id());
            store.powers.arrow_contact(
                player,
                hit.location,
                Some(hit.direction.offset_vec().as_dvec3()),
            );
        }
        // TODO: Run `hitBlockEnchantmentEffects` for arrows fired from a weapon once the
        // enchantment `hit_block` effect component is ported.

        let movement = self.velocity();
        let backoff = f64::from(BLOCK_HIT_BACKOFF);
        let offset = DVec3::new(
            java_signum(movement.x),
            java_signum(movement.y),
            java_signum(movement.z),
        ) * backoff;
        self.set_arrow_position(self.position() - offset);
        self.set_velocity(DVec3::ZERO);
        self.play_sound(
            self.hit_ground_sound_event(),
            1.0,
            1.2 / (rand::random::<f32>() * 0.2 + 0.9),
        );
        self.set_in_ground(true);
        self.arrow_base().state.lock().shake_time = SHAKE_TIME;
        self.set_crit_arrow(false);
        self.set_pierce_level(0);
        self.set_sound_event(&sound_events::ENTITY_ARROW_HIT);
        self.reset_pierced_entities();
    }

    /// Vanilla `AbstractArrow.canHitEntity`.
    fn arrow_can_hit_entity(&self, entity: &dyn Entity) -> bool {
        if let Some(target) = entity.as_player()
            && let Some(owner) = self.get_owner()
            && let Some(owner) = owner.as_player()
            && !owner.can_harm_player(target)
        {
            return false;
        }
        self.base_can_hit_entity(entity)
            && self
                .arrow_base()
                .state
                .lock()
                .piercing_ignore_entity_ids
                .as_ref()
                .is_none_or(|ids| !ids.contains(&entity.id()))
    }

    /// Vanilla `AbstractArrow.playerTouch`.
    fn arrow_player_touch(&self, player: &Arc<Player>) {
        if (self.is_in_ground() || self.no_physics())
            && self.shake_time() <= 0
            && self.try_pickup(player)
        {
            // Vanilla `LivingEntity.take`.
            if !self.is_removed()
                && let Some(world) = self.level()
            {
                world.broadcast_to_nearby(
                    ChunkPos::from_entity_pos(self.position()),
                    CTakeItemEntity::new(self.id(), player.id(), 1),
                    None,
                );
            }
            self.set_removed(RemovalReason::Discarded);
        }
    }

    /// Vanilla `tryPickup`.
    fn try_pickup(&self, player: &Player) -> bool {
        self.arrow_try_pickup(player)
    }

    /// Vanilla `AbstractArrow.tryPickup`, for overrides of [`Self::try_pickup`].
    fn arrow_try_pickup(&self, player: &Player) -> bool {
        match self.pickup() {
            ArrowPickup::Disallowed => false,
            ArrowPickup::Allowed => player.inventory.lock().add(&mut self.get_pickup_item()),
            ArrowPickup::CreativeOnly => player.has_infinite_materials(),
        }
    }

    /// Vanilla `AbstractArrow.isAttackable`.
    fn arrow_attackable(&self) -> bool {
        REGISTRY
            .entity_types
            .is_in_tag(self.entity_type(), &EntityTypeTag::REDIRECTABLE_PROJECTILE)
    }

    /// Vanilla `AbstractArrow.addAdditionalSaveData`, after the projectile fields.
    fn save_arrow(&self, nbt: &mut NbtCompound) {
        self.save_projectile(nbt);
        let state = self.arrow_base().state.lock();
        nbt.insert(TAG_LIFE, state.life as i16);
        if let Some(last_state) = state.last_state {
            nbt.insert(TAG_IN_BLOCK_STATE, REGISTRY.blocks.state_to_nbt(last_state));
        }
        nbt.insert(TAG_SHAKE, state.shake_time as i8);
        nbt.insert(TAG_IN_GROUND, i8::from(self.is_in_ground()));
        nbt.insert(TAG_PICKUP, state.pickup.ordinal());
        nbt.insert(TAG_DAMAGE, state.base_damage);
        nbt.insert(TAG_CRIT, i8::from(self.is_crit_arrow()));
        nbt.insert(TAG_PIERCE_LEVEL, self.pierce_level());
        nbt.insert(TAG_SOUND_EVENT, state.sound_event.key.to_string());
        nbt.insert(TAG_ITEM, state.pickup_item_stack.to_nbt_tag_ref());
        if let Some(weapon) = &state.fired_from_weapon {
            nbt.insert(TAG_WEAPON, weapon.to_nbt_tag_ref());
        }
    }

    /// Vanilla `AbstractArrow.readAdditionalSaveData`, after the projectile fields.
    fn load_arrow(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.load_projectile(nbt);
        let sound_event = nbt
            .string(TAG_SOUND_EVENT)
            .and_then(|key| key.to_str().parse::<Identifier>().ok())
            .and_then(|key| REGISTRY.sound_events.by_key(&key))
            .unwrap_or_else(|| self.get_default_hit_ground_sound_event());
        {
            let mut state = self.arrow_base().state.lock();
            state.life = i32::from(nbt.short_value(TAG_LIFE).unwrap_or(0));
            state.last_state = nbt
                .get(TAG_IN_BLOCK_STATE)
                .and_then(|tag| REGISTRY.blocks.state_from_nbt(tag).ok());
            state.shake_time = i32::from(nbt.byte_value(TAG_SHAKE).unwrap_or(0) as u8);
            state.base_damage = nbt.double_value(TAG_DAMAGE).unwrap_or(ARROW_BASE_DAMAGE);
            state.pickup = nbt
                .byte_value(TAG_PICKUP)
                .map_or(ArrowPickup::Disallowed, ArrowPickup::by_ordinal);
            state.sound_event = sound_event;
            state.fired_from_weapon = nbt
                .compound(TAG_WEAPON)
                .and_then(|tag| ItemStack::from_borrowed_compound(&tag));
        }
        self.set_in_ground(
            nbt.byte_value(TAG_IN_GROUND)
                .is_some_and(|value| value != 0),
        );
        self.set_crit_arrow(nbt.byte_value(TAG_CRIT).is_some_and(|value| value != 0));
        self.set_pierce_level(nbt.byte_value(TAG_PIERCE_LEVEL).unwrap_or(0));
        self.set_pickup_item_stack(
            nbt.compound(TAG_ITEM)
                .and_then(|tag| ItemStack::from_borrowed_compound(&tag))
                .unwrap_or_else(|| self.get_default_pickup_item()),
        );
    }
}

/// Java `Math.signum` for doubles.
fn java_signum(value: f64) -> f64 {
    if value > 0.0 {
        1.0
    } else if value < 0.0 {
        -1.0
    } else {
        value
    }
}
