//! `abstract_boat_entity!`: the vanilla `AbstractBoat` and `VehicleEntity` overrides for a
//! boat struct with `base`, `entity_type`, `entity_data`, `boat_base` and `drop_item`.

macro_rules! abstract_boat_entity {
    ($name:ident) => {
        abstract_boat_entity!(@impl $name, {}, {
            fn interact(
                &self,
                player: &$crate::player::Player,
                _hand: steel_utils::types::InteractionHand,
                _location: glam::DVec3,
            ) -> $crate::behavior::InteractionResult {
                $crate::entity::entities::objects::vehicles::AbstractBoat::boat_interact(self, player)
            }
        });
    };
    (chest $name:ident) => {
        abstract_boat_entity!(@impl $name, {
            /// Vanilla `AbstractChestBoat.destroy`: the boat item, then the chest's contents.
            fn vehicle_destroy(
                &self,
                world: &$crate::world::World,
                source: &$crate::entity::DamageSource,
            ) {
                self.vehicle_destroy_with_item(world, self.drop_item);
                if let Some(world) = self.level() {
                    self.chest.on_vehicle_destroyed(&world, self.position(), source);
                }
            }
        }, {
            /// Vanilla `AbstractChestBoat.interact`: boarding first, then the chest when the
            /// boat is full or the player sneaks.
            fn interact(
                &self,
                player: &$crate::player::Player,
                _hand: steel_utils::types::InteractionHand,
                _location: glam::DVec3,
            ) -> $crate::behavior::InteractionResult {
                use $crate::entity::entities::objects::vehicles::AbstractBoat as _;
                let result = self.boat_interact(player);
                if result != $crate::behavior::InteractionResult::Pass {
                    return result;
                }
                if self.boat_can_add_passenger() && !player.is_secondary_use_active() {
                    return $crate::behavior::InteractionResult::Pass;
                }
                let Some(vehicle) = self.level().and_then(|world| world.get_entity_by_id(self.id()))
                else {
                    return $crate::behavior::InteractionResult::Pass;
                };
                self.chest.open_menu(&vehicle, player);
                $crate::behavior::InteractionResult::Success
            }

            /// Vanilla `AbstractChestBoat.remove`: a destroyed chest boat spills its chest.
            fn set_removed(&self, reason: $crate::entity::RemovalReason) {
                if reason.should_destroy()
                    && let Some(world) = self.level()
                {
                    self.chest.drop_contents(&world, self.position());
                }
                self.default_set_removed(reason);
            }

            fn save_additional(&self, nbt: &mut simdnbt::owned::NbtCompound) {
                self.chest.save(nbt);
            }

            fn load_additional(&self, nbt: simdnbt::borrow::NbtCompound<'_, '_>) {
                self.chest.load(nbt);
            }
        });
    };
    (@impl $name:ident, { $($vehicle_extra:tt)* }, { $($entity_extra:tt)* }) => {
        impl $crate::entity::entities::objects::vehicles::VehicleEntity for $name {
            fn hurt_time(&self) -> i32 {
                *self.entity_data.lock().vehicle_entity.id_hurt.get()
            }

            fn set_hurt_time(&self, value: i32) {
                self.entity_data.lock().vehicle_entity.id_hurt.set(value);
            }

            fn hurt_dir(&self) -> i32 {
                *self.entity_data.lock().vehicle_entity.id_hurtdir.get()
            }

            fn set_hurt_dir(&self, value: i32) {
                self.entity_data.lock().vehicle_entity.id_hurtdir.set(value);
            }

            fn damage(&self) -> f32 {
                *self.entity_data.lock().vehicle_entity.id_damage.get()
            }

            fn set_damage(&self, value: f32) {
                self.entity_data.lock().vehicle_entity.id_damage.set(value);
            }

            fn vehicle_drop_item(&self) -> steel_registry::items::ItemRef {
                self.drop_item
            }

            $($vehicle_extra)*
        }

        impl $crate::entity::Entity for $name {
            fn base(&self) -> &$crate::entity::EntityBase {
                &self.base
            }

            fn entity_type(&self) -> steel_registry::entity_type::EntityTypeRef {
                self.entity_type
            }

            fn tick(self: std::sync::Arc<Self>) {
                let entity: $crate::entity::SharedEntity = std::sync::Arc::<Self>::clone(&self);
                $crate::entity::entities::objects::vehicles::AbstractBoat::tick_boat(
                    self.as_ref(),
                    &entity,
                );
            }

            fn movement_emission(&self) -> $crate::entity::EntityMovementEmission {
                $crate::entity::EntityMovementEmission::Events
            }

            fn can_collide_with(&self, other: &dyn $crate::entity::Entity) -> bool {
                super::can_vehicle_collide(self, other)
            }

            fn can_be_collided_with(&self, _other: Option<&dyn $crate::entity::Entity>) -> bool {
                true
            }

            fn is_pushable(&self) -> bool {
                true
            }

            fn is_pickable(&self) -> bool {
                !self.is_removed()
            }

            fn blocks_building(&self) -> bool {
                true
            }

            fn get_relative_portal_position(
                &self,
                axis: steel_utils::axis::Axis,
                portal_area: steel_utils::block_util::FoundRectangle,
            ) -> glam::DVec3 {
                super::super::abstract_minecart::minecart_relative_portal_position(
                    self,
                    axis,
                    portal_area,
                )
            }

            fn passenger_attachment_point(&self, passenger: &dyn $crate::entity::Entity) -> glam::DVec3 {
                $crate::entity::entities::objects::vehicles::AbstractBoat::boat_passenger_attachment_point(
                    self, passenger,
                )
            }

            fn position_rider(
                &self,
                passenger: &dyn $crate::entity::Entity,
                move_behavior: $crate::entity::RiderMove,
            ) {
                $crate::entity::position_rider_default(self, passenger, move_behavior);
                $crate::entity::entities::objects::vehicles::AbstractBoat::boat_position_rider(
                    self, passenger,
                );
            }

            fn dismount_location_for_passenger(
                &self,
                passenger: &dyn $crate::entity::Entity,
            ) -> Option<glam::DVec3> {
                Some(
                    $crate::entity::entities::objects::vehicles::AbstractBoat::boat_dismount_location(
                        self, passenger,
                    ),
                )
            }

            fn can_add_passenger(&self, _passenger: &dyn $crate::entity::Entity) -> bool {
                $crate::entity::entities::objects::vehicles::AbstractBoat::boat_can_add_passenger(self)
            }

            fn controlling_passenger(&self) -> Option<$crate::entity::SharedEntity> {
                $crate::entity::entities::objects::vehicles::AbstractBoat::boat_controlling_passenger(
                    self,
                )
            }

            fn on_above_bubble_column(&self, drag_down: bool, _pos: steel_utils::BlockPos) {
                $crate::entity::entities::objects::vehicles::AbstractBoat::boat_on_above_bubble_column(
                    self, drag_down,
                );
            }

            fn push_entity(&self, entity: &dyn $crate::entity::Entity) {
                $crate::entity::entities::objects::vehicles::AbstractBoat::boat_push_entity(
                    self, entity,
                );
            }

            fn motion_direction(&self) -> steel_utils::Direction {
                $crate::entity::entities::objects::vehicles::AbstractBoat::boat_motion_direction(self)
            }

            fn get_default_gravity(&self) -> f64 {
                super::BOAT_GRAVITY
            }

            fn get_air_drag(&self) -> f64 {
                super::BOAT_AIR_DRAG
            }

            fn check_fall_damage(
                self: std::sync::Arc<Self>,
                vertical_movement: f64,
                on_ground: bool,
                _on_state: steel_utils::BlockStateId,
                _pos: steel_utils::BlockPos,
                world: &std::sync::Arc<$crate::world::World>,
            ) {
                $crate::entity::entities::objects::vehicles::AbstractBoat::boat_check_fall_damage(
                    self.as_ref(),
                    vertical_movement,
                    on_ground,
                    world,
                );
            }

            fn is_under_water(&self) -> bool {
                $crate::entity::entities::objects::vehicles::AbstractBoat::boat_is_under_water(self)
            }

            fn hurt(
                &self,
                world: &$crate::world::World,
                source: &$crate::entity::DamageSource,
                amount: f32,
            ) -> bool {
                $crate::entity::entities::objects::vehicles::VehicleEntity::vehicle_hurt(
                    self, world, source, amount,
                )
            }

            fn ignore_explosion(&self, explosion: &dyn $crate::world::Explosion) -> bool {
                super::super::vehicle_entity::vehicle_ignores_explosion(explosion)
            }

            fn dimension_changing_delay(&self) -> i32 {
                super::super::vehicle_entity::VEHICLE_DIMENSION_CHANGING_DELAY
            }

            fn synced_data(&self) -> Option<&dyn $crate::entity::EntitySyncedData> {
                Some(&self.entity_data)
            }

            $($entity_extra)*
        }
    };
}

pub(super) use abstract_boat_entity;
