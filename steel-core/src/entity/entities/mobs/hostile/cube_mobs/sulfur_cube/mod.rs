//! Vanilla `SulfurCube`: a small cube that hops after slime balls and the blocks it can
//! swallow. A swallowed block (its body item) stills it and gives it the archetypes that
//! list the block: attribute modifiers, buoyancy, a fuse, contact damage, and how hits
//! and pushes move it.
//!
//! VANILLA CLIENT-LOCAL: the goo landing particles.

mod goals;

use std::slice;
use std::sync::{Arc, Weak};

use glam::{DVec3, Vec2};
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_macros::entity_behavior;
use steel_math::trig;
use steel_math::vector::normalize;
use steel_protocol::packets::game::{CTakeItemEntity, SoundSource};
use steel_registry::data_components::components::SulfurCubeContent;
use steel_registry::data_components::vanilla_components::SULFUR_CUBE_CONTENT;
use steel_registry::entity_type::{EntityAttachment, EntityDimensions, EntityTypeRef};
use steel_registry::item_stack::ItemStack;
use steel_registry::item_stack_template::ItemStackTemplate;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::stat::vanilla_stat_types;
use steel_registry::sulfur_cube_archetype::{
    DEFAULT_KNOCKBACK_MODIFIERS, DEFAULT_SOUND_SETTINGS, SulfurCubeArchetype,
    SulfurCubeContactDamage, SulfurCubeExplosionData, SulfurCubeKnockbackModifiers,
    SulfurCubeSoundSettings,
};
use steel_registry::vanilla_damage_type_tags::DamageTypeTag;
use steel_registry::vanilla_entity_data::SulfurCubeEntityData;
use steel_registry::vanilla_game_rules::{MOB_GRIEFING, TNT_EXPLODES};
use steel_registry::vanilla_item_tags::ItemTag;
use steel_registry::{
    REGISTRY, TaggedRegistryExt as _, sound_events, vanilla_attributes, vanilla_entities,
    vanilla_game_events, vanilla_items,
};
use steel_utils::locks::SyncMutex;
use steel_utils::nbt::NbtValueInput as _;
use steel_utils::random::legacy_random::LegacyRandom;
use steel_utils::types::InteractionHand;
use steel_utils::{BlockPos, BlockStateId, ChunkPos, DowncastType, DowncastTypeKey, translations};
use text_components::TextComponent;

use crate::behavior::InteractionResult;
use crate::entity::EntityEventSource as _;
use crate::entity::ai::control::CubeMobMoveControl;
use crate::entity::attribute::AttributeModifier;
use crate::entity::bucketable::{
    self, Bucketable, load_default_data_from_bucket_tag, save_default_data_to_bucket_tag,
};
use crate::entity::damage::DamageSource;
use crate::entity::entities::ItemEntity;
use crate::entity::entities::objects::explosives::{
    PrimedTntEntity, USED_PORTAL_DAMAGE_CALCULATOR,
};
use crate::entity::leash::Leashable as _;
use crate::entity::pushing::EntityPush;
use crate::entity::{
    AbstractCubeMob, AgeableMob, AgeableMobBase, CubeMobBase, ENTITIES, Entity, EntityBase,
    EntityBaseLoad, EntityPose, EntitySpawnReason, EntitySyncedData, LivingEntity,
    LivingEntityBase, Mob, MobBase, PathfinderMob, RemovalReason, SharedEntity, SpawnGroupData,
    SpawnRule, sync_dirty_mob_effects,
};
use crate::inventory::container::Container as _;
use crate::inventory::equipment::EquipmentSlot;
use crate::physics::MoveResult;
use crate::player::Player;
use crate::world::explosion::DefaultExplosionDamageCalculator;
use crate::world::{
    DifficultyInstance, ExplosionInteraction, ExplosionOptions, ServerLevelAccessor, SignalGetter,
    World,
};

/// Vanilla `MAX_SIZE`: adults are this size...
const ADULT_SIZE: i32 = 2;
/// ...and babies vanilla `MIN_SIZE`.
const BABY_SIZE: i32 = 1;
/// Vanilla `SPLIT_COUNT`: a dying adult leaves this many babies.
const SPLIT_COUNT: i32 = 2;
/// Vanilla `setCubeMobHealth`: four health per size.
const HEALTH_PER_SIZE: i32 = 4;
/// Vanilla `PICKUP_TIMER_DURATION`: ticks a sheared cube waits before swallowing again.
const PICKUP_TIMER_DURATION: i32 = 100;
/// Vanilla `PUSH_DISTANCE_THRESHOLD`: a player this close horizontally pushes a full cube.
const PUSH_DISTANCE_THRESHOLD: f32 = 1.3;
/// Vanilla `MAX_PLAYER_PUSH_SPEED`.
const MAX_PLAYER_PUSH_SPEED: f64 = 0.5;
/// Vanilla `PLAYER_PUSH_SPEED_SCALE_MULTIPLIER` and `VEHICLE_PUSH_SPEED_SCALE_MULTIPLIER`.
const PLAYER_PUSH_SPEED_SCALE: f32 = 0.3;
const VEHICLE_PUSH_SPEED_SCALE: f32 = 0.16;
/// Vanilla `VERTICAL_PUSH_MULTIPLIER`: a grounded push also lifts by this much.
const VERTICAL_PUSH_MULTIPLIER: f32 = 0.3;
/// Vanilla `playerPush`: the push grows with twice the player's speed.
const PLAYER_SPEED_FACTOR: f64 = 2.0;
/// Vanilla `HORIZONTAL_HIT_ANGLE_SCALE`, `VERTICAL_HIT_ANGLE_SCALE` and
/// `VERTICAL_POSITION_ANGLE_SCALE`: how much the aim and height of a hit bend a kick.
const HORIZONTAL_HIT_ANGLE_SCALE: f32 = 1.6;
const VERTICAL_HIT_ANGLE_SCALE: f32 = 0.5;
const VERTICAL_POSITION_ANGLE_SCALE: f32 = 0.8;
/// Vanilla `EXTRA_KNOCKBACK_DAMPENING`: effect knockback adds a quarter of its power.
const EXTRA_KNOCKBACK_DAMPENING: f32 = 0.25;
/// Vanilla `knockback`: horizontal kicks keep this fraction of their power...
const KICK_HORIZONTAL_SCALE: f32 = 0.4;
/// ...vertical ones are lifted by this much...
const KICK_VERTICAL_SCALE: f64 = 1.2;
/// ...and both are clamped to this.
const KICK_POWER_LIMIT: f32 = 128.0;
/// Vanilla `getFluidJumpThreshold`: a fifth of its height.
const FLUID_JUMP_THRESHOLD_FRACTION: f64 = 0.2;
/// Vanilla `travelInFluid`: a buoyant cube bobs by this much...
const BUOYANCY_WOBBLE: f32 = 0.2;
/// ...at this rate per tick...
const BUOYANCY_WOBBLE_RATE: f32 = 0.4;
/// ...rising by this much per block of immersion, up to one block.
const BUOYANCY_ACCELERATION: f32 = 0.04;
/// Vanilla `tickFuse`: it explodes from this fraction of its height.
const EXPLOSION_HEIGHT_FRACTION: f64 = 0.0625;
/// Vanilla `getBaseExperienceReward`: adults drop one or two.
const ADULT_MIN_XP: i32 = 1;
const ADULT_XP_SPREAD: i32 = 2;
/// Vanilla `getLightLevelDependentMagicValue`: always fully lit.
const LIGHT_MAGIC_VALUE: f32 = 1.0;
/// Ticks per second, for the push sound cooldown.
const TICKS_PER_SECOND: f32 = 20.0;
const PICKUP_TIMER_TAG: &str = "pickup_timer";
const FROM_BUCKET_TAG: &str = "from_bucket";
const FUSE_TAG: &str = "fuse";
const BUCKET_AGE_TAG: &str = "age";
const BUCKET_AGE_LOCKED_TAG: &str = "age_locked";
/// Vanilla `fuse` when unprimed.
const NO_FUSE: i32 = -1;

