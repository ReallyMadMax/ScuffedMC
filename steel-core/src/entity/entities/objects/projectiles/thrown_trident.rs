//! Vanilla `ThrownTrident`: a thrown trident. It hits one entity for 8 damage (before
//! enchantments), then drops; with loyalty it flies back to its owner.

use std::sync::{Arc, Weak};

use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_macros::entity_behavior;
use steel_protocol::packets::game::SoundSource;
use steel_registry::data_components::vanilla_components::ENCHANTMENT_GLINT_OVERRIDE;
use steel_registry::entity_type::EntityTypeRef;
use steel_registry::item_stack::ItemStack;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_entity_data::TridentEntityData;
use steel_registry::{sound_events, vanilla_damage_types, vanilla_entities, vanilla_items};
use steel_utils::locks::SyncMutex;
use steel_utils::{DowncastType, DowncastTypeKey};

use crate::enchantment_helper::{self, EnchantmentDamageContext, EnchantmentPostAttackContext};
use crate::entity::damage::DamageSource;
use crate::entity::projectile::{
    ARROW_GRAVITY, EntityHitResult, compute_margin, get_entity_hit_result,
};
use crate::entity::{
    AbstractArrow, AbstractArrowSyncedData, ArrowBase, ArrowPickup, Entity, EntityBase,
    EntityBaseLoad, EntityMovementEmission, EntitySyncedData, Projectile, ProjectileBase,
    ProjectileDeflection, RemovalReason, SharedEntity, next_entity_id,
};
use crate::inventory::container::Container as _;
use crate::physics::{MoveResult, MoverType};
use crate::player::Player;
use crate::world::{ClipHitResult, World};

/// Vanilla `onHitEntity`'s damage before enchantments.
const TRIDENT_DAMAGE: f32 = 8.0;
/// Vanilla `getWaterInertia`: tridents barely slow down in water.
const TRIDENT_WATER_INERTIA: f32 = 0.99;
/// A trident lying in the ground this long counts as having dealt damage.
const IN_GROUND_DEALT_DAMAGE_TICKS: i32 = 4;
/// Loyalty pulls the trident up by this much of the height gap per level each tick.
const LOYALTY_VERTICAL_PULL: f64 = 0.015;
/// Loyalty adds this much speed towards the owner per level each tick.
const LOYALTY_ACCELERATION: f64 = 0.05;
const LOYALTY_SPEED_KEPT: f64 = 0.95;
/// A non-player owner catches the trident within its width plus this.
const CATCH_DISTANCE_PADDING: f64 = 1.0;
const DROP_Y_OFFSET: f64 = 0.1_f32 as f64;
/// Vanilla clamps the synced loyalty into a byte.
const MAX_LOYALTY: i32 = 127;
/// A harmless hit reverses the trident's movement scaled by this, per axis.
const DEFLECT_POWER: DVec3 = DVec3::new(0.02, 0.2, 0.02);
/// Shooters throw tridents from just below their eyes.
const OWNER_EYE_OFFSET: f64 = 0.1_f32 as f64;
const RETURN_SOUND_VOLUME: f32 = 10.0;
const DEALT_DAMAGE_TAG: &str = "DealtDamage";

/// Vanilla `ThrownTrident`.
#[entity_behavior(class = "ThrownTrident")]
pub struct ThrownTridentEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    entity_data: SyncMutex<TridentEntityData>,
    projectile_base: ProjectileBase,
    arrow_base: ArrowBase,
    state: SyncMutex<TridentState>,
}

#[derive(Default)]
struct TridentState {
    dealt_damage: bool,
    /// Vanilla `clientSideReturnTridentTickCount`; the server also counts it, so the
    /// return sound plays once.
    return_ticks: i32,
}

// SAFETY: The owner-scoped type key uniquely identifies ThrownTridentEntity.
unsafe impl DowncastType for ThrownTridentEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/thrown_trident");
}

