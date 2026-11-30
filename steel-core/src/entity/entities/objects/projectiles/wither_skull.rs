//! Vanilla `WitherSkull`: the wither's shot. It withers what it hits and explodes; the
//! rare blue "dangerous" skull also breaks blocks as hard as obsidian.

use std::sync::{Arc, Weak};

use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::{NbtCompound, NbtTag};
use steel_macros::entity_behavior;
use steel_registry::entity_type::EntityTypeRef;
use steel_registry::fluid::FluidState;
use steel_registry::vanilla_entity_data::WitherSkullEntityData;
use steel_registry::{vanilla_damage_types, vanilla_entities, vanilla_mob_effects};
use steel_utils::locks::SyncMutex;
use steel_utils::nbt::NbtValueInput as _;
use steel_utils::types::Difficulty;
use steel_utils::{BlockPos, BlockStateId, DowncastType, DowncastTypeKey};

use crate::enchantment_helper::{self, EnchantmentPostAttackContext};
use crate::entity::damage::DamageSource;
use crate::entity::entities::WitherBossEntity;
use crate::entity::entity::EntityEventSource as _;
use crate::entity::{
    AbstractHurtingProjectile, DEFAULT_INERTIA, Entity, EntityBase, EntityBaseLoad,
    EntitySyncedData, HurtingProjectileBase, MobEffectInstance, Projectile, ProjectileBase,
    ProjectileHit, RemovalReason, SharedEntity, next_entity_id,
};
use crate::world::explosion::Explosion;
use crate::world::{ExplosionInteraction, ExplosionOptions, World};

const DANGEROUS_TAG: &str = "dangerous";
/// Vanilla `getInertia` for a dangerous skull.
const DANGEROUS_INERTIA: f32 = 0.73;
/// Vanilla `Math.min(0.8F, resistance)`: what a dangerous skull leaves of a block's
/// blast resistance.
const DANGEROUS_RESISTANCE_CAP: f32 = 0.8;
/// Vanilla `onHitEntity`: an owned skull hits for eight, an ownerless one for five
/// magic, and a kill heals the owner by five.
const OWNED_DAMAGE: f32 = 8.0;
const UNOWNED_DAMAGE: f32 = 5.0;
const KILL_HEAL: f32 = 5.0;
/// Vanilla Wither II for ten seconds on normal and forty on hard.
const NORMAL_WITHER_SECONDS: i32 = 10;
const HARD_WITHER_SECONDS: i32 = 40;
const WITHER_AMPLIFIER: i32 = 1;
const TICKS_PER_SECOND: i32 = 20;
/// Vanilla `onHit`'s explosion.
const EXPLOSION_RADIUS: f32 = 1.0;

/// The wither's skull.
#[entity_behavior(class = "WitherSkull")]
pub struct WitherSkullEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    entity_data: SyncMutex<WitherSkullEntityData>,
    projectile_base: ProjectileBase,
    hurting_projectile_base: HurtingProjectileBase,
}

// SAFETY: This key is owned by Steel and uniquely identifies `WitherSkullEntity`.
unsafe impl DowncastType for WitherSkullEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/wither_skull");
}

impl WitherSkullEntity {
    /// Creates a new skull with no owner.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::with_base(
            entity_type,
            EntityBase::new(id, position, entity_type.dimensions, world),
        )
    }

    /// Loads a saved skull.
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
            entity_data: SyncMutex::new(WitherSkullEntityData::new()),
            projectile_base: ProjectileBase::new(),
            hurting_projectile_base: HurtingProjectileBase::default(),
        }
    }

    /// Vanilla `WitherSkull(level, mob, direction)`: fired by `owner` from its feet,
    /// facing as it faces.
    #[must_use]
    pub fn from_owner(world: &Arc<World>, owner: &SharedEntity, direction: DVec3) -> Self {
        let skull = Self::new(
            &vanilla_entities::WITHER_SKULL,
            next_entity_id(),
            owner.position(),
            Arc::downgrade(world),
        );
        skull.set_velocity(direction.normalize_or_zero() * skull.acceleration_power());
        skull.mark_velocity_sync();
        skull.set_owner_entity(Some(owner));
        skull.set_rotation(owner.rotation());
        skull
    }

    /// Vanilla `isDangerous`.
    #[must_use]
    pub fn is_dangerous(&self) -> bool {
        *self.entity_data.lock().dangerous.get()
    }

    /// Vanilla `setDangerous`.
    pub fn set_dangerous(&self, dangerous: bool) {
        self.entity_data.lock().dangerous.set(dangerous);
    }

    /// Vanilla `onHitEntity`'s wither: ten seconds on normal, forty on hard.
    fn wither_ticks(world: &World) -> Option<i32> {
        match world.difficulty() {
            Difficulty::Normal => Some(NORMAL_WITHER_SECONDS * TICKS_PER_SECOND),
            Difficulty::Hard => Some(HARD_WITHER_SECONDS * TICKS_PER_SECOND),
            Difficulty::Peaceful | Difficulty::Easy => None,
        }
    }
}