/// The unsynced state a sulfur cube keeps.
struct SulfurCubeState {
    /// Vanilla `pickupTimer`.
    pickup_timer: i32,
    /// Vanilla `pushSoundCooldown`.
    push_sound_cooldown: i32,
    /// Vanilla `floatsInLiquids`.
    floats_in_liquids: bool,
    /// Vanilla `explosionData`.
    explosion_data: Option<SulfurCubeExplosionData>,
    /// Vanilla `knockbackModifier`.
    knockback_modifier: SulfurCubeKnockbackModifiers,
    /// Vanilla `soundSettings`.
    sound_settings: SulfurCubeSoundSettings,
    /// Vanilla `fuse`.
    fuse: i32,
    /// Vanilla `contactDamages`.
    contact_damages: Vec<SulfurCubeContactDamage>,
}

impl SulfurCubeState {
    const fn new() -> Self {
        Self {
            pickup_timer: 0,
            push_sound_cooldown: 0,
            floats_in_liquids: false,
            explosion_data: None,
            knockback_modifier: DEFAULT_KNOCKBACK_MODIFIERS,
            sound_settings: DEFAULT_SOUND_SETTINGS,
            fuse: NO_FUSE,
            contact_damages: Vec::new(),
        }
    }
}

/// A sulfur cube.
#[entity_behavior(class = "SulfurCube", spawn_rule)]
pub struct SulfurCubeEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    ageable_base: AgeableMobBase,
    cube_mob_base: CubeMobBase,
    state: SyncMutex<SulfurCubeState>,
    entity_data: SyncMutex<SulfurCubeEntityData>,
}

// SAFETY: The owner-scoped type key uniquely identifies SulfurCubeEntity.
unsafe impl DowncastType for SulfurCubeEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/sulfur_cube");
}

impl SulfurCubeEntity {
    /// Vanilla `checkSulfurCubeSpawnRules`: anywhere.
    pub(crate) const SPAWN_RULE: SpawnRule = |_, _, _, _, _| true;

