//! Vanilla `OminousItemSpawner`: the floating marker an ominous trial spawner places
//! above a player, which drops or shoots its item after a delay.
//!
//! VANILLA CLIENT-LOCAL: `tickClient` and `addParticles` draw the ominous spawning
//! particles on clients only.

use std::sync::{Arc, Weak};

use glam::DVec3;
use simdnbt::ToNbtTag as _;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_macros::entity_behavior;
use steel_protocol::packets::game::SoundSource;
use steel_registry::blocks::behavior::PushReaction;
use steel_registry::entity_type::EntityTypeRef;
use steel_registry::item_stack::ItemStack;
use steel_registry::vanilla_entity_data::OminousItemSpawnerEntityData;
use steel_registry::{level_events, sound_events, vanilla_entities, vanilla_game_events};
use steel_utils::locks::SyncMutex;
use steel_utils::nbt::NbtValueInput as _;
use steel_utils::{Direction, DowncastType, DowncastTypeKey};

use crate::behavior::ITEM_BEHAVIORS;
use crate::behavior::items::ProjectileItem;
use crate::enchantment_helper;
use crate::entity::damage::DamageSource;
use crate::entity::{
    Entity, EntityBase, EntityBaseLoad, EntitySyncedData, SharedEntity, next_entity_id,
};
use crate::world::World;
use crate::world::game_event::GameEventContext;

const ITEM_KEY: &str = "item";
const SPAWN_ITEM_AFTER_TICKS_KEY: &str = "spawn_item_after_ticks";
/// Vanilla `SPAWN_ITEM_DELAY_MIN`, in ticks.
const SPAWN_ITEM_DELAY_MIN: i32 = 60;
/// Vanilla `SPAWN_ITEM_DELAY_MAX`, in ticks.
const SPAWN_ITEM_DELAY_MAX: i32 = 120;
/// Vanilla `TICKS_BEFORE_ABOUT_TO_SPAWN_SOUND`.
const TICKS_BEFORE_ABOUT_TO_SPAWN_SOUND: i64 = 36;
const ABOUT_TO_SPAWN_SOUND_VOLUME: f32 = 1.0;
const ABOUT_TO_SPAWN_SOUND_PITCH: f32 = 1.0;
/// `TrialSpawner.FlameParticle.OMINOUS`, the particle clients show for the spawned item.
const OMINOUS_FLAME_PARTICLE: i32 = 1;
const NO_EVENT_DATA: i32 = 0;

/// Vanilla `OminousItemSpawner`.
#[entity_behavior(class = "OminousItemSpawner")]
pub struct OminousItemSpawnerEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    entity_data: SyncMutex<OminousItemSpawnerEntityData>,
    spawn_item_after_ticks: SyncMutex<i64>,
}

// SAFETY: This key is owned by Steel and uniquely identifies `OminousItemSpawnerEntity`.
unsafe impl DowncastType for OminousItemSpawnerEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/ominous_item_spawner");
}