impl Entity for WitherSkullEntity {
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

    /// Vanilla `isOnFire`: skulls never show flames.
    fn is_on_fire(&self) -> bool {
        false
    }

    /// Vanilla `getBlockExplosionResistance`: a dangerous skull blasts through anything
    /// a wither may break.
    fn block_explosion_resistance(
        &self,
        _explosion: &dyn Explosion,
        _world: &World,
        _pos: BlockPos,
        state: BlockStateId,
        _fluid: FluidState,
        resistance: f32,
    ) -> f32 {
        if self.is_dangerous() && WitherBossEntity::can_destroy(state) {
            resistance.min(DANGEROUS_RESISTANCE_CAP)
        } else {
            resistance
        }
    }

    fn save_additional(&self, nbt: &mut NbtCompound) {
        self.save_hurting_projectile(nbt);
        nbt.insert(DANGEROUS_TAG, NbtTag::Byte(i8::from(self.is_dangerous())));
    }

    fn load_additional(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.load_hurting_projectile(nbt);
        self.set_dangerous(
            nbt.byte_value(DANGEROUS_TAG)
                .is_some_and(|value| value != 0),
        );
    }
}

impl Projectile for WitherSkullEntity {
    fn projectile_base(&self) -> &ProjectileBase {
        &self.projectile_base
    }

    fn can_hit_entity(&self, entity: &dyn Entity) -> bool {
        self.hurting_can_hit_entity(entity)
    }

    fn on_deflection(&self, by_attack: bool) {
        self.hurting_on_deflection(by_attack);
    }

    /// Vanilla `onHit`: a small explosion where it is, then it is gone.
    fn on_hit(self: Arc<Self>, hit: &ProjectileHit) {
        Arc::clone(&self).projectile_on_hit(hit);
        let Some(world) = self.level() else {
            return;
        };
        let mut options =
            ExplosionOptions::new(self.position(), EXPLOSION_RADIUS, ExplosionInteraction::Mob);
        options.source = Some(Arc::<Self>::clone(&self));
        world.explode(options);
        self.set_removed(RemovalReason::Discarded);
    }

    /// Vanilla `onHitEntity`: wither damage for its owner (who heals on a kill), magic
    /// otherwise, and the Wither effect on normal and hard.
    fn on_hit_entity(self: Arc<Self>, entity: &SharedEntity, _location: DVec3) {
        let Some(world) = entity.level() else {
            return;
        };
        let owner = self
            .get_owner()
            .filter(|owner| owner.as_living_entity().is_some());
        let was_hurt = if let Some(owner) = &owner {
            let direct: SharedEntity = Arc::<Self>::clone(&self);
            let source = DamageSource::environment(&vanilla_damage_types::WITHER_SKULL)
                .with_direct_entity(direct)
                .with_causing_entity(Arc::clone(owner));
            let was_hurt = entity.hurt(&world, &source, OWNED_DAMAGE);
            if was_hurt {
                if entity.is_alive() {
                    let context = EnchantmentPostAttackContext::new(entity, &source);
                    enchantment_helper::do_post_attack_effects(&world, entity.as_ref(), &context);
                } else if let Some(living_owner) = owner.as_living_entity() {
                    living_owner.heal(KILL_HEAL);
                }
            }
            was_hurt
        } else {
            let source = DamageSource::environment(&vanilla_damage_types::MAGIC);
            entity.hurt(&world, &source, UNOWNED_DAMAGE)
        };
        if was_hurt
            && let Some(living) = entity.as_living_entity()
            && let Some(ticks) = Self::wither_ticks(&world)
        {
            let effect_source: &dyn Entity = owner
                .as_deref()
                .unwrap_or_else(|| self.as_entity_event_source());
            living.add_mob_effect_with_source(
                MobEffectInstance::with_duration(
                    vanilla_mob_effects::WITHER,
                    ticks,
                    WITHER_AMPLIFIER,
                ),
                Some(effect_source),
            );
        }
    }

    /// Vanilla `AbstractHurtingProjectile.hurtServer`: skulls cannot be hurt.
    fn hurt(&self, _world: &World, _source: &DamageSource, _amount: f32) -> bool {
        false
    }
}

impl AbstractHurtingProjectile for WitherSkullEntity {
    fn hurting_projectile_base(&self) -> &HurtingProjectileBase {
        &self.hurting_projectile_base
    }

    /// Vanilla `getInertia`: a dangerous skull slows down faster.
    fn get_inertia(&self) -> f32 {
        if self.is_dangerous() {
            DANGEROUS_INERTIA
        } else {
            DEFAULT_INERTIA
        }
    }

    /// Vanilla `shouldBurn`: skulls are not on fire.
    fn should_burn(&self) -> bool {
        false
    }
}

#[cfg(test)]
mod tests;