    /// Creates a sulfur cube.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Loads a saved sulfur cube.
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
        let mut entity_data = SulfurCubeEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);
        Self::register_goals(&mob_base);
        Self {
            base,
            entity_type,
            living_base,
            mob_base,
            ageable_base: AgeableMobBase::new(),
            cube_mob_base: CubeMobBase::new(),
            state: SyncMutex::new(SulfurCubeState::new()),
            entity_data: SyncMutex::new(entity_data),
        }
    }

    /// Vanilla `registerGoals`: the cube goals, then following and seeking items. It has
    /// no targeting goals.
    fn register_goals(mob_base: &MobBase) {
        CubeMobBase::register_goals(mob_base);
        let mut goal_selector = mob_base.goal_selector().lock();
        goal_selector.add_goal(2, goals::tempt_goal());
        goal_selector.add_goal(3, goals::SearchForItemsGoal::new());
    }

    /// Whether `item_stack` is in `#sulfur_cube_swallowable`.
    #[must_use]
    pub fn is_swallowable_item(item_stack: &ItemStack) -> bool {
        REGISTRY
            .items
            .is_in_tag(item_stack.item(), &ItemTag::SULFUR_CUBE_SWALLOWABLE)
    }

    /// Vanilla `isFood`: `#sulfur_cube_food`, which grows babies.
    #[must_use]
    pub fn is_food(item_stack: &ItemStack) -> bool {
        REGISTRY
            .items
            .is_in_tag(item_stack.item(), &ItemTag::SULFUR_CUBE_FOOD)
    }

    /// Vanilla `matchingArchetypes`: every archetype whose items include `item_stack`.
    fn matching_archetypes(item_stack: &ItemStack) -> Vec<&'static SulfurCubeArchetype> {
        if item_stack.is_empty() {
            return Vec::new();
        }
        REGISTRY
            .sulfur_cube_archetypes
            .iter()
            .map(|(_, archetype)| archetype)
            .filter(|archetype| {
                REGISTRY
                    .items
                    .is_in_tag(item_stack.item(), &archetype.items)
            })
            .collect()
    }

    /// Vanilla `hasBodyItem`: it has swallowed a block.
    #[must_use]
    pub fn has_body_item(&self) -> bool {
        !self.equipment_in_slot(EquipmentSlot::Body).is_empty()
    }

    /// Vanilla `getFuse`: ticks until it explodes, or -1 while unprimed.
    #[must_use]
    pub fn fuse(&self) -> i32 {
        self.state.lock().fuse
    }

    /// Vanilla `isPrimed`.
    #[must_use]
    pub fn is_primed(&self) -> bool {
        self.fuse() >= 0
    }

    /// Vanilla `pickupTimer`: ticks before it may swallow again.
    #[must_use]
    pub fn pickup_timer(&self) -> i32 {
        self.state.lock().pickup_timer
    }

    /// Vanilla `canExplode`: a living, unprimed cube with an explosive archetype.
    #[must_use]
    pub fn can_explode(&self) -> bool {
        self.state.lock().explosion_data.is_some()
            && LivingEntity::is_alive(self)
            && !self.is_primed()
    }

    /// Vanilla `primeTime`: lights the fuse, on a short random one when `imminent`.
    /// Returns whether it was lit.
    pub fn prime_time(&self, imminent: bool) -> bool {
        let Some(explosion) = self.state.lock().explosion_data else {
            return false;
        };
        let Some(world) = self.level() else {
            return false;
        };
        if !LivingEntity::is_alive(self) || !world.get_game_rule(&TNT_EXPLODES) || self.is_primed()
        {
            return false;
        }
        let fuse = if imminent {
            PrimedTntEntity::get_random_short_fuse(explosion.fuse)
        } else {
            explosion.fuse
        };
        self.set_invulnerable(true);
        self.state.lock().fuse = fuse;
        self.entity_data.lock().max_fuse.set(fuse);
        self.make_sound(Some(&sound_events::ENTITY_TNT_PRIMED));
        self.game_event(&vanilla_game_events::PRIME_FUSE);
        true
    }

    /// Vanilla `tickFuse`: counts down and explodes at zero.
    fn tick_fuse(self: &Arc<Self>) {
        let (fuse, explosion) = {
            let mut state = self.state.lock();
            if state.fuse > 0 {
                state.fuse -= 1;
            }
            (state.fuse, state.explosion_data)
        };
        let Some(explosion) = explosion else {
            return;
        };
        if fuse != 0 {
            return;
        }
        self.drop_leash();
        let _ = self.living_base.mark_death_processed();
        if let Some(world) = self.level() {
            if world.get_game_rule(&TNT_EXPLODES) {
                self.explode(&world, explosion);
            }
            self.trigger_on_death_mob_effects(RemovalReason::Killed);
        }
        self.set_removed(RemovalReason::Discarded);
    }

    /// The explosion of vanilla `tickFuse`, like primed TNT's.
    fn explode(self: &Arc<Self>, world: &Arc<World>, explosion: SulfurCubeExplosionData) {
        let interaction = if world.get_game_rule(&MOB_GRIEFING) {
            ExplosionInteraction::Tnt
        } else {
            ExplosionInteraction::None
        };
        let position = self.position();
        let center = DVec3::new(
            position.x,
            position.y + f64::from(self.base.dimensions().height) * EXPLOSION_HEIGHT_FRACTION,
            position.z,
        );
        let mut options = ExplosionOptions::new(center, explosion.power as f32, interaction);
        options.source = Some(Arc::clone(self) as SharedEntity);
        options.damage_source = Some(DamageSource::explosion(
            Some(Arc::clone(self) as SharedEntity),
            Some(Arc::clone(self) as SharedEntity),
        ));
        options.fire = explosion.causes_fire;
        if self.base.portal_cooldown() > 0 {
            options.damage_calculator = Some(&USED_PORTAL_DAMAGE_CALCULATOR);
            options.immutable_block_calculator = Some(&USED_PORTAL_DAMAGE_CALCULATOR);
        } else {
            options.immutable_block_calculator = Some(&DefaultExplosionDamageCalculator);
        }
        world.explode(options);
    }

    /// Vanilla `primeWhenOnPoweredPosition`: redstone lights an explosive cube.
    fn prime_when_on_powered_position(&self) {
        if !self.can_explode() {
            return;
        }
        let Some(world) = self.level() else {
            return;
        };
        let here = self.block_position();
        if SignalGetter::get_best_own_or_neighbour_signal(world.as_ref(), here) != 0 {
            let _ = self.prime_time(false);
        }
    }

    /// The archetype half of vanilla `collectEquipmentChanges`: a changed body item
    /// stills or frees the cube and swaps the archetypes it lends.
    fn apply_body_item_change(&self, previous: &ItemStack, current: &ItemStack) {
        if current.is_empty() {
            Self::register_goals(&self.mob_base);
        } else {
            self.mob_base
                .goal_selector()
                .lock()
                .remove_all_goals(self, |_| true);
            self.set_mob_speed(0.0);
        }

        let previous_archetypes = Self::matching_archetypes(previous);
        let current_archetypes = Self::matching_archetypes(current);
        let mut attributes = self.attributes().lock();
        for archetype in &previous_archetypes {
            for modifier in archetype.attribute_modifiers {
                attributes.remove_modifier(modifier.attribute, &modifier.id);
            }
        }
        let mut state = self.state.lock();
        state.floats_in_liquids = false;
        state.explosion_data = None;
        state.contact_damages.clear();
        state.knockback_modifier = DEFAULT_KNOCKBACK_MODIFIERS;
        state.sound_settings = DEFAULT_SOUND_SETTINGS;
        for archetype in &current_archetypes {
            if archetype.buoyant {
                state.floats_in_liquids = true;
            }
            if archetype.explosion.is_some() {
                state.explosion_data = archetype.explosion;
            }
            if let Some(contact_damage) = archetype.contact_damage {
                state.contact_damages.push(contact_damage);
            }
            state.knockback_modifier = archetype.knockback_modifiers;
            state.sound_settings = archetype.sound_settings;
            for modifier in archetype.attribute_modifiers {
                attributes.set_modifier(
                    modifier.attribute,
                    AttributeModifier {
                        id: modifier.id.clone(),
                        amount: modifier.amount,
                        operation: modifier.operation,
                    },
                    false,
                );
            }
        }
    }

    /// Where items it ejects or drops spawn (vanilla's average passenger attachment).
    fn equipment_spawn_offset(&self) -> DVec3 {
        let dimensions = self.base.dimensions();
        dimensions
            .attachments
            .get_average(EntityAttachment::Passenger, dimensions)
    }

    /// Vanilla `equipItem`: an adult swallows `held`, spitting out the block it held.
    /// Returns whether it swallowed.
    pub fn equip_item(&self, held: &ItemStack) -> bool {
        if AgeableMob::is_baby(self) {
            return false;
        }
        let swallowed = self.equipment_in_slot(EquipmentSlot::Body);
        if !swallowed.is_empty() {
            if held.is(swallowed.item()) {
                return false;
            }
            let _ = self
                .spawn_at_location_with_offset(swallowed.clone(), self.equipment_spawn_offset());
        }
        let current = held.copy_with_count(1);
        self.living_base
            .equipment()
            .lock()
            .set(EquipmentSlot::Body, current.clone());
        self.set_guaranteed_drop(EquipmentSlot::Body);
        self.set_persistence_required();
        if !swallowed.is_empty() {
            self.apply_body_item_change(&swallowed, &current);
        }
        self.play_sound(&sound_events::ENTITY_SULFUR_CUBE_ABSORB, 1.0, 1.0);
        true
    }

    /// Vanilla `applyContactDamage`: what it touches takes its archetypes' contact damage,
    /// players always from the cube.
    fn apply_contact_damage(&self, entity: &dyn Entity) {
        let contact_damages = self.state.lock().contact_damages.clone();
        if contact_damages.is_empty() {
            return;
        }
        let Some(world) = self.level() else {
            return;
        };
        let this = world.get_entity_by_id(self.id());
        let mut random = LegacyRandom::from_seed(rand::random());
        for damage in contact_damages {
            let source = match &this {
                Some(this)
                    if damage.attribute_to_source
                        || entity.entity_type() == &vanilla_entities::PLAYER =>
                {
                    DamageSource::direct(damage.damage_type, Arc::clone(this))
                }
                _ => DamageSource::environment(damage.damage_type),
            };
            let _ = entity.hurt(&world, &source, damage.amount.sample(&mut random));
        }
    }

    /// Vanilla `shear`: it spits out its block and waits before swallowing another.
    pub fn shear(&self) {
        let swallowed = self.equipment_in_slot(EquipmentSlot::Body);
        self.living_base
            .equipment()
            .lock()
            .set(EquipmentSlot::Body, ItemStack::empty());
        let _ = self.spawn_at_location_with_offset(swallowed, self.equipment_spawn_offset());
        self.play_sound(&sound_events::ENTITY_SULFUR_CUBE_EJECT, 1.0, 1.0);
        self.state.lock().pickup_timer = PICKUP_TIMER_DURATION;
    }

    /// Vanilla `readyForShearing`.
    #[must_use]
    pub fn ready_for_shearing(&self) -> bool {
        self.has_body_item()
    }

    /// Vanilla `playerPush`: a player walking into a full cube shoves it by their speed.
    fn player_push(&self, player: &Player) {
        if !self.has_body_item() {
            return;
        }
        let pusher: SharedEntity = if player.is_passenger() {
            match player.root_vehicle() {
                Some(root) => root,
                None => return,
            }
        } else {
            match self
                .level()
                .and_then(|world| world.get_entity_by_id(player.id()))
            {
                Some(player) => player,
                None => return,
            }
        };
        let cube_to_pusher = self.position() - pusher.position();
        let pusher_feet = pusher.position().y;
        let cube_bottom = self.position().y;
        let cube_top = cube_bottom + f64::from(self.base.dimensions().height);
        let pusher_top = pusher_feet + f64::from(pusher.base().dimensions().height);
        let horizontal_distance = cube_to_pusher.x.hypot(cube_to_pusher.z);
        if horizontal_distance >= f64::from(PUSH_DISTANCE_THRESHOLD)
            || pusher_feet > cube_top
            || pusher_top <= cube_bottom
        {
            return;
        }
        let knockback = (1.0
            - self
                .attributes()
                .lock()
                .required_value(vanilla_attributes::KNOCKBACK_RESISTANCE))
        .max(0.0);
        let push_direction =
            normalize(DVec3::new(cube_to_pusher.x, 0.0, cube_to_pusher.z)) * knockback;
        let push_speed_scale = if player.is_passenger() {
            VEHICLE_PUSH_SPEED_SCALE
        } else {
            PLAYER_PUSH_SPEED_SCALE
        };
        let player_speed =
            (player.known_speed().length() * PLAYER_SPEED_FACTOR * f64::from(push_speed_scale))
                .clamp(0.0, MAX_PLAYER_PUSH_SPEED);
        let lift = if self.on_ground() {
            knockback * f64::from(VERTICAL_PUSH_MULTIPLIER)
        } else {
            0.0
        };
        let push_velocity = DVec3::new(push_direction.x, lift, push_direction.z) * player_speed;
        self.mark_velocity_sync();
        let sound = {
            let mut state = self.state.lock();
            let threshold = f64::from(state.sound_settings.push_sound_impulse_threshold);
            if push_velocity.length_squared() > threshold * threshold
                && state.push_sound_cooldown <= 0
            {
                state.push_sound_cooldown =
                    (state.sound_settings.push_sound_cooldown * TICKS_PER_SECOND) as i32;
                Some(state.sound_settings.push_sound)
            } else {
                None
            }
        };
        if let Some(sound) = sound {
            self.play_sound(sound, 1.0, 1.0);
        }
        self.set_velocity(self.velocity() + push_velocity);
        self.apply_contact_damage(player);
    }

    /// Vanilla `knockback` with a body item and a hit from an entity: the kick follows the
    /// archetype's power, bent by where the attacker aims and stands.
    fn kick(&self, attacker: &dyn Entity, xd: f64, zd: f64, multiplier: f32) {
        let (modifiers, hit_sound) = {
            let state = self.state.lock();
            (state.knockback_modifier, state.sound_settings.hit_sound)
        };
        let original_horizontal = modifiers.horizontal_power;
        let original_vertical = modifiers.vertical_power;
        let attacker_position = attacker.position();
        let attacker_eyes = DVec3::new(
            attacker_position.x,
            attacker.get_eye_y(),
            attacker_position.z,
        );
        let aim = normalize(attacker.look_angle());
        let center = self.bounding_box().center();
        let angle =
            horizontal_hit_angle_scale(Vec2::new(xd as f32, zd as f32), attacker_eyes, aim, center);
        let power = vertical_hit_angle_power_transfer(
            original_horizontal,
            original_vertical,
            attacker_eyes,
            aim,
            center,
            self.base.dimensions().height,
        );
        let power = vertical_position_angle_power_rotation(
            power,
            original_horizontal,
            original_vertical,
            attacker_position,
            self.position(),
        );
        let knockback_resistance = self
            .attributes()
            .lock()
            .required_value(vanilla_attributes::KNOCKBACK_RESISTANCE);
        let resistance_factor = (1.0 - knockback_resistance) as f32;
        let horizontal = (power.x * multiplier * resistance_factor * KICK_HORIZONTAL_SCALE)
            .clamp(-KICK_POWER_LIMIT, KICK_POWER_LIMIT);
        let vertical =
            (power.y * multiplier * resistance_factor).clamp(-KICK_POWER_LIMIT, KICK_POWER_LIMIT);
        self.mark_velocity_sync();
        let movement = self.velocity();
        let horizontal_knockback =
            normalize(DVec3::new(f64::from(angle.x), 0.0, f64::from(angle.y)))
                * f64::from(horizontal);
        self.set_velocity(DVec3::new(
            movement.x - horizontal_knockback.x,
            movement.y + f64::from(vertical) * KICK_VERTICAL_SCALE,
            movement.z - horizontal_knockback.z,
        ));
        self.play_sound(hit_sound, 1.0, 1.0);
    }

    /// Vanilla `mobInteract` for adults: ignite, shear, feed a block or bucket it.
    fn adult_mob_interact(&self, player: &Player, hand: InteractionHand) -> InteractionResult {
        if self.is_primed() {
            return InteractionResult::Pass;
        }
        let held = player.inventory.lock().get_item_in_hand(hand).clone();
        let igniter =
            held.is(&vanilla_items::FLINT_AND_STEEL) || held.is(&vanilla_items::FIRE_CHARGE);
        if self.can_explode() && igniter {
            let Some(world) = self.level() else {
                return InteractionResult::Pass;
            };
            if !world.get_game_rule(&TNT_EXPLODES) {
                player.send_overlay_message(&TextComponent::translated(
                    translations::BLOCK_MINECRAFT_TNT_DISABLED.msg(),
                ));
                return InteractionResult::Pass;
            }
            let _ = self.prime_time(false);
            let has_infinite_materials = player.has_infinite_materials();
            {
                let mut inventory = player.inventory.lock();
                let used = inventory.get_item_in_hand_mut(hand);
                if used.is(&vanilla_items::FLINT_AND_STEEL) {
                    let _ = player.ancestry_wear(used, 1, has_infinite_materials);
                } else {
                    used.consume(1, has_infinite_materials);
                }
                inventory.set_changed();
            }
            player.award_stat(&vanilla_stat_types::ITEM_USED, held.item());
            return InteractionResult::SuccessServer;
        }
        if held.is(&vanilla_items::SHEARS) && self.ready_for_shearing() {
            self.shear();
            self.game_event_with_source_entity(&vanilla_game_events::SHEAR, Some(player));
            let has_infinite_materials = player.has_infinite_materials();
            let mut inventory = player.inventory.lock();
            let _ = player.ancestry_wear(
                inventory.get_item_in_hand_mut(hand),
                1,
                has_infinite_materials,
            );
            inventory.set_changed();
            // TODO(advancements): PLAYER_SHEARED_EQUIPMENT.
            return InteractionResult::Success;
        }
        if Self::is_swallowable_item(&held) {
            if !self.equip_item(&held) {
                return InteractionResult::Pass;
            }
            let has_infinite_materials = player.has_infinite_materials();
            let mut inventory = player.inventory.lock();
            inventory
                .get_item_in_hand_mut(hand)
                .consume(1, has_infinite_materials);
            inventory.set_changed();
            drop(inventory);
            self.game_event(&vanilla_game_events::ENTITY_INTERACT);
            return InteractionResult::SuccessServer;
        }
        bucketable::bucket_mob_pickup(player, hand, self).unwrap_or(InteractionResult::Pass)
    }
}

