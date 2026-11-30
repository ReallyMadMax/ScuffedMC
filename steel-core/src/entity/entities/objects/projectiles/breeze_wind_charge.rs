//! Vanilla `BreezeWindCharge`: the breeze's wind charge, a bigger burst than the
//! player's, which flies straight and knocks entities back without breaking blocks.

use std::sync::Arc;
use std::sync::Weak;

use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_macros::entity_behavior;
use steel_protocol::packets::game::ExplosionParticlePalette;
use steel_registry::entity_type::EntityTypeRef;
use steel_registry::particle_type::ParticleData;
use steel_registry::sound_event::SoundEventHolder;
use steel_registry::vanilla_block_tags::BlockTag;
use steel_registry::vanilla_entity_type_tags::EntityTypeTag;
use steel_registry::{REGISTRY, TaggedRegistryExt as _, sound_events, vanilla_particle_types};
use steel_utils::{DowncastType, DowncastTypeKey, WorldAabb};

use crate::entity::damage::DamageSource;
use crate::entity::{
    AbstractHurtingProjectile, AbstractWindCharge, Entity, EntityBase, EntityBaseLoad,
    EntityMoveError, HurtingProjectileBase, Projectile, ProjectileBase, ProjectileHit,
    SharedEntity,
};
use crate::world::{
    ClipHitResult, ExplosionInteraction, ExplosionOptions, SimpleExplosionDamageCalculator, World,
};

/// Vanilla `BreezeWindCharge.RADIUS`.
const EXPLOSION_RADIUS: f32 = 3.0;
const INERTIA: f32 = 1.0;

/// Vanilla `AbstractWindCharge.EXPLOSION_DAMAGE_CALCULATOR`: no knockback multiplier.
static EXPLOSION_DAMAGE_CALCULATOR: SimpleExplosionDamageCalculator =
    SimpleExplosionDamageCalculator::new(
        true,
        false,
        None,
        Some(BlockTag::BLOCKS_WIND_CHARGE_EXPLOSIONS),
    );

/// A wind charge shot by a breeze (vanilla `BreezeWindCharge`).
#[entity_behavior(class = "BreezeWindCharge")]
pub struct BreezeWindChargeEntity {
    /// Common entity fields (id, uuid, position, etc.).
    base: EntityBase,
    /// Vanilla entity type registered for this implementation.
    entity_type: EntityTypeRef,
    /// Shared `Projectile` state (owner / left-owner / has-been-shot).
    projectile_base: ProjectileBase,
    /// Shared `AbstractHurtingProjectile` state (acceleration power).
    hurting_projectile_base: HurtingProjectileBase,
}

// SAFETY: This key is owned by Steel and uniquely identifies `BreezeWindChargeEntity`.
unsafe impl DowncastType for BreezeWindChargeEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/breeze_wind_charge");
}

impl BreezeWindChargeEntity {
    /// Creates a new breeze wind charge with no owner.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::with_base(
            entity_type,
            EntityBase::new(id, position, entity_type.dimensions, world),
        )
    }

    /// Loads a saved breeze wind charge.
    #[must_use]
    pub fn from_saved(entity_type: EntityTypeRef, load: EntityBaseLoad) -> Self {
        Self::with_base(
            entity_type,
            EntityBase::from_load(load, entity_type.dimensions),
        )
    }

    fn with_base(entity_type: EntityTypeRef, base: EntityBase) -> Self {
        let entity = Self {
            base,
            entity_type,
            projectile_base: ProjectileBase::new(),
            hurting_projectile_base: HurtingProjectileBase::new(0.0),
        };
        entity
            .base
            .set_bounding_box(entity.wind_charge_bounding_box(entity.position()));
        entity
    }
}

impl Entity for BreezeWindChargeEntity {
    fn base(&self) -> &EntityBase {
        &self.base
    }

    fn entity_type(&self) -> EntityTypeRef {
        self.entity_type
    }

    fn tick(self: Arc<Self>) {
        self.wind_charge_tick();
    }

    fn is_pickable(&self) -> bool {
        REGISTRY
            .entity_types
            .is_in_tag(self.entity_type, &EntityTypeTag::REDIRECTABLE_PROJECTILE)
    }

    fn can_collide_with(&self, other: &dyn Entity) -> bool {
        self.wind_charge_can_collide_with(other)
    }

    /// Wind charges ignore pushes, including explosion knockback.
    fn push_impulse(&self, _impulse: DVec3) {}

    fn make_bounding_box_at(&self, position: DVec3) -> WorldAabb {
        self.wind_charge_bounding_box(position)
    }

    fn try_set_position(&self, pos: DVec3) -> Result<(), EntityMoveError> {
        self.try_set_position_base(pos)?;
        self.base
            .set_bounding_box(self.wind_charge_bounding_box(pos));
        Ok(())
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

    fn save_additional(&self, nbt: &mut NbtCompound) {
        self.save_hurting_projectile(nbt);
    }

    fn load_additional(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.load_hurting_projectile(nbt);
    }
}

impl Projectile for BreezeWindChargeEntity {
    fn projectile_base(&self) -> &ProjectileBase {
        &self.projectile_base
    }

    fn can_hit_entity(&self, entity: &dyn Entity) -> bool {
        self.wind_charge_can_hit_entity(entity)
    }

    fn on_deflection(&self, by_attack: bool) {
        self.hurting_on_deflection(by_attack);
    }

    fn on_hit(self: Arc<Self>, hit: &ProjectileHit) {
        self.wind_charge_on_hit(hit);
    }

    fn on_hit_entity(self: Arc<Self>, entity: &SharedEntity, _location: DVec3) {
        self.wind_charge_on_hit_entity(entity);
    }

    fn on_hit_block(self: Arc<Self>, hit: &ClipHitResult) {
        self.wind_charge_on_hit_block(hit);
    }

    fn hurt(&self, _world: &World, _source: &DamageSource, _amount: f32) -> bool {
        false
    }
}

impl AbstractHurtingProjectile for BreezeWindChargeEntity {
    fn hurting_projectile_base(&self) -> &HurtingProjectileBase {
        &self.hurting_projectile_base
    }

    fn should_burn(&self) -> bool {
        false
    }

    fn get_inertia(&self) -> f32 {
        INERTIA
    }

    fn get_liquid_inertia(&self) -> f32 {
        INERTIA
    }
}

impl AbstractWindCharge for BreezeWindChargeEntity {
    fn explode(self: Arc<Self>, position: DVec3) {
        let Some(world) = self.level() else {
            return;
        };
        let source: SharedEntity = self;
        let mut options =
            ExplosionOptions::new(position, EXPLOSION_RADIUS, ExplosionInteraction::Trigger);
        options.source = Some(source);
        options.damage_calculator = Some(&EXPLOSION_DAMAGE_CALCULATOR);
        options.immutable_block_calculator = Some(&EXPLOSION_DAMAGE_CALCULATOR);
        options.small_explosion_particle =
            ParticleData::simple(&vanilla_particle_types::GUST_EMITTER_SMALL);
        options.large_explosion_particle =
            ParticleData::simple(&vanilla_particle_types::GUST_EMITTER_LARGE);
        options.block_particles = ExplosionParticlePalette::empty();
        options.explosion_sound =
            SoundEventHolder::registry(&sound_events::ENTITY_BREEZE_WIND_BURST);
        world.explode(options);
    }
}
