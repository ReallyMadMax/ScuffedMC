//! Vanilla `DragonFireball`: the dragon's shot, which bursts into a lingering cloud of
//! dragon's breath.

use std::sync::{Arc, Weak};

use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_macros::entity_behavior;
use steel_registry::entity_type::EntityTypeRef;
use steel_registry::particle_type::{ParticleData, PowerParticleOption};
use steel_registry::vanilla_entity_data::DragonFireballEntityData;
use steel_registry::{
    MobEffectInstance as RegistryMobEffectInstance, level_events, vanilla_entities,
    vanilla_mob_effects, vanilla_particle_types,
};
use steel_utils::locks::SyncMutex;
use steel_utils::{DowncastType, DowncastTypeKey};

use crate::entity::damage::DamageSource;
use crate::entity::entities::AreaEffectCloudEntity;
use crate::entity::{
    AbstractHurtingProjectile, Entity, EntityBase, EntityBaseLoad, EntitySyncedData,
    HurtingProjectileBase, Projectile, ProjectileBase, ProjectileHit, RemovalReason, SharedEntity,
    next_entity_id,
};
use crate::world::World;

/// Vanilla `SPLASH_RANGE`: a living entity this close takes the cloud's centre.
const SPLASH_RANGE: f64 = 4.0;
/// Vanilla `inflate(4.0, 2.0, 4.0)`: who the burst looks for.
const SPLASH_SEARCH_XZ: f64 = 4.0;
const SPLASH_SEARCH_Y: f64 = 2.0;
/// Vanilla cloud settings.
const CLOUD_RADIUS: f32 = 3.0;
const CLOUD_FINAL_RADIUS: f32 = 7.0;
const CLOUD_DURATION: i32 = 600;
const CLOUD_POTION_DURATION_SCALE: f32 = 0.25;
const BREATH_PARTICLE_POWER: f32 = 1.0;
/// Vanilla `new MobEffectInstance(MobEffects.INSTANT_DAMAGE, 1, 1)`.
const BREATH_EFFECT_DURATION: i32 = 1;
const BREATH_EFFECT_AMPLIFIER: i32 = 1;
/// Vanilla level event data: `-1` silent, `1` with sound.
const SILENT_SPLASH: i32 = -1;
const LOUD_SPLASH: i32 = 1;

/// The dragon's fireball.
#[entity_behavior(class = "DragonFireball")]
pub struct DragonFireballEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    entity_data: SyncMutex<DragonFireballEntityData>,
    projectile_base: ProjectileBase,
    hurting_projectile_base: HurtingProjectileBase,
}

// SAFETY: This key is owned by Steel and uniquely identifies `DragonFireballEntity`.
unsafe impl DowncastType for DragonFireballEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/dragon_fireball");
}

impl DragonFireballEntity {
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
            entity_data: SyncMutex::new(DragonFireballEntityData::new()),
            projectile_base: ProjectileBase::new(),
            hurting_projectile_base: HurtingProjectileBase::default(),
        }
    }

    /// Vanilla `AbstractHurtingProjectile(type, mob, direction, level)`'s motion.
    pub fn assign_directional_movement(&self, direction: DVec3) {
        self.set_velocity(direction.normalize_or_zero() * self.acceleration_power());
    }

    /// Vanilla `onHit`'s burst: a growing cloud of breath, centred on a nearby victim.
    fn burst(&self, world: &Arc<World>) {
        let search =
            self.bounding_box()
                .inflate_xyz(SPLASH_SEARCH_XZ, SPLASH_SEARCH_Y, SPLASH_SEARCH_XZ);
        let victims = world
            .get_entities_of_class_matching(&search, |entity| entity.as_living_entity().is_some());
        let position = self.position();
        let cloud = Arc::new(AreaEffectCloudEntity::new(
            &vanilla_entities::AREA_EFFECT_CLOUD,
            next_entity_id(),
            position,
            Arc::downgrade(world),
        ));
        if let Some(owner) = self.get_owner() {
            cloud.set_owner(Some(&owner));
        }
        cloud.set_custom_particle(ParticleData::new(
            &vanilla_particle_types::DRAGON_BREATH,
            PowerParticleOption::new(BREATH_PARTICLE_POWER),
        ));
        cloud.set_radius(CLOUD_RADIUS);
        cloud.set_duration(CLOUD_DURATION);
        cloud.set_radius_per_tick((CLOUD_FINAL_RADIUS - cloud.radius()) / cloud.duration() as f32);
        cloud.set_potion_duration_scale(CLOUD_POTION_DURATION_SCALE);
        cloud.add_effect(RegistryMobEffectInstance::simple(
            vanilla_mob_effects::INSTANT_DAMAGE,
            BREATH_EFFECT_DURATION,
            BREATH_EFFECT_AMPLIFIER,
        ));
        if let Some(victim) = victims.iter().find(|victim| {
            self.position().distance_squared(victim.position()) < SPLASH_RANGE * SPLASH_RANGE
        }) && let Err(error) = cloud.try_set_position(victim.position())
        {
            log::debug!("failed to centre dragon breath: {error}");
        }
        let data = if self.is_silent() {
            SILENT_SPLASH
        } else {
            LOUD_SPLASH
        };
        world.level_event(
            level_events::PARTICLES_DRAGON_FIREBALL_SPLASH,
            self.block_position(),
            data,
            None,
        );
        if let Err(error) = world.try_add_entity(cloud as SharedEntity) {
            log::debug!("failed to spawn dragon breath: {error}");
        }
        self.set_removed(RemovalReason::Discarded);
    }
}