/// Vanilla `applyHorizontalHitAngleScale`: turns the kick by how far the attacker aims
/// off the cube.
fn horizontal_hit_angle_scale(
    original: Vec2,
    attacker_position: DVec3,
    aim: DVec3,
    target_center: DVec3,
) -> Vec2 {
    let to_target = normalize(target_center - attacker_position);
    let angle_diff = (aim.x * to_target.z - aim.z * to_target.x)
        .atan2(aim.x * to_target.x + aim.z * to_target.z) as f32;
    rotate(original, angle_diff * HORIZONTAL_HIT_ANGLE_SCALE)
}

/// Vanilla `applyVerticalHitAnglePowerTransfer`: aiming high or low trades horizontal
/// power for vertical.
fn vertical_hit_angle_power_transfer(
    horizontal_power: f32,
    vertical_power: f32,
    attacker_position: DVec3,
    aim: DVec3,
    target_center: DVec3,
    target_height: f32,
) -> Vec2 {
    let half_height = f64::from(0.5 * target_height);
    let to_top = normalize(target_center + DVec3::new(0.0, half_height, 0.0) - attacker_position);
    let to_bottom =
        normalize(target_center - DVec3::new(0.0, half_height, 0.0) - attacker_position);
    let factor =
        steel_math::clamped_lerp(-1.0, 1.0, (aim.y - to_top.y) / (to_bottom.y - to_top.y)) as f32;
    let mut transferred = (factor * VERTICAL_HIT_ANGLE_SCALE).abs();
    if factor < 0.0 {
        transferred = -transferred;
    }
    Vec2::new(
        horizontal_power * (1.0 - transferred),
        vertical_power * (1.0 + transferred),
    )
}

