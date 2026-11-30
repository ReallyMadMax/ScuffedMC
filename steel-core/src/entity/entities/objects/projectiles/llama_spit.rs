//! Vanilla `LlamaSpit`: what llamas spit at the mobs that hurt them.

use std::f32::consts::PI;
use std::sync::{Arc, Weak};

use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_macros::entity_behavior;
use steel_math::trig;
use steel_protocol::packets::game::SoundSource;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::entity_type::EntityTypeRef;
use steel_registry::vanilla_entity_data::LlamaSpitEntityData;
use steel_registry::{vanilla_damage_types, vanilla_entities};
use steel_utils::locks::SyncMutex;
use steel_utils::{BlockPos, DowncastType, DowncastTypeKey};

use crate::enchantment_helper::{self, EnchantmentPostAttackContext};
use crate::entity::damage::DamageSource;
use crate::entity::{
    Entity, EntityBase, EntityBaseLoad, EntitySyncedData, LivingEntity, Projectile, ProjectileBase,
    ProjectileHit, RemovalReason, SharedEntity, next_entity_id,
};
use crate::world::{ClipHitResult, World};

/// Vanilla `getDefaultGravity`.
const GRAVITY: f64 = 0.06;
/// Vanilla `getAirDrag`.
const AIR_DRAG: f32 = 0.99;
/// Vanilla `onHitEntity`: the damage a spit deals.
const SPIT_DAMAGE: f32 = 1.0;

/// Vanilla `LlamaSpit(level, owner)`: a spit starts half a body width plus half a
/// block ahead of its llama's body...
const SPIT_REACH_SCALE: f32 = 0.5;
/// ...and a little below its eyes.
const SPIT_EYE_DROP: f32 = 0.1;

/// Where vanilla's `LlamaSpit(level, owner)` places a spit from `owner`.
fn spit_origin(owner: &dyn LivingEntity) -> DVec3 {
    let body_yaw = owner.y_body_rot() * (PI / 180.0);
    let reach = f64::from((owner.base().dimensions().width + 1.0) * SPIT_REACH_SCALE);
    let position = owner.position();
    DVec3::new(
        position.x - reach * f64::from(trig::sin(body_yaw)),
        owner.get_eye_y() - f64::from(SPIT_EYE_DROP),
        position.z + reach * f64::from(trig::cos(body_yaw)),
    )
}

/// A llama's spit in flight.
#[entity_behavior(class = "LlamaSpit")]
pub struct LlamaSpitEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    entity_data: SyncMutex<LlamaSpitEntityData>,
    projectile_base: ProjectileBase,
}

// SAFETY: This key is owned by Steel and uniquely identifies `LlamaSpitEntity`.
unsafe impl DowncastType for LlamaSpitEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/llama_spit");
}

impl LlamaSpitEntity {
    /// Creates an unowned spit.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self {
            base: EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
            entity_data: SyncMutex::new(LlamaSpitEntityData::new()),
            projectile_base: ProjectileBase::new(),
        }
    }

    /// Creates a spit from saved base data.
    #[must_use]
    pub fn from_saved(entity_type: EntityTypeRef, load: EntityBaseLoad) -> Self {
        Self {
            base: EntityBase::from_load(load, entity_type.dimensions),
            entity_type,
            entity_data: SyncMutex::new(LlamaSpitEntityData::new()),
            projectile_base: ProjectileBase::new(),
        }
    }

    /// Vanilla `LlamaSpit(level, owner)`: a spit owned by `owner` (`llama` as shared),
    /// in front of its mouth.
    #[must_use]
    pub fn from_llama(world: &Arc<World>, llama: &dyn LivingEntity, owner: &SharedEntity) -> Self {
        let spit = Self::new(
            &vanilla_entities::LLAMA_SPIT,
            next_entity_id(),
            spit_origin(llama),
            Arc::downgrade(world),
        );
        spit.set_owner_entity(Some(owner));
        spit
    }

    /// Vanilla `findBlocksIn(box).filterState(isAir).noneMatched()`: every block the spit
    /// overlaps is solid ground or liquid.
    fn touches_no_air(&self, world: &World) -> bool {
        let bounds = self.bounding_box();
        let min = BlockPos::containing(bounds.min_x(), bounds.min_y(), bounds.min_z());
        let max = BlockPos::containing(bounds.max_x(), bounds.max_y(), bounds.max_z());
        BlockPos::between_closed(min, max).all(|pos| !world.get_block_state(pos).is_air())
    }
}

impl Entity for LlamaSpitEntity {
    fn base(&self) -> &EntityBase {
        &self.base
    }

    fn entity_type(&self) -> EntityTypeRef {
        self.entity_type
    }

    /// Vanilla `LlamaSpit.tick`: hits whatever lies on its path, then dries on
    /// blocks or in water, or flies on with drag and gravity.
    fn tick(self: Arc<Self>) {
        self.set_old_position_to_current();
        self.base().set_old_rotation_to_current();
        self.projectile_base_tick();
        let movement = self.velocity();
        if let Some(hit) = self.get_hit_result_on_move_vector() {
            Arc::clone(&self).hit_target_or_deflect_self(&hit);
        }
        if self.is_removed() {
            return;
        }
        let next = self.position() + movement;
        self.update_rotation();
        let Some(world) = self.level() else {
            return;
        };
        if self.touches_no_air(&world) || self.is_in_water() {
            self.set_removed(RemovalReason::Discarded);
            return;
        }
        self.set_velocity(movement * f64::from(AIR_DRAG));
        self.apply_gravity();
        if let Err(error) = self.try_set_position(next) {
            log::debug!("failed to advance llama spit {}: {error}", self.id());
            self.set_removed(RemovalReason::Discarded);
        }
    }

    fn get_default_gravity(&self) -> f64 {
        GRAVITY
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

    fn save_additional(&self, nbt: &mut NbtCompound) {
        self.save_projectile(nbt);
    }

    fn load_additional(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.load_projectile(nbt);
    }
}

impl Projectile for LlamaSpitEntity {
    fn projectile_base(&self) -> &ProjectileBase {
        &self.projectile_base
    }

    /// Vanilla `LlamaSpit.onHitEntity`: one point of spit damage, credited to a living
    /// owner. The spit flies on.
    fn on_hit_entity(self: Arc<Self>, entity: &SharedEntity, _location: DVec3) {
        let Some(owner) = self
            .get_owner()
            .filter(|owner| owner.as_living_entity().is_some())
        else {
            return;
        };
        let direct: SharedEntity = Arc::<Self>::clone(&self);
        let source = DamageSource::environment(&vanilla_damage_types::SPIT)
            .with_direct_entity(direct)
            .with_causing_entity(owner);
        if let Some(world) = entity.level()
            && entity.hurt(&world, &source, SPIT_DAMAGE)
        {
            let context = EnchantmentPostAttackContext::new(entity, &source);
            enchantment_helper::do_post_attack_effects(&world, entity.as_ref(), &context);
        }
    }

    /// Vanilla `LlamaSpit.onHitBlock`.
    fn on_hit_block(self: Arc<Self>, hit: &ClipHitResult) {
        self.projectile_on_hit_block(hit);
        self.set_removed(RemovalReason::Discarded);
    }

    fn on_hit(self: Arc<Self>, hit: &ProjectileHit) {
        self.projectile_on_hit(hit);
    }
}