impl Entity for DragonFireballEntity {
    fn base(&self) -> &EntityBase {
        &self.base
    }

    fn entity_type(&self) -> EntityTypeRef {
        self.entity_type
    }

    fn tick(self: Arc<Self>) {
        self.hurting_projectile_tick();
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

    fn save_additional(&self, nbt: &mut NbtCompound) {
        self.save_hurting_projectile(nbt);
    }

    fn load_additional(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.load_hurting_projectile(nbt);
    }
}

impl Projectile for DragonFireballEntity {
    fn projectile_base(&self) -> &ProjectileBase {
        &self.projectile_base
    }

    fn can_hit_entity(&self, entity: &dyn Entity) -> bool {
        self.hurting_can_hit_entity(entity)
    }

    fn on_deflection(&self, by_attack: bool) {
        self.hurting_on_deflection(by_attack);
    }

    /// Vanilla `onHit`: anything but its own dragon makes it burst.
    fn on_hit(self: Arc<Self>, hit: &ProjectileHit) {
        Arc::clone(&self).projectile_on_hit(hit);
        if let ProjectileHit::Entity(entity_hit) = hit
            && self.owned_by(entity_hit.entity.as_ref())
        {
            return;
        }
        if let Some(world) = self.level() {
            self.burst(&world);
        }
    }

    /// Vanilla `AbstractHurtingProjectile.hurtServer`: fireballs cannot be hurt.
    fn hurt(&self, _world: &World, _source: &DamageSource, _amount: f32) -> bool {
        false
    }
}

impl AbstractHurtingProjectile for DragonFireballEntity {
    fn hurting_projectile_base(&self) -> &HurtingProjectileBase {
        &self.hurting_projectile_base
    }

    /// Vanilla `shouldBurn`: dragon fireballs are not on fire.
    fn should_burn(&self) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use glam::DVec3;
    use steel_registry::vanilla_entities;
    use steel_utils::{ChunkPos, Downcast as _, WorldAabb};

    use super::DragonFireballEntity;
    use crate::bootstrap::init_globals;
    use crate::entity::entities::AreaEffectCloudEntity;
    use crate::entity::{Entity as _, next_entity_id};
    use crate::test_support::{fresh_test_world, insert_ready_full_chunk};

    #[test]
    fn a_burst_leaves_a_growing_cloud_of_breath() {
        init_globals();
        let fixture = fresh_test_world("dragon_fireball_burst");
        let world = &fixture.world;
        insert_ready_full_chunk(world, ChunkPos::new(0, 0));
        let fireball = Arc::new(DragonFireballEntity::new(
            &vanilla_entities::DRAGON_FIREBALL,
            next_entity_id(),
            DVec3::new(8.5, 70.0, 8.5),
            Arc::downgrade(world),
        ));
        world
            .try_add_entity(Arc::<DragonFireballEntity>::clone(&fireball))
            .expect("fireball should attach");

        fireball.burst(world);

        assert!(fireball.is_removed());
        let area = WorldAabb::new(0.0, 60.0, 0.0, 16.0, 80.0, 16.0);
        let clouds = world.get_entities_of_class_matching(&area, |entity| {
            entity.downcast_ref::<AreaEffectCloudEntity>().is_some()
        });
        assert_eq!(clouds.len(), 1);
        let cloud = clouds[0]
            .downcast_ref::<AreaEffectCloudEntity>()
            .expect("a cloud");
        assert!((cloud.radius() - 3.0).abs() < f32::EPSILON);
        assert_eq!(cloud.duration(), 600);
    }
}