/// Vanilla `applyVerticalPositionAnglePowerRotation`: hits from below lift, from above
/// press down, never beyond the archetype's own powers.
fn vertical_position_angle_power_rotation(
    power: Vec2,
    original_horizontal: f32,
    original_vertical: f32,
    attacker_feet: DVec3,
    target_feet: DVec3,
) -> Vec2 {
    let to_target = target_feet - attacker_feet;
    let horizontal_distance = to_target.x.hypot(to_target.z);
    let angle = (-to_target.y).atan2(horizontal_distance) as f32;
    let mut rotated = rotate(power, -angle * VERTICAL_POSITION_ANGLE_SCALE);
    let horizontal_ratio = if original_horizontal > 0.0 {
        rotated.x.abs() / original_horizontal
    } else {
        0.0
    };
    let vertical_ratio = if original_vertical > 0.0 {
        rotated.y.abs() / original_vertical
    } else {
        0.0
    };
    let max_ratio = horizontal_ratio.max(vertical_ratio);
    if max_ratio > 1.0 {
        rotated *= 1.0 / max_ratio;
    }
    rotated
}

/// Vanilla `Vec2.rotate`.
fn rotate(vector: Vec2, angle: f32) -> Vec2 {
    let cos = trig::cos(angle);
    let sin = trig::sin(angle);
    Vec2::new(
        vector.x * cos - vector.y * sin,
        vector.y * cos + vector.x * sin,
    )
}

impl Entity for SulfurCubeEntity {
    /// Vanilla `SulfurCube.isInvulnerableToPiercingWeapon`: spears still reach a lit cube.
    fn is_invulnerable_to_piercing_weapon(&self) -> bool {
        self.default_is_invulnerable_to_piercing_weapon() && !self.is_primed()
    }

    fn base(&self) -> &EntityBase {
        &self.base
    }

    fn entity_type(&self) -> EntityTypeRef {
        self.entity_type
    }

    /// Vanilla `tick`: the fuse and redstone, then the cube tick.
    fn tick(self: Arc<Self>) {
        self.tick_fuse();
        if self.is_removed() {
            return;
        }
        self.prime_when_on_powered_position();
        let entity: SharedEntity = Arc::<Self>::clone(&self);
        self.tick_living_entity(&entity);
        self.tick_cube_mob();
    }

    fn base_tick(&self) {
        Mob::base_tick_mob(self);
    }

    fn dimensions_for_pose(&self, _pose: EntityPose) -> EntityDimensions {
        self.dimensions_cube_mob()
    }

    fn refresh_dimensions(&self) {
        self.refresh_dimensions_cube_mob();
    }

    fn passenger_attachment_point(&self, _passenger: &dyn Entity) -> DVec3 {
        self.passenger_attachment_point_cube_mob()
    }

    fn synced_data(&self) -> Option<&dyn EntitySyncedData> {
        Some(&self.entity_data)
    }

    fn update_data_before_sync(&self) {
        sync_dirty_mob_effects(&self.living_base, &self.entity_data);
    }

    /// Vanilla `SulfurCube.getSoundSource`.
    fn sound_source(&self) -> SoundSource {
        SoundSource::Neutral
    }