impl ThrownTridentEntity {
    /// Creates an unthrown trident entity.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::with_base(
            entity_type,
            EntityBase::new(id, position, entity_type.dimensions, world),
        )
    }

    /// Loads a saved trident.
    #[must_use]
    pub fn from_saved(entity_type: EntityTypeRef, load: EntityBaseLoad) -> Self {
        Self::with_base(
            entity_type,
            EntityBase::from_load(load, entity_type.dimensions),
        )
    }

    /// Vanilla `ThrownTrident(level, owner, tridentItem)`: `trident_item` thrown from
    /// just below `owner`'s eyes.
    #[must_use]
    pub fn thrown_by(owner: &SharedEntity, id: i32, trident_item: &ItemStack) -> Self {
        let position = owner.position();
        let trident = Self::new(
            &vanilla_entities::TRIDENT,
            id,
            DVec3::new(position.x, owner.get_eye_y() - OWNER_EYE_OFFSET, position.z),
            owner
                .level()
                .map_or_else(Weak::new, |world| Arc::downgrade(&world)),
        );
        trident.init_arrow(trident_item, None);
        trident.set_owner_entity(Some(owner));
        trident.refresh_loyalty();
        trident
            .entity_data
            .lock()
            .thrown_trident_mut()
            .id_foil
            .set(has_foil(trident_item));
        trident
    }

    /// Vanilla `ThrownTrident(level, x, y, z, pickupItemStack)`: an unowned trident, as a
    /// dispenser shoots, fired from the stack it carries.
    #[must_use]
    pub fn at_position(world: &Arc<World>, position: DVec3, trident_item: &ItemStack) -> Self {
        let trident = Self::new(
            &vanilla_entities::TRIDENT,
            next_entity_id(),
            position,
            Arc::downgrade(world),
        );
        trident.init_arrow(trident_item, Some(trident_item));
        trident.refresh_loyalty();
        trident
            .entity_data
            .lock()
            .thrown_trident_mut()
            .id_foil
            .set(has_foil(trident_item));
        trident
    }

    fn with_base(entity_type: EntityTypeRef, base: EntityBase) -> Self {
        Self {
            base,
            entity_type,
            entity_data: SyncMutex::new(TridentEntityData::new()),
            projectile_base: ProjectileBase::new(),
            arrow_base: ArrowBase::new(
                ItemStack::new(&vanilla_items::TRIDENT),
                &sound_events::ITEM_TRIDENT_HIT_GROUND,
            ),
            state: SyncMutex::new(TridentState::default()),
        }
    }

    fn loyalty(&self) -> i32 {
        i32::from(*self.entity_data.lock().thrown_trident().id_loyalty.get())
    }

    /// Vanilla `getLoyaltyFromItem`, stored in the synced loyalty.
    fn refresh_loyalty(&self) {
        let weapon = self.pickup_item_stack_origin();
        let loyalty =
            enchantment_helper::trident_return_to_owner_acceleration(&weapon, self.entity_type)
                .clamp(0, MAX_LOYALTY);
        self.entity_data
            .lock()
            .thrown_trident_mut()
            .id_loyalty
            .set(loyalty as i8);
    }

    /// Whether the trident hit something, so it no longer hurts entities.
    #[must_use]
    pub fn dealt_damage(&self) -> bool {
        self.state.lock().dealt_damage
    }

    /// Vanilla `isAcceptibleReturnOwner`: a live owner that is not a spectating player.
    fn is_acceptable_return_owner(owner: &SharedEntity) -> bool {
        owner.is_alive()
            && owner
                .as_player()
                .is_none_or(|player| !player.is_spectator())
    }

    /// Vanilla `ThrownTrident.tick`'s loyalty return, before the arrow tick. Returns
    /// whether the trident was caught and the tick should stop.
    fn tick_loyalty(&self) -> bool {
        if self.in_ground_time() > IN_GROUND_DEALT_DAMAGE_TICKS {
            self.state.lock().dealt_damage = true;
        }
        let loyalty = self.loyalty();
        if loyalty <= 0 || !(self.dealt_damage() || self.no_physics()) {
            return false;
        }
        let Some(owner) = self.get_owner() else {
            return false;
        };
        if !Self::is_acceptable_return_owner(&owner) {
            if self.pickup() == ArrowPickup::Allowed {
                let _ = self.spawn_at_location(self.get_pickup_item(), DROP_Y_OFFSET);
            }
            self.set_removed(RemovalReason::Discarded);
            return false;
        }
        let owner_position = owner.position();
        let owner_eyes = DVec3::new(owner_position.x, owner.get_eye_y(), owner_position.z);
        let catch_distance = f64::from(owner.base().dimensions().width) + CATCH_DISTANCE_PADDING;
        if owner.as_player().is_none() && self.position().distance(owner_eyes) < catch_distance {
            self.set_removed(RemovalReason::Discarded);
            return true;
        }

        self.set_arrow_no_physics(true);
        let to_owner = owner_eyes - self.position();
        let loyalty = f64::from(loyalty);
        let position = self.position();
        self.set_arrow_position(DVec3::new(
            position.x,
            position.y + to_owner.y * LOYALTY_VERTICAL_PULL * loyalty,
            position.z,
        ));
        self.set_velocity(
            self.velocity() * LOYALTY_SPEED_KEPT
                + to_owner.normalize_or_zero() * (LOYALTY_ACCELERATION * loyalty),
        );
        let first_return_tick = {
            let mut state = self.state.lock();
            let first = state.return_ticks == 0;
            state.return_ticks += 1;
            first
        };
        if first_return_tick {
            self.play_sound(&sound_events::ITEM_TRIDENT_RETURN, RETURN_SOUND_VOLUME, 1.0);
        }
        false
    }

    /// Vanilla `ThrownTrident.onHitEntity`.
    fn on_trident_hit_entity(self: &Arc<Self>, entity: &SharedEntity) {
        let Some(world) = self.level() else {
            return;
        };
        let this: SharedEntity = Arc::<Self>::clone(self);
        let owner = self.get_owner();
        let damage_source = DamageSource::environment(&vanilla_damage_types::TRIDENT)
            .with_direct_entity(Arc::clone(&this))
            .with_causing_entity(owner.unwrap_or_else(|| Arc::clone(&this)));
        let weapon = self.pickup_item_stack_origin();
        let damage = enchantment_helper::modify_damage(
            &weapon,
            &EnchantmentDamageContext::from_damage_source(entity.entity_type(), &damage_source),
            TRIDENT_DAMAGE,
        );
        self.state.lock().dealt_damage = true;
        let was_hurt = entity.hurt(&world, &damage_source, damage);
        if was_hurt {
            // TODO: vanilla also kills the trident when a post-attack effect breaks it.
            enchantment_helper::do_post_attack_effects_with_item_source(
                &world,
                entity.as_ref(),
                weapon,
                &EnchantmentPostAttackContext::new(entity, &damage_source),
            );
            if let Some(mob) = entity.as_living_entity() {
                self.do_knockback(mob, &damage_source);
                self.do_post_hurt_effects(mob);
            }
        }

        if entity.projectile_receives_side_effects_on_hit(was_hurt) {
            self.play_sound(&sound_events::ITEM_TRIDENT_HIT, 1.0, 1.0);
            let owner = self.projectile_owner_reference();
            if self.deflect(
                ProjectileDeflection::Reverse,
                Some(entity.as_ref()),
                owner,
                false,
            ) {
                self.set_velocity(self.velocity() * DEFLECT_POWER);
            }
        }
    }
}

