//! Vanilla `LargeFireball`: the ghast's fireball. It hits for six and explodes, breaking
//! blocks and lighting fires while `mobGriefing` is on.

use std::sync::Arc;
use std::sync::Weak;

use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::{NbtCompound, NbtTag};
use steel_macros::entity_behavior;
use steel_registry::entity_type::EntityTypeRef;
use steel_registry::item_stack::ItemStack;
use steel_registry::vanilla_entity_data::FireballEntityData;
use steel_registry::vanilla_entity_type_tags::EntityTypeTag;
use steel_registry::vanilla_game_rules::MOB_GRIEFING;
use steel_registry::{REGISTRY, TaggedRegistryExt as _, vanilla_damage_types};
use steel_utils::locks::SyncMutex;
use steel_utils::nbt::NbtValueInput as _;
use steel_utils::{DowncastType, DowncastTypeKey};

use crate::enchantment_helper::{self, EnchantmentPostAttackContext};
use crate::entity::damage::DamageSource;
use crate::entity::entity::EntityEventSource as _;
use crate::entity::{
    AbstractHurtingProjectile, Entity, EntityBase, EntityBaseLoad, EntitySyncedData, Fireball,
    HurtingProjectileBase, Projectile, ProjectileBase, ProjectileHit, RemovalReason, SharedEntity,
};
use crate::world::{ExplosionInteraction, ExplosionOptions, World};

/// Vanilla `DEFAULT_EXPLOSION_POWER`.
pub const DEFAULT_EXPLOSION_POWER: i32 = 1;
const EXPLOSION_POWER_TAG: &str = "ExplosionPower";
/// Vanilla `onHitEntity`: a direct hit deals six.
const FIREBALL_DAMAGE: f32 = 6.0;

/// A ghast's fireball (vanilla `LargeFireball`).
#[entity_behavior(class = "LargeFireball")]
pub struct LargeFireballEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    entity_data: SyncMutex<FireballEntityData>,
    projectile_base: ProjectileBase,
    hurting_projectile_base: HurtingProjectileBase,
    explosion_power: SyncMutex<i32>,
}

// SAFETY: This key is owned by Steel and uniquely identifies `LargeFireballEntity`.
unsafe impl DowncastType for LargeFireballEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/large_fireball");
}

impl LargeFireballEntity {
    /// Creates a new fireball with no owner.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::with_base(
            entity_type,
            EntityBase::new(id, position, entity_type.dimensions, world),
        )
    }

    /// Loads a saved fireball.
    #[must_use]
    pub fn from_saved(entity_type: EntityTypeRef, load: EntityBaseLoad) -> Self {
        Self::with_base(
            entity_type,
            EntityBase::from_load(load, entity_type.dimensions),
        )
    }

    fn with_base(entity_type: EntityTypeRef, base: EntityBase) -> Self {
        Self {
            base,
            entity_type,
            entity_data: SyncMutex::new(FireballEntityData::new()),
            projectile_base: ProjectileBase::new(),
            hurting_projectile_base: HurtingProjectileBase::default(),
            explosion_power: SyncMutex::new(DEFAULT_EXPLOSION_POWER),
        }
    }

    /// The explosion power.
    #[must_use]
    pub fn explosion_power(&self) -> i32 {
        *self.explosion_power.lock()
    }

    /// Sets the explosion power.
    pub fn set_explosion_power(&self, explosion_power: i32) {
        *self.explosion_power.lock() = explosion_power;
    }

    /// Vanilla `AbstractHurtingProjectile(type, mob, direction, level)`'s motion: the
    /// normalized `direction` at the acceleration power.
    pub fn assign_directional_movement(&self, direction: DVec3) {
        self.set_velocity(direction.normalize_or_zero() * self.acceleration_power());
    }
}

impl Entity for LargeFireballEntity {
    fn base(&self) -> &EntityBase {
        &self.base
    }

    fn entity_type(&self) -> EntityTypeRef {
        self.entity_type
    }

    fn tick(self: Arc<Self>) {
        self.hurting_projectile_tick();
    }

    /// Vanilla `Projectile.isPickable`: redirectable projectiles can be punched back.
    fn is_pickable(&self) -> bool {
        REGISTRY
            .entity_types
            .is_in_tag(self.entity_type, &EntityTypeTag::REDIRECTABLE_PROJECTILE)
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

    fn play_entity_on_fire_extinguished_sound(&self) {}

    fn save_additional(&self, nbt: &mut NbtCompound) {
        self.save_fireball(nbt);
        nbt.insert(
            EXPLOSION_POWER_TAG,
            NbtTag::Byte(self.explosion_power() as i8),
        );
    }

    fn load_additional(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.load_fireball(nbt);
        let power = nbt
            .byte_value(EXPLOSION_POWER_TAG)
            .map_or(DEFAULT_EXPLOSION_POWER, i32::from);
        self.set_explosion_power(power);
    }
}

impl Projectile for LargeFireballEntity {
    fn projectile_base(&self) -> &ProjectileBase {
        &self.projectile_base
    }

    fn can_hit_entity(&self, entity: &dyn Entity) -> bool {
        self.hurting_can_hit_entity(entity)
    }

    fn on_deflection(&self, by_attack: bool) {
        self.hurting_on_deflection(by_attack);
    }

    /// Vanilla `onHit`: explodes where it is, then is gone.
    fn on_hit(self: Arc<Self>, hit: &ProjectileHit) {
        Arc::clone(&self).projectile_on_hit(hit);
        let Some(world) = self.level() else {
            return;
        };
        let grief = world.get_game_rule(&MOB_GRIEFING);
        let source: SharedEntity = Arc::<Self>::clone(&self);
        let mut options = ExplosionOptions::new(
            self.position(),
            self.explosion_power() as f32,
            ExplosionInteraction::Mob,
        );
        options.source = Some(source);
        options.fire = grief;
        world.explode(options);
        self.set_removed(RemovalReason::Discarded);
    }

    /// Vanilla `onHitEntity`: six fireball damage to what it hits.
    fn on_hit_entity(self: Arc<Self>, entity: &SharedEntity, _location: DVec3) {
        let Some(world) = entity.level() else {
            return;
        };
        let fireball = Arc::clone(&self).into_shared_entity();
        let source = if let Some(owner) = self.get_owner() {
            DamageSource::environment(&vanilla_damage_types::FIREBALL)
                .with_direct_entity(fireball)
                .with_causing_entity(owner)
        } else {
            DamageSource::direct(&vanilla_damage_types::UNATTRIBUTED_FIREBALL, fireball)
        };
        let _ = entity.hurt(&world, &source, FIREBALL_DAMAGE);
        let context = EnchantmentPostAttackContext::new(entity, &source);
        enchantment_helper::do_post_attack_effects(&world, entity.as_ref(), &context);
    }

    fn hurt(&self, _world: &World, _source: &DamageSource, _amount: f32) -> bool {
        false
    }
}

impl AbstractHurtingProjectile for LargeFireballEntity {
    fn hurting_projectile_base(&self) -> &HurtingProjectileBase {
        &self.hurting_projectile_base
    }
}

impl Fireball for LargeFireballEntity {
    fn get_item(&self) -> ItemStack {
        self.entity_data.lock().item_stack.get().clone()
    }

    fn set_item(&self, item: ItemStack) {
        self.entity_data.lock().item_stack.set(item);
    }
}