    /// Vanilla `getLightLevelDependentMagicValue`.
    fn get_light_level_dependent_magic_value(&self) -> f32 {
        LIGHT_MAGIC_VALUE
    }

    /// Vanilla `maxUpStep`: a full cube steps up nothing.
    fn max_up_step(&self) -> f32 {
        if self.has_body_item() {
            return 0.0;
        }
        self.attributes()
            .lock()
            .get_value(vanilla_attributes::STEP_HEIGHT)
            .unwrap_or(0.6) as f32
    }

    /// Vanilla `canFreeze`: a swallowed block keeps it from freezing.
    fn can_freeze(&self) -> bool {
        !self.has_body_item() && self.default_living_can_freeze()
    }

    /// Vanilla `getFluidJumpThreshold`.
    fn get_fluid_jump_threshold(&self) -> f64 {
        f64::from(self.base.dimensions().height) * FLUID_JUMP_THRESHOLD_FRACTION
    }

    /// Vanilla `playStepSound`: a full cube steps silently.
    fn play_step_sound(&self, _pos: BlockPos, block_state: BlockStateId) {
        if !self.has_body_item() {
            self.play_block_step_sound(block_state);
        }
    }

    /// Vanilla `playerTouch`: an empty cube never hurts, a full one is pushed.
    fn player_touch(self: Arc<Self>, player: &Arc<Player>) {
        self.player_push(player);
    }

    /// Vanilla splits in `remove`, which only killing and discarding go through.
    fn set_removed(&self, reason: RemovalReason) {
        if reason.should_destroy() {
            self.split_cube_mob();
        }
        self.default_set_removed(reason);
    }

    /// Vanilla `applyImplicitComponents`: a bucket's contents become its body item.
    fn apply_implicit_item_components(&self, item_stack: &ItemStack) {
        if let Some(content) = item_stack.get(SULFUR_CUBE_CONTENT) {
            self.living_base.equipment().lock().set(
                EquipmentSlot::Body,
                content.absorbed_block_item_stack().create(),
            );
            self.set_guaranteed_drop(EquipmentSlot::Body);
            self.set_persistence_required();
        }
    }

    fn save_additional(&self, nbt: &mut NbtCompound) {
        self.save_mob(nbt);
        self.save_ageable_mob(nbt);
        self.save_cube_mob(nbt);
        let state = self.state.lock();
        nbt.insert(PICKUP_TIMER_TAG, state.pickup_timer);
        nbt.insert(FROM_BUCKET_TAG, i8::from(self.from_bucket()));
        nbt.insert(FUSE_TAG, state.fuse);
    }

    fn load_additional(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        {
            let mut state = self.state.lock();
            state.pickup_timer = nbt.int_value(PICKUP_TIMER_TAG).unwrap_or(0);
            state.fuse = nbt.int_value(FUSE_TAG).unwrap_or(NO_FUSE);
            self.entity_data.lock().max_fuse.set(state.fuse);
        }
        self.set_from_bucket(
            nbt.byte_value(FROM_BUCKET_TAG)
                .is_some_and(|value| value != 0),
        );
        self.load_mob(nbt);
        self.load_ageable_mob(nbt);
        self.load_cube_mob(nbt);
    }
}

impl LivingEntity for SulfurCubeEntity {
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

    fn sound_volume(&self) -> f32 {
        self.sound_volume_cube_mob()
    }

    fn hurt_sound(&self, _source: &DamageSource) -> Option<SoundEventRef> {
        Some(if self.is_tiny() {
            &sound_events::ENTITY_SMALL_SULFUR_CUBE_HURT
        } else {
            &sound_events::ENTITY_SULFUR_CUBE_HURT
        })
    }

    fn death_sound(&self) -> Option<SoundEventRef> {
        Some(if self.is_tiny() {
            &sound_events::ENTITY_SMALL_SULFUR_CUBE_DEATH
        } else {
            &sound_events::ENTITY_SULFUR_CUBE_DEATH
        })
    }

    /// Vanilla `hurtServer`: fire and explosions light an explosive cube, and a
    /// swallowed block shields it from blows, which still kick it.
    fn hurt_server(&self, world: &World, source: &DamageSource, amount: f32) -> bool {
        if self.has_body_item() {
            if self.can_explode() {
                let burning_arrow = source.direct_entity().is_some_and(|direct| {
                    direct.as_abstract_arrow().is_some() && direct.is_on_fire()
                });
                if source.is(&DamageTypeTag::IS_FIRE) || burning_arrow {
                    let _ = self.prime_time(false);
                } else if source.is(&DamageTypeTag::IS_EXPLOSION) {
                    let _ = self.prime_time(true);
                }
            }
            if source.is(&DamageTypeTag::SULFUR_CUBE_WITH_BLOCK_IMMUNE_TO) {
                self.apply_damage_knockback(source, amount, true);
                return true;
            }
        }
        self.default_hurt_server(world, source, amount)
    }

    /// Vanilla `knockback`: a hit from an entity kicks a full cube.
    fn knockback_from(
        &self,
        power: f64,
        xd: f64,
        zd: f64,
        source: &DamageSource,
        damage: f32,
        comes_from_effect: bool,
    ) {
        let Some(attacker) = source.causing_entity().filter(|_| self.has_body_item()) else {
            self.knockback(power, xd, zd);
            return;
        };
        let multiplier = damage.sqrt()
            * if comes_from_effect {
                power as f32 * EXTRA_KNOCKBACK_DAMPENING
            } else {
                1.0
            };
        self.kick(attacker.as_ref(), xd, zd, multiplier);
    }

    /// Vanilla `canBreatheUnderwater`: a swallowed block lets it breathe.
    fn can_breathe_underwater(&self) -> bool {
        self.has_body_item() || self.entity_type().flags.can_breathe_underwater
    }

    /// Vanilla `travelInFluid`: a buoyant full cube bobs up to the surface.
    fn travel_in_fluid(&self, entity: &SharedEntity, input: DVec3) -> Option<MoveResult> {
        let result = self.default_travel_in_fluid(entity, input);
        if self.has_body_item() && self.state.lock().floats_in_liquids {
            let wobble =
                BUOYANCY_WOBBLE * trig::sin(self.tick_count() as f32 * BUOYANCY_WOBBLE_RATE);
            let contact = self.fluid_contact();
            let fluid_height = if self.is_in_water() {
                contact.water_height()
            } else {
                contact.lava_height()
            };
            let immersion = fluid_height - self.get_fluid_jump_threshold() + f64::from(wobble);
            if immersion > 0.0 {
                self.set_velocity(
                    self.velocity()
                        + DVec3::new(
                            0.0,
                            immersion.min(1.0) * f64::from(BUOYANCY_ACCELERATION),
                            0.0,
                        ),
                );
            }
        }
        result
    }

    fn jump_from_ground(&self) {
        self.jump_from_ground_cube_mob(self.get_jump_power());
    }