/// Vanilla `ItemStack.hasFoil` for a trident: the glint override, else enchanted.
fn has_foil(item: &ItemStack) -> bool {
    item.get(ENCHANTMENT_GLINT_OVERRIDE)
        .copied()
        .unwrap_or_else(|| item.is_enchanted())
}

impl Entity for ThrownTridentEntity {
    fn base(&self) -> &EntityBase {
        &self.base
    }

    fn entity_type(&self) -> EntityTypeRef {
        self.entity_type
    }

    fn tick(self: Arc<Self>) {
        if self.tick_loyalty() || self.is_removed() {
            return;
        }
        self.arrow_tick();
    }

    fn get_default_gravity(&self) -> f64 {
        ARROW_GRAVITY
    }

    fn sound_source(&self) -> SoundSource {
        SoundSource::Neutral
    }

    fn spawn_data(&self) -> i32 {
        self.get_owner().map_or(0, |owner| owner.id())
    }

    fn restore_owner_reference(&self, owner: &SharedEntity) {
        self.cache_owner_entity(owner);
    }

    fn projectile_owner_uuid(&self) -> Option<uuid::Uuid> {
        self.owner_uuid()
    }

    fn projectile_owner(&self) -> Option<SharedEntity> {
        self.get_owner()
    }

    fn synced_data(&self) -> Option<&dyn EntitySyncedData> {
        Some(&self.entity_data)
    }

    /// Vanilla `ThrownTrident.playerTouch`: only its owner picks up an owned trident.
    fn player_touch(self: Arc<Self>, player: &Arc<Player>) {
        if self.get_owner().is_none() || self.owned_by(player.as_ref()) {
            self.arrow_player_touch(player);
        }
    }

