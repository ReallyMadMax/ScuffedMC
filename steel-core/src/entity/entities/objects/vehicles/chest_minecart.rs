//! Vanilla chest minecart.

use std::sync::{Arc, Weak};

use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;

use steel_macros::entity_behavior;
use steel_registry::entity_type::EntityTypeRef;
use steel_registry::vanilla_entity_data::ChestMinecartEntityData;
use steel_registry::{items::ItemRef, vanilla_items};
use steel_utils::axis::Axis;
use steel_utils::block_util::FoundRectangle;
use steel_utils::locks::SyncMutex;
use steel_utils::types::InteractionHand;
use steel_utils::{BlockStateId, Direction, DowncastType, DowncastTypeKey, Identifier};

use super::abstract_minecart::{
    AbstractMinecart, AbstractMinecartBase, minecart_relative_portal_position,
};
use super::minecart_behavior::MinecartBehavior;
use super::vehicle_entity::{
    VEHICLE_DIMENSION_CHANGING_DELAY, VehicleEntity, vehicle_ignores_explosion,
};
use crate::behavior::InteractionResult;
use crate::entity::{
    DamageSource, Entity, EntityBase, EntityBaseLoad, EntityEventSource, EntityMovementEmission,
    EntitySyncedData,
};
use crate::physics::{MoveResult, MoverType};
use crate::player::Player;
use crate::world::{Explosion, World};

use super::chest_vehicle::ChestVehicleStorage;
use crate::inventory::container::{Container, calculate_redstone_signal_from_containers};
use steel_registry::{data_components::vanilla_components::SeededContainerLoot, vanilla_blocks};

/// A minecart entity.
#[entity_behavior(class = "MinecartChest")]
pub struct ChestMinecartEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    entity_data: SyncMutex<ChestMinecartEntityData>,
    minecart_base: AbstractMinecartBase,
    pub(crate) chest: ChestVehicleStorage,
}

// SAFETY: This key is owned by Steel and uniquely identifies `ChestMinecartEntity`.
unsafe impl DowncastType for ChestMinecartEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/chest_minecart");
}

impl ChestMinecartEntity {
    /// Store deferred loot without filling or opening the vehicle.
    pub fn set_loot_table(&self, loot_table: Identifier, seed: i64) {
        self.chest
            .set_loot_table(Some(SeededContainerLoot::new(loot_table, seed)));
    }

    /// Creates a new minecart entity.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self {
            base: EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
            entity_data: SyncMutex::new(ChestMinecartEntityData::new()),
            minecart_base: AbstractMinecartBase::new(),
            chest: ChestVehicleStorage::new(),
        }
    }

    /// Creates a minecart entity from saved data.
    #[must_use]
    pub fn from_saved(entity_type: EntityTypeRef, load: EntityBaseLoad) -> Self {
        Self {
            base: EntityBase::from_load(load, entity_type.dimensions),
            entity_type,
            entity_data: SyncMutex::new(ChestMinecartEntityData::new()),
            minecart_base: AbstractMinecartBase::new(),
            chest: ChestVehicleStorage::new(),
        }
    }
}

impl VehicleEntity for ChestMinecartEntity {
    fn hurt_time(&self) -> i32 {
        *self.entity_data.lock().vehicle_entity().id_hurt.get()
    }

    fn set_hurt_time(&self, value: i32) {
        self.entity_data
            .lock()
            .vehicle_entity_mut()
            .id_hurt
            .set(value);
    }

    fn hurt_dir(&self) -> i32 {
        *self.entity_data.lock().vehicle_entity().id_hurtdir.get()
    }

    fn set_hurt_dir(&self, value: i32) {
        self.entity_data
            .lock()
            .vehicle_entity_mut()
            .id_hurtdir
            .set(value);
    }

    fn damage(&self) -> f32 {
        *self.entity_data.lock().vehicle_entity().id_damage.get()
    }