impl OminousItemSpawnerEntity {
    /// Creates an empty item spawner that spawns on its first tick.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self {
            base: EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
            entity_data: SyncMutex::new(OminousItemSpawnerEntityData::new()),
            spawn_item_after_ticks: SyncMutex::new(0),
        }
    }

    /// Creates an item spawner from saved data.
    #[must_use]
    pub fn from_saved(entity_type: EntityTypeRef, load: EntityBaseLoad) -> Self {
        Self {
            base: EntityBase::from_load(load, entity_type.dimensions),
            entity_type,
            entity_data: SyncMutex::new(OminousItemSpawnerEntityData::new()),
            spawn_item_after_ticks: SyncMutex::new(0),
        }
    }

    /// Vanilla `create`: an item spawner at the origin that releases `item` after a random
    /// delay.
    #[must_use]
    pub fn create(world: &Arc<World>, item: ItemStack) -> Self {
        let spawner = Self::new(
            &vanilla_entities::OMINOUS_ITEM_SPAWNER,
            next_entity_id(),
            DVec3::ZERO,
            Arc::downgrade(world),
        );
        *spawner.spawn_item_after_ticks.lock() = i64::from(rand::random_range(
            SPAWN_ITEM_DELAY_MIN..=SPAWN_ITEM_DELAY_MAX,
        ));
        spawner.set_item(item);
        spawner
    }

    /// The item this spawner releases.
    #[must_use]
    pub fn item(&self) -> ItemStack {
        self.entity_data.lock().item.get().clone()
    }

    fn set_item(&self, item: ItemStack) {
        self.entity_data.lock().item.set(item);
    }

    /// Ticks after which the item is released.
    #[must_use]
    pub fn spawn_item_after_ticks(&self) -> i64 {
        *self.spawn_item_after_ticks.lock()
    }

    fn tick_server(self: &Arc<Self>, world: &Arc<World>) {
        let tick_count = i64::from(self.tick_count());
        let spawn_item_after_ticks = self.spawn_item_after_ticks();
        if tick_count == spawn_item_after_ticks - TICKS_BEFORE_ABOUT_TO_SPAWN_SOUND {
            world.play_sound(
                &sound_events::BLOCK_TRIAL_SPAWNER_ABOUT_TO_SPAWN_ITEM,
                SoundSource::Neutral,
                self.block_position(),
                ABOUT_TO_SPAWN_SOUND_VOLUME,
                ABOUT_TO_SPAWN_SOUND_PITCH,
                None,
            );
        }
        if tick_count >= spawn_item_after_ticks {
            self.spawn_item(world);
            self.kill(world);
        }
    }

    /// Vanilla `spawnItem`: shoots a `ProjectileItem` straight down, or drops anything else.
    // TODO: Arrows, fire charges and wind charges are vanilla `ProjectileItem`s that ominous
    // spawners shoot; they drop as plain items until their item behaviors implement
    // `ProjectileItem` (arrows also need the arrow entities).
    fn spawn_item(self: &Arc<Self>, world: &Arc<World>) {
        let item = self.item();
        if item.is_empty() {
            return;
        }
        let behavior = ITEM_BEHAVIORS.get_behavior(item.item);
        let spawned: Option<SharedEntity> = match behavior.as_projectile_item() {
            Some(projectile_item) => Some(self.spawn_projectile(world, projectile_item, &item)),
            None => world
                .spawn_item(self.position(), item)
                .map(|entity| -> SharedEntity { entity }),
        };
        world.level_event(
            level_events::PARTICLES_TRIAL_SPAWNER_SPAWN_ITEM,
            self.block_position(),
            OMINOUS_FLAME_PARTICLE,
            None,
        );
        world.game_event_at(
            &vanilla_game_events::ENTITY_PLACE,
            self.position(),
            &GameEventContext::new(spawned.as_deref(), None),
        );
        self.set_item(ItemStack::empty());
    }

    /// Vanilla `spawnProjectile`, through `Projectile.spawnProjectileUsingShoot`.
    fn spawn_projectile(
        self: &Arc<Self>,
        world: &Arc<World>,
        projectile_item: &dyn ProjectileItem,
        item: &ItemStack,
    ) -> SharedEntity {
        let config = projectile_item.dispense_config();
        if let Some(event) = config.override_dispense_event {
            world.level_event(event, self.block_position(), NO_EVENT_DATA, None);
        }
        let direction = Direction::Down;
        let projectile = projectile_item.as_projectile(world, self.position(), item, direction);
        if let Some(shot) = projectile.as_projectile() {
            shot.shoot(
                DVec3::from(direction.offset_vec()),
                config.power,
                config.uncertainty,
            );
        }
        match world.try_add_entity(Arc::clone(&projectile)) {
            Ok(()) => {
                let mut pickup_item = item.clone();
                enchantment_helper::on_projectile_spawned(
                    world,
                    &mut pickup_item,
                    projectile.as_ref(),
                    None,
                );
            }
            Err(error) => log::debug!("failed to spawn ominous projectile: {error}"),
        }
        if let Some(shot) = projectile.as_projectile() {
            let owner: SharedEntity = Arc::<Self>::clone(self);
            shot.set_owner_entity(Some(&owner));
        }
        projectile
    }
}

impl Entity for OminousItemSpawnerEntity {
    fn base(&self) -> &EntityBase {
        &self.base
    }

    fn entity_type(&self) -> EntityTypeRef {
        self.entity_type
    }

    fn tick(self: Arc<Self>) {
        self.default_tick();
        if let Some(world) = self.level() {
            self.tick_server(&world);
        }
    }

    fn no_physics(&self) -> bool {
        true
    }

    fn can_add_passenger(&self, _passenger: &dyn Entity) -> bool {
        false
    }

    fn could_accept_passenger(&self) -> bool {
        false
    }

    fn piston_push_reaction(&self) -> PushReaction {
        PushReaction::IgnoreEntity
    }

    fn is_ignoring_block_triggers(&self) -> bool {
        true
    }

    fn hurt(&self, _world: &World, _source: &DamageSource, _amount: f32) -> bool {
        false
    }

    fn synced_data(&self) -> Option<&dyn EntitySyncedData> {
        Some(&self.entity_data)
    }

    fn save_additional(&self, nbt: &mut NbtCompound) {
        let item = self.item();
        if !item.is_empty() {
            nbt.insert(ITEM_KEY, item.to_nbt_tag());
        }
        nbt.insert(SPAWN_ITEM_AFTER_TICKS_KEY, self.spawn_item_after_ticks());
    }

    fn load_additional(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.set_item(
            nbt.compound(ITEM_KEY)
                .and_then(|item| ItemStack::from_borrowed_compound(&item))
                .unwrap_or_else(ItemStack::empty),
        );
        *self.spawn_item_after_ticks.lock() =
            nbt.long_value(SPAWN_ITEM_AFTER_TICKS_KEY).unwrap_or(0);
    }
}

#[cfg(test)]
mod tests;