    fn is_pushed_by_fluid(&self) -> bool {
        !self.is_in_ground()
    }

    fn push_impulse(&self, impulse: DVec3) {
        if !self.is_in_ground() {
            self.default_push_impulse(impulse);
        }
    }

    fn move_entity(self: Arc<Self>, mover_type: MoverType, delta: DVec3) -> Option<MoveResult> {
        let result = Arc::clone(&self).default_move_entity(mover_type, delta);
        if mover_type != MoverType::SelfMovement && self.should_fall() {
            self.start_falling();
        }
        result
    }

    fn attackable(&self) -> bool {
        self.arrow_attackable()
    }

    fn movement_emission(&self) -> EntityMovementEmission {
        EntityMovementEmission::None
    }

    fn on_above_bubble_column(&self, drag_down: bool, pos: steel_utils::BlockPos) {
        if !self.is_in_ground() {
            self.on_above_bubble_column_projectile(drag_down, pos);
        }
    }

    fn on_inside_bubble_column(&self, drag_down: bool) {
        if !self.is_in_ground() {
            self.on_inside_bubble_column_projectile(drag_down);
        }
    }

    fn save_additional(&self, nbt: &mut NbtCompound) {
        self.save_arrow(nbt);
        nbt.insert(DEALT_DAMAGE_TAG, self.dealt_damage());
    }

    fn load_additional(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.load_arrow(nbt);
        self.state.lock().dealt_damage = nbt.byte(DEALT_DAMAGE_TAG).is_some_and(|value| value != 0);
        self.refresh_loyalty();
    }
}

impl Projectile for ThrownTridentEntity {
    fn projectile_base(&self) -> &ProjectileBase {
        &self.projectile_base
    }

    fn set_owner_entity(&self, owner: Option<&SharedEntity>) {
        self.set_arrow_owner(owner);
    }

    fn shoot(&self, direction: DVec3, power: f32, uncertainty: f32) {
        self.arrow_shoot(direction, power, uncertainty);
    }

    fn can_hit_entity(&self, entity: &dyn Entity) -> bool {
        self.arrow_can_hit_entity(entity)
    }

    fn should_bounce_on_world_border(&self) -> bool {
        true
    }

    fn on_hit_entity(self: Arc<Self>, entity: &SharedEntity, _location: DVec3) {
        self.on_trident_hit_entity(entity);
    }

    fn on_hit_block(self: Arc<Self>, hit: &ClipHitResult) {
        // The arrow base keeps vanilla's `hitBlockEnchantmentEffects` TODO, which
        // channeling's lightning-rod strike needs.
        self.arrow_on_hit_block(hit);
    }
}

impl AbstractArrow for ThrownTridentEntity {
    fn arrow_base(&self) -> &ArrowBase {
        &self.arrow_base
    }

    fn arrow_synced_data(&self) -> &dyn AbstractArrowSyncedData {
        &self.entity_data
    }

    fn get_default_pickup_item(&self) -> ItemStack {
        ItemStack::new(&vanilla_items::TRIDENT)
    }

    fn get_default_hit_ground_sound_event(&self) -> SoundEventRef {
        &sound_events::ITEM_TRIDENT_HIT_GROUND
    }

    /// Vanilla `getWeaponItem`: the thrown trident itself.
    fn weapon_item(&self) -> Option<ItemStack> {
        Some(self.pickup_item_stack_origin())
    }

    fn water_inertia(&self) -> f32 {
        TRIDENT_WATER_INERTIA
    }

    /// Vanilla `findHitEntities` through `findHitEntity`: the nearest entity, until the
    /// trident has dealt damage.
    fn find_hit_entities(&self, from: DVec3, to: DVec3) -> Vec<EntityHitResult> {
        if self.dealt_damage() {
            return Vec::new();
        }
        let Some(world) = self.level() else {
            return Vec::new();
        };
        let search_box = self
            .bounding_box()
            .expand_towards(self.velocity())
            .inflate(1.0);
        let self_id = self.id();
        get_entity_hit_result(
            &world,
            from,
            to,
            search_box,
            compute_margin(self.tick_count()),
            |entity| entity.id() != self_id && self.can_hit_entity(entity),
        )
        .into_iter()
        .collect()
    }

    /// Vanilla `tryPickup`: also a returning trident its owner touches.
    fn try_pickup(&self, player: &Player) -> bool {
        self.arrow_try_pickup(player)
            || self.no_physics()
                && self.owned_by(player)
                && player.inventory.lock().add(&mut self.get_pickup_item())
    }