    fn set_damage(&self, value: f32) {
        self.entity_data
            .lock()
            .vehicle_entity_mut()
            .id_damage
            .set(value);
    }

    fn vehicle_destroy(&self, world: &World, source: &DamageSource) {
        self.vehicle_destroy_with_item(world, self.vehicle_drop_item());
        if let Some(world) = self.level() {
            self.chest
                .on_vehicle_destroyed(&world, self.position(), source);
        }
    }

    fn vehicle_drop_item(&self) -> ItemRef {
        &vanilla_items::CHEST_MINECART
    }
}

impl AbstractMinecart for ChestMinecartEntity {
    fn minecart_base(&self) -> &AbstractMinecartBase {
        &self.minecart_base
    }

    fn default_display_offset(&self) -> i32 {
        8
    }

    fn default_display_block_state(&self) -> BlockStateId {
        vanilla_blocks::CHEST.default_state()
    }

    fn apply_natural_slowdown(&self, movement: DVec3) -> DVec3 {
        let mut keep = 0.98_f32;
        if !self.chest.has_pending_loot() {
            let cargo = self.chest.items().lock();
            let signal = calculate_redstone_signal_from_containers([&*cargo as &dyn Container]);
            keep += (15 - signal) as f32 * 0.001;
        }
        if self.is_in_water() {
            keep *= 0.95;
        }
        movement * DVec3::new(f64::from(keep), 0., f64::from(keep))
    }

    fn custom_display_block(&self) -> Option<BlockStateId> {
        *self
            .entity_data
            .lock()
            .abstract_minecart()
            .id_custom_display_block
            .get()
    }

    fn set_custom_display_block(&self, value: Option<BlockStateId>) {
        self.entity_data
            .lock()
            .abstract_minecart_mut()
            .id_custom_display_block
            .set(value);
    }

    fn display_offset(&self) -> i32 {
        *self
            .entity_data
            .lock()
            .abstract_minecart()
            .id_display_offset
            .get()
    }

    fn set_display_offset(&self, value: i32) {
        self.entity_data
            .lock()
            .abstract_minecart_mut()
            .id_display_offset
            .set(value);
    }
}

impl Entity for ChestMinecartEntity {
    fn interact(
        &self,
        player: &Player,
        _hand: InteractionHand,
        _location: DVec3,
    ) -> InteractionResult {
        let Some(cart) = self
            .level()
            .and_then(|world| world.get_entity_by_id(self.id()))
        else {
            return InteractionResult::Pass;
        };
        self.chest.open_menu(&cart, player);
        InteractionResult::Success
    }

    fn set_removed(&self, reason: crate::entity::RemovalReason) {
        if reason.should_destroy()
            && let Some(world) = self.level()
        {
            if let Err(error) = self.chest.unpack_loot_table(&world, self.position(), None) {
                log::error!("Could not unpack chest minecart loot: {error}");
            }
            self.chest.drop_contents(&world, self.position());
        }
        self.default_set_removed(reason);
    }

    fn base(&self) -> &EntityBase {
        &self.base
    }

    fn entity_type(&self) -> EntityTypeRef {
        self.entity_type
    }

    fn tick(self: Arc<Self>) {
        let entity = self.into_shared_entity();
        if let Some(minecart) = entity.as_abstract_minecart() {
            minecart.tick_minecart(&entity);
        }
    }

    fn get_default_gravity(&self) -> f64 {
        self.minecart_default_gravity()
    }

    fn get_air_drag(&self) -> f64 {
        self.minecart_air_drag()
    }

    fn block_speed_factor(&self) -> f32 {
        self.minecart_block_speed_factor()
    }

    fn move_entity(self: Arc<Self>, mover_type: MoverType, delta: DVec3) -> Option<MoveResult> {
        self.minecart_move_entity(mover_type, delta)
    }

    fn apply_effects_from_blocks(&self) {
        self.minecart_apply_effects_from_blocks();
    }

    fn known_movement(&self) -> DVec3 {
        MinecartBehavior::known_movement(self.default_known_movement())
    }

