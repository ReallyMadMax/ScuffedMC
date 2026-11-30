//! Spectral arrow projectile entity (`SpectralArrow`): makes what it hurts glow.

use std::sync::{Arc, Weak};

use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_macros::entity_behavior;
use steel_protocol::packets::game::SoundSource;
use steel_registry::entity_type::EntityTypeRef;
use steel_registry::item_stack::ItemStack;
use steel_registry::vanilla_entity_data::SpectralArrowEntityData;
use steel_registry::{sound_events, vanilla_items, vanilla_mob_effects};
use steel_utils::locks::SyncMutex;
use steel_utils::{DowncastType, DowncastTypeKey};

use crate::entity::MobEffectInstance;
use crate::entity::entity::EntityEventSource as _;
use crate::entity::projectile::ARROW_GRAVITY;
use crate::entity::{
    AbstractArrow, AbstractArrowSyncedData, ArrowBase, Entity, EntityBase, EntityBaseLoad,
    EntityMovementEmission, EntitySyncedData, LivingEntity, Projectile, ProjectileBase,
    SharedEntity,
};
use crate::physics::{MoveResult, MoverType};
use crate::player::Player;
use crate::world::{ClipHitResult, World};

/// Vanilla `SpectralArrow.DEFAULT_DURATION`: ticks of glowing a hit gives.
const DEFAULT_DURATION: i32 = 200;
const TAG_DURATION: &str = "Duration";

/// A spectral arrow.
#[entity_behavior(class = "SpectralArrow")]
pub struct SpectralArrowEntity {
    /// Common entity fields (id, uuid, position, etc.).
    base: EntityBase,
    /// Vanilla entity type registered for this implementation.
    entity_type: EntityTypeRef,
    /// Synced flags, pierce level and in-ground state.
    entity_data: SyncMutex<SpectralArrowEntityData>,
    /// Shared `Projectile` state (owner / left-owner / has-been-shot).
    projectile_base: ProjectileBase,
    /// Shared `AbstractArrow` state.
    arrow_base: ArrowBase,
    /// Vanilla `duration`: ticks of glowing a hit gives.
    duration: SyncMutex<i32>,
}

// SAFETY: This key is owned by Steel and uniquely identifies `SpectralArrowEntity`.
unsafe impl DowncastType for SpectralArrowEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/spectral_arrow");
}

impl SpectralArrowEntity {
    /// Creates a spectral arrow carrying the default pickup item.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::with_base(
            entity_type,
            EntityBase::new(id, position, entity_type.dimensions, world),
        )
    }

    /// Creates a spectral arrow from saved base data.
    #[must_use]
    pub fn from_saved(entity_type: EntityTypeRef, load: EntityBaseLoad) -> Self {
        Self::with_base(
            entity_type,
            EntityBase::from_load(load, entity_type.dimensions),
        )
    }

    /// Vanilla `SpectralArrow(level, x, y, z, pickupItemStack, firedFromWeapon)`.
    #[must_use]
    pub fn with_pickup_item(
        entity_type: EntityTypeRef,
        id: i32,
        position: DVec3,
        world: Weak<World>,
        pickup_item_stack: &ItemStack,
        fired_from_weapon: Option<&ItemStack>,
    ) -> Self {
        let arrow = Self::new(entity_type, id, position, world);
        arrow.init_arrow(pickup_item_stack, fired_from_weapon);
        arrow
    }

    fn with_base(entity_type: EntityTypeRef, base: EntityBase) -> Self {
        Self {
            base,
            entity_type,
            entity_data: SyncMutex::new(SpectralArrowEntityData::new()),
            projectile_base: ProjectileBase::new(),
            arrow_base: ArrowBase::new(
                ItemStack::new(&vanilla_items::SPECTRAL_ARROW),
                &sound_events::ENTITY_ARROW_HIT,
            ),
            duration: SyncMutex::new(DEFAULT_DURATION),
        }
    }
}

impl Entity for SpectralArrowEntity {
    fn base(&self) -> &EntityBase {
        &self.base
    }

    fn entity_type(&self) -> EntityTypeRef {
        self.entity_type
    }

    fn tick(self: Arc<Self>) {
        // VANILLA CLIENT-LOCAL: `SpectralArrow.tick` adds flight particles client-side only.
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

    fn player_touch(self: Arc<Self>, player: &Arc<Player>) {
        self.arrow_player_touch(player);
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
        nbt.insert(TAG_DURATION, *self.duration.lock());
    }

    fn load_additional(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.load_arrow(nbt);
        *self.duration.lock() = nbt.int(TAG_DURATION).unwrap_or(DEFAULT_DURATION);
    }
}

impl Projectile for SpectralArrowEntity {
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
        self.arrow_on_hit_entity(entity);
    }

    fn on_hit_block(self: Arc<Self>, hit: &ClipHitResult) {
        self.arrow_on_hit_block(hit);
    }
}

impl AbstractArrow for SpectralArrowEntity {
    fn arrow_base(&self) -> &ArrowBase {
        &self.arrow_base
    }

    fn arrow_synced_data(&self) -> &dyn AbstractArrowSyncedData {
        &self.entity_data
    }

    fn get_default_pickup_item(&self) -> ItemStack {
        ItemStack::new(&vanilla_items::SPECTRAL_ARROW)
    }

    fn do_post_hurt_effects(&self, mob: &dyn LivingEntity) {
        let owner = self.get_owner();
        let effect_source = owner
            .as_deref()
            .unwrap_or_else(|| self.as_entity_event_source());
        mob.add_mob_effect_with_source(
            MobEffectInstance::with_duration(
                vanilla_mob_effects::GLOWING,
                *self.duration.lock(),
                0,
            ),
            Some(effect_source),
        );
    }
}

#[cfg(test)]
mod tests {
    use steel_registry::{init_vanilla_registry, vanilla_entities};
    use steel_utils::ChunkPos;

    use super::*;
    use crate::behavior::init_behaviors;
    use crate::entity::entities::PigEntity;
    use crate::entity::next_entity_id;
    use crate::test_support::{fresh_test_world, insert_ready_full_chunk};

    #[test]
    fn spectral_arrows_make_what_they_hit_glow() {
        init_vanilla_registry();
        init_behaviors();
        let fixture = fresh_test_world("spectral_arrow_glow");
        let world = &fixture.world;
        insert_ready_full_chunk(world, ChunkPos::new(0, 0));
        let pig = Arc::new(PigEntity::new(
            &vanilla_entities::PIG,
            next_entity_id(),
            DVec3::new(6.5, 65.0, 8.5),
            Arc::downgrade(world),
        ));
        world
            .try_add_entity(Arc::<PigEntity>::clone(&pig))
            .expect("pig should attach to the loaded chunk");
        let arrow = Arc::new(SpectralArrowEntity::with_pickup_item(
            &vanilla_entities::SPECTRAL_ARROW,
            next_entity_id(),
            DVec3::new(4.5, 65.5, 8.5),
            Arc::downgrade(world),
            &ItemStack::new(&vanilla_items::SPECTRAL_ARROW),
            None,
        ));
        arrow.set_velocity(DVec3::new(3.0, 0.0, 0.0));

        Arc::clone(&arrow).tick();

        let glowing = pig
            .mob_effect(vanilla_mob_effects::GLOWING)
            .expect("the pig glows");
        assert_eq!(glowing.duration(), DEFAULT_DURATION);
    }
}