    /// Vanilla `tickDespawn`: a pickable trident with loyalty never despawns.
    fn tick_despawn(&self) {
        if self.pickup() != ArrowPickup::Allowed || self.loyalty() <= 0 {
            self.arrow_tick_despawn();
        }
    }
}

#[cfg(test)]
mod tests {
    use steel_registry::{init_vanilla_registry, vanilla_attributes, vanilla_enchantments};
    use steel_utils::ChunkPos;

    use super::*;
    use crate::behavior::init_behaviors;
    use crate::entity::entities::CowEntity;
    use crate::entity::{LivingEntity as _, init_entities, next_entity_id};
    use crate::test_support::{
        TestWorld, enchanted_item, fresh_test_world, insert_ready_full_chunk,
    };

    const OWNER_POS: DVec3 = DVec3::new(4.5, 65.0, 8.5);
    const TARGET_POS: DVec3 = DVec3::new(9.5, 65.0, 8.5);
    const MAX_FLIGHT_TICKS: usize = 20;

    fn world(key: &'static str) -> TestWorld {
        init_vanilla_registry();
        init_behaviors();
        init_entities();
        let fixture = fresh_test_world(key);
        insert_ready_full_chunk(&fixture.world, ChunkPos::new(0, 0));
        fixture
    }

    fn cow(world: &Arc<World>, position: DVec3) -> Arc<CowEntity> {
        let cow = Arc::new(CowEntity::new(
            &vanilla_entities::COW,
            next_entity_id(),
            position,
            Arc::downgrade(world),
        ));
        world
            .try_add_entity(Arc::<CowEntity>::clone(&cow))
            .expect("the cow attaches to the loaded chunk");
        cow
    }

    fn throw(
        world: &Arc<World>,
        owner: &SharedEntity,
        item: &ItemStack,
    ) -> Arc<ThrownTridentEntity> {
        let trident = Arc::new(ThrownTridentEntity::thrown_by(
            owner,
            next_entity_id(),
            item,
        ));
        trident.set_rotation((0.0, 0.0));
        trident.set_velocity(DVec3::new(1.5, 0.0, 0.0));
        world
            .try_add_entity(Arc::<ThrownTridentEntity>::clone(&trident))
            .expect("the trident attaches to the loaded chunk");
        trident
    }

    #[test]
    fn a_trident_hits_once_for_eight_damage_and_drops() {
        let fixture = world("trident_hit");
        let world = &fixture.world;
        let owner: SharedEntity = cow(world, OWNER_POS);
        let target = cow(world, TARGET_POS);
        target
            .attributes()
            .lock()
            .set_base_value(vanilla_attributes::MAX_HEALTH, 20.0);
        target.set_health(20.0);
        let trident = throw(world, &owner, &ItemStack::new(&vanilla_items::TRIDENT));

        for _ in 0..MAX_FLIGHT_TICKS {
            if trident.dealt_damage() {
                break;
            }
            Arc::clone(&trident).tick();
        }

        assert!(trident.dealt_damage());
        assert!((target.get_health() - (20.0 - TRIDENT_DAMAGE)).abs() < f32::EPSILON);
        assert!(
            !trident.is_removed(),
            "a hit trident drops instead of vanishing"
        );
        assert!(
            trident
                .find_hit_entities(trident.position(), TARGET_POS)
                .is_empty()
        );
    }

    #[test]
    fn loyalty_pulls_a_spent_trident_back_to_its_owner() {
        let fixture = world("trident_loyalty");
        let world = &fixture.world;
        let owner: SharedEntity = cow(world, OWNER_POS);
        let item = enchanted_item(
            &vanilla_items::TRIDENT,
            vanilla_enchantments::LOYALTY.key.clone(),
            3,
        );
        let trident = throw(world, &owner, &item);
        assert_eq!(trident.loyalty(), 3);
        trident.set_velocity(DVec3::ZERO);
        trident
            .try_set_position(TARGET_POS)
            .expect("the trident moves inside the chunk");
        trident.state.lock().dealt_damage = true;

        Arc::clone(&trident).tick();

        assert!(
            trident.no_physics(),
            "a returning trident passes through blocks"
        );
        assert!(
            trident.velocity().x < 0.0,
            "it heads back towards its owner"
        );
    }
}