    fn motion_direction(&self) -> Direction {
        MinecartBehavior::motion_direction(self)
    }

    fn is_on_rails(&self) -> bool {
        self.minecart_base().on_rails()
    }

    fn is_pickable(&self) -> bool {
        self.minecart_is_pickable()
    }

    fn is_pushable(&self) -> bool {
        self.minecart_is_pushable()
    }

    fn movement_emission(&self) -> EntityMovementEmission {
        self.minecart_movement_emission()
    }

    fn blocks_building(&self) -> bool {
        self.minecart_blocks_building()
    }

    fn dimension_changing_delay(&self) -> i32 {
        VEHICLE_DIMENSION_CHANGING_DELAY
    }

    fn get_relative_portal_position(&self, axis: Axis, area: FoundRectangle) -> DVec3 {
        minecart_relative_portal_position(self, axis, area)
    }

    fn passenger_attachment_point(&self, passenger: &dyn Entity) -> DVec3 {
        self.minecart_passenger_attachment_point(passenger)
    }

    fn can_collide_with(&self, other: &dyn Entity) -> bool {
        self.minecart_can_collide_with(other)
    }

    fn push_entity(&self, entity: &dyn Entity) {
        self.minecart_push_entity(entity);
    }

    fn hurt(&self, world: &World, source: &DamageSource, amount: f32) -> bool {
        self.vehicle_hurt(world, source, amount)
    }

    fn ignore_explosion(&self, explosion: &dyn Explosion) -> bool {
        vehicle_ignores_explosion(explosion)
    }

    fn synced_data(&self) -> Option<&dyn EntitySyncedData> {
        Some(&self.entity_data)
    }

    fn save_additional(&self, nbt: &mut NbtCompound) {
        self.save_abstract_minecart_data(nbt);
        self.chest.save(nbt);
    }

    fn load_additional(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.load_abstract_minecart_data(nbt);
        self.chest.load(nbt);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use steel_registry::vanilla_entities;

    #[test]
    fn chest_minecart_saves_structure_loot_table_state() {
        let minecart = ChestMinecartEntity::new(
            &vanilla_entities::CHEST_MINECART,
            1,
            DVec3::new(1.5, 2.5, 3.5),
            Weak::new(),
        );
        minecart.set_loot_table(
            Identifier::new_static("minecraft", "chests/abandoned_mineshaft"),
            42,
        );

        let mut nbt = NbtCompound::new();
        minecart.save_additional(&mut nbt);

        assert_eq!(
            nbt.string("LootTable").map(ToString::to_string),
            Some("minecraft:chests/abandoned_mineshaft".to_owned())
        );
        assert_eq!(nbt.long("LootTableSeed"), Some(42));
        assert_eq!(nbt.byte("HasTicked"), Some(1));
        assert_eq!(nbt.byte("FlippedRotation"), Some(0));
    }

    #[test]
    fn chest_minecart_is_pickable_and_pushable_like_vanilla() {
        let minecart = ChestMinecartEntity::new(
            &vanilla_entities::CHEST_MINECART,
            1,
            DVec3::new(1.5, 2.5, 3.5),
            Weak::new(),
        );

        assert!(minecart.is_pickable());
        assert!(minecart.is_pushable());
        assert!(minecart.blocks_building());
    }

    #[test]
    fn chest_minecart_relative_portal_position_resets_forward_offset() {
        let minecart = ChestMinecartEntity::new(
            &vanilla_entities::CHEST_MINECART,
            1,
            DVec3::new(12.0, 66.0, 20.75),
            Weak::new(),
        );
        let portal_area = FoundRectangle {
            min_corner: steel_utils::BlockPos::new(10, 64, 20),
            axis1_size: 4,
            axis2_size: 5,
        };

        assert!(
            minecart
                .get_relative_portal_position(Axis::X, portal_area)
                .z
                .abs()
                < f64::EPSILON
        );
    }
}