    fn server_ai_step(&self, entity: &SharedEntity) {
        Mob::mob_server_ai_step(self, entity);
    }

    fn ai_step(&self, entity: &SharedEntity) -> Option<MoveResult> {
        let result = Mob::mob_ai_step(self, entity);
        AgeableMob::tick_ageable_mob(self);
        result
    }

    /// Vanilla `doPush`: whatever it bumps into also takes its contact damage.
    fn push_entities_in_order(&self, entities: &[SharedEntity]) {
        for entity in entities {
            EntityPush::push_entities_in_order(
                self.as_entity_event_source(),
                slice::from_ref(entity),
            );
            self.apply_contact_damage(entity.as_ref());
        }
    }

    /// Vanilla `collectEquipmentChanges`: a new body item swaps its archetypes.
    fn on_equipment_changes(&self, changes: &[(EquipmentSlot, ItemStack, ItemStack)]) {
        for (slot, previous, current) in changes {
            if *slot == EquipmentSlot::Body {
                self.apply_body_item_change(previous, current);
            }
        }
    }

    /// Vanilla `canUseSlot`: only a living adult wears a body item.
    fn can_use_slot(&self, slot: EquipmentSlot) -> bool {
        if slot == EquipmentSlot::Body {
            return LivingEntity::is_alive(self) && !AgeableMob::is_baby(self);
        }
        true
    }

    /// Vanilla `canDispenserEquipIntoSlot`.
    fn can_dispenser_equip_into_slot(&self, slot: EquipmentSlot) -> bool {
        slot == EquipmentSlot::Body
    }

    /// Vanilla `isEquippableInSlot`: its body holds swallowable blocks.
    fn is_equippable_in_slot(&self, item_stack: &ItemStack, slot: EquipmentSlot) -> bool {
        if slot == EquipmentSlot::Body {
            return Self::is_swallowable_item(item_stack);
        }
        // Vanilla `LivingEntity.isEquippableInSlot`.
        let Some(equippable) = item_stack.get_equippable() else {
            return slot == EquipmentSlot::MainHand && self.can_use_slot(EquipmentSlot::MainHand);
        };
        slot == equippable.slot
            && self.can_use_slot(equippable.slot)
            && equippable.can_be_equipped_by(self.entity_type())
    }

    /// Vanilla `getBaseExperienceReward`: babies drop none.
    fn base_experience_reward(&self) -> i32 {
        if AgeableMob::is_baby(self) {
            0
        } else {
            ADULT_MIN_XP + rand::random_range(0..ADULT_XP_SPREAD)
        }
    }
}

impl Mob for SulfurCubeEntity {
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

    /// Vanilla `SulfurCubeMobMoveControl`: a full cube does not hop.
    fn tick_move_control(&self) {
        if !self.has_body_item() {
            CubeMobMoveControl::tick(self);
        }
    }

    /// Vanilla `SulfurCubeLookControl`: a full cube snaps square to the grid.
    fn tick_look_control(&self) {
        if !self.has_body_item() {
            self.mob_tick_look_control();
            return;
        }
        let y_rot = self.rotation().0;
        let snapped = y_rot - steel_math::wrap_degrees_90(y_rot);
        self.base.set_y_rot(snapped);
        self.set_y_head_rot(snapped);
    }

    fn max_head_x_rot(&self) -> f32 {
        0.0
    }

    /// Vanilla `customServerAiStep`: the pickup and push sound timers run down.
    fn custom_server_ai_step(&self, _entity: &SharedEntity) {
        let mut state = self.state.lock();
        if state.pickup_timer > 0 {
            state.pickup_timer -= 1;
        }
        if state.push_sound_cooldown > 0 {
            state.push_sound_cooldown -= 1;
        }
    }

    fn finalize_spawn(
        &self,
        level: &dyn ServerLevelAccessor,
        difficulty: DifficultyInstance,
        spawn_reason: EntitySpawnReason,
        group_data: Option<SpawnGroupData>,
    ) -> Option<SpawnGroupData> {
        self.finalize_spawn_cube_mob(level, difficulty, spawn_reason, group_data)
    }

    /// Vanilla `mobInteract`: babies eat, adults take blocks, fire, shears and buckets.
    fn mob_interact(&self, player: &Player, hand: InteractionHand) -> InteractionResult {
        if !AgeableMob::is_baby(self) {
            return self.adult_mob_interact(player, hand);
        }
        let held = player.inventory.lock().get_item_in_hand(hand).clone();
        if !Self::is_food(&held) || !self.can_age_up() {
            return InteractionResult::Pass;
        }
        let age = self.get_age();
        self.use_player_item(player, hand);
        self.age_up(
            AgeableMobBase::get_speed_up_seconds_when_feeding(-age),
            true,
        );
        self.make_sound(Some(&sound_events::ENTITY_SMALL_SULFUR_CUBE_EAT));
        InteractionResult::Success
    }

    /// Vanilla `requiresCustomPersistence`: a full or bucketed cube stays.
    fn requires_custom_persistence(&self) -> bool {
        self.is_passenger() || self.is_leashed() || self.has_body_item() || self.from_bucket()
    }

    /// Vanilla `canBeLeashed`: only a full cube.
    fn mob_can_be_leashed(&self) -> bool {
        self.has_body_item()
    }

    /// Vanilla `canPickUpLoot`: only an empty cube.
    fn can_pick_up_loot(&self) -> bool {
        !self.has_body_item()
    }

    /// Vanilla `canHoldItem`: an empty adult takes swallowable blocks.
    fn can_hold_item(&self, item_stack: &ItemStack) -> bool {
        !self.has_body_item() && Self::is_swallowable_item(item_stack) && !AgeableMob::is_baby(self)
    }

    /// Vanilla `pickUpItem`: it swallows one of a swallowable stack once its timer ran
    /// out.
    fn pick_up_item(&self, world: &Arc<World>, item_entity: &ItemEntity) {
        let mut item_stack = item_entity.get_item();
        if !self.can_hold_item(&item_stack) || self.pickup_timer() > 0 {
            return;
        }
        // TODO(advancements): vanilla `onItemPickup`.
        let swallowed = item_stack.split(1);
        self.living_base
            .equipment()
            .lock()
            .set(EquipmentSlot::Body, swallowed);
        self.play_sound(&sound_events::ENTITY_SULFUR_CUBE_ABSORB, 1.0, 1.0);
        self.set_guaranteed_drop(EquipmentSlot::Body);
        // Vanilla `take`, then the item entity drops the stack once it is empty.
        world.broadcast_to_nearby(
            ChunkPos::from_entity_pos(item_entity.position()),
            CTakeItemEntity::new(item_entity.id(), self.id(), 1),
            None,
        );
        if item_stack.is_empty() {
            item_entity.set_removed(RemovalReason::Discarded);
        } else {
            item_entity.set_item(item_stack);
        }
    }

    /// Vanilla `getEquipmentSlotForItem`: swallowable blocks go in the body.
    fn get_equipment_slot_for_item(&self, item_stack: &ItemStack) -> EquipmentSlot {
        if Self::is_swallowable_item(item_stack) {
            return EquipmentSlot::Body;
        }
        match item_stack.get_equippable() {
            Some(equippable) if self.can_use_slot(equippable.slot) => equippable.slot,
            _ => EquipmentSlot::MainHand,
        }
    }
}

impl AgeableMob for SulfurCubeEntity {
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

    /// Vanilla `ageBoundaryReached`: a grown cube becomes adult-sized.
    fn age_boundary_changed(&self, baby: bool) {
        self.refresh_dimensions();
        if !baby {
            self.set_size(ADULT_SIZE, true);
        }
    }

    /// Vanilla `getBreedOffspring`: a size-one cube.
    fn get_breed_offspring(
        &self,
        world: &Arc<World>,
        _partner: &dyn AgeableMob,
    ) -> Option<SharedEntity> {
        let offspring = ENTITIES.create(
            &vanilla_entities::SULFUR_CUBE,
            self.position(),
            Arc::downgrade(world),
        )?;
        if let Some(cube) = offspring.as_cube_mob() {
            cube.set_size(BABY_SIZE, true);
        }
        Some(offspring)
    }
}

impl PathfinderMob for SulfurCubeEntity {}

impl AbstractCubeMob for SulfurCubeEntity {
    fn cube_mob_base(&self) -> &CubeMobBase {
        &self.cube_mob_base
    }

    fn size(&self) -> i32 {
        *self.entity_data.lock().abstract_cube_mob().id_size.get()
    }

    fn set_synced_size(&self, size: i32) {
        self.entity_data
            .lock()
            .abstract_cube_mob_mut()
            .id_size
            .set(size);
    }

    fn jump_sound(&self) -> SoundEventRef {
        if self.is_tiny() {
            &sound_events::ENTITY_SMALL_SULFUR_CUBE_JUMP
        } else {
            &sound_events::ENTITY_SULFUR_CUBE_JUMP
        }
    }

    /// Vanilla `getSquishSound`: a full cube bounces.
    fn squish_sound(&self) -> SoundEventRef {
        if self.is_tiny() {
            &sound_events::ENTITY_SMALL_SULFUR_CUBE_SQUISH
        } else if self.has_body_item() {
            &sound_events::ENTITY_SULFUR_CUBE_BOUNCE
        } else {
            &sound_events::ENTITY_SULFUR_CUBE_SQUISH
        }
    }

    /// Vanilla `setSize`: sizing an adult down to one makes it a baby.
    fn set_size(&self, size: i32, update_health: bool) {
        self.default_set_size(size, update_health);
        if update_health && size == BABY_SIZE && !AgeableMob::is_baby(self) {
            self.set_baby(true);
        }
    }

    /// Vanilla `setCubeMobHealth`: four health per size.
    fn set_cube_mob_health(&self, size: i32) {
        self.attributes().lock().set_base_value(
            vanilla_attributes::MAX_HEALTH,
            f64::from(HEALTH_PER_SIZE * size),
        );
    }

    /// Vanilla `getSplitCount`: two babies, none once lit.
    fn split_count(&self) -> i32 {
        if self.is_primed() { 0 } else { SPLIT_COUNT }
    }

    /// Vanilla `setUpSplitCube`: split cubes are babies.
    fn set_up_split_cube(&self, cube: &dyn AbstractCubeMob, half_size: i32, xd: f32, zd: f32) {
        cube.set_size(half_size, true);
        let position = self.position();
        let split_position = DVec3::new(
            position.x + f64::from(xd),
            position.y + 0.5,
            position.z + f64::from(zd),
        );
        if let Err(error) = cube.try_set_position(split_position) {
            log::debug!("split sulfur cube stays at its parent: {error}");
        }
        cube.set_rotation((rand::random::<f32>() * 360.0, 0.0));
        cube.set_old_position_to_current();
        cube.set_baby(true);
    }

    /// Vanilla `setSpawnSize`: adults spawn at two, babies at one.
    fn set_spawn_size(&self, _difficulty: DifficultyInstance) {
        let size = if AgeableMob::is_baby(self) {
            BABY_SIZE
        } else {
            ADULT_SIZE
        };
        self.set_size(size, true);
    }

    /// Vanilla `canDealDamage`: sulfur cubes never hurt.
    fn can_deal_damage(&self) -> bool {
        false
    }
}

impl Bucketable for SulfurCubeEntity {
    fn from_bucket(&self) -> bool {
        *self.entity_data.lock().from_bucket.get()
    }

    fn set_from_bucket(&self, from_bucket: bool) {
        self.entity_data.lock().from_bucket.set(from_bucket);
    }

    /// Vanilla `saveToBucketTag`: its body item and its age go in the bucket.
    fn save_to_bucket_tag(&self, bucket: &mut ItemStack) {
        save_default_data_to_bucket_tag(self, bucket);
        let swallowed = self.equipment_in_slot(EquipmentSlot::Body);
        // Vanilla `copyFrom(SULFUR_CUBE_CONTENT, this)`: the content of a non-empty body.
        if !swallowed.is_empty()
            && let Ok(template) = ItemStackTemplate::from_stack(&swallowed)
        {
            bucket.set(SULFUR_CUBE_CONTENT, SulfurCubeContent::new(template));
        }
        let age = self.get_age();
        let age_locked = self.is_age_locked();
        bucketable::update_bucket_entity_data(bucket, |tag| {
            tag.insert(BUCKET_AGE_TAG, age);
            tag.insert(BUCKET_AGE_LOCKED_TAG, i8::from(age_locked));
        });
    }

    /// Vanilla `loadFromBucketTag`.
    fn load_from_bucket_tag(&self, tag: &NbtCompound) {
        load_default_data_from_bucket_tag(self, tag);
        self.set_age(tag.int(BUCKET_AGE_TAG).unwrap_or(0));
        self.set_age_locked(
            tag.byte(BUCKET_AGE_LOCKED_TAG)
                .is_some_and(|value| value != 0),
        );
    }

    fn bucket_item_stack(&self) -> ItemStack {
        ItemStack::new(&vanilla_items::SULFUR_CUBE_BUCKET)
    }

    fn pickup_sound(&self) -> SoundEventRef {
        &sound_events::ITEM_BUCKET_FILL_SULFUR_CUBE
    }

    /// Vanilla `canBePickedUpWithBucket`: only with an empty bucket.
    fn can_be_picked_up_with_bucket(&self, item_stack: &ItemStack) -> bool {
        item_stack.is(&vanilla_items::BUCKET)
    }
}
