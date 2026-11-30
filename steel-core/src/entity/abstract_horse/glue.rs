//! Wires the shared entity traits of an [`AbstractHorse`](super::AbstractHorse) mob to
//! its `AbstractHorse` implementation, like the methods vanilla subclasses inherit.

/// Implements `DefaultEntityPush`, `Entity`, `LivingEntity`, `AgeableMob`, `Animal`,
/// `Mob`, `PlayerRideableJumping`, `HasCustomInventoryScreen` and `PathfinderMob` for an
/// [`AbstractHorse`](super::AbstractHorse) struct.
///
/// The struct needs the fields `base`, `entity_type`, `living_base`, `mob_base`,
/// `ageable_base`, `animal_base` and `entity_data` (a `SyncMutex` of its generated
/// entity data). Each trait section takes extra items for the overrides that are not
/// routed through `AbstractHorse`; the items already defined here route through it.
macro_rules! abstract_horse_entity {
    (
        $ty:ty;
        entity { $($entity:tt)* }
        living { $($living:tt)* }
        ageable { $($ageable:tt)* }
        animal { $($animal:tt)* }
        mob { $($mob:tt)* }
        pathfinder { $($pathfinder:tt)* }
    ) => {
        impl $crate::entity::DefaultEntityPush for $ty {}

        impl $crate::entity::Entity for $ty {
            fn as_default_entity_push(&self) -> Option<&dyn $crate::entity::DefaultEntityPush> {
                Some(self)
            }

            fn base(&self) -> &$crate::entity::EntityBase {
                &self.base
            }

            fn entity_type(&self) -> steel_registry::entity_type::EntityTypeRef {
                self.entity_type
            }

            fn synced_data(&self) -> Option<&dyn $crate::entity::EntitySyncedData> {
                Some(&self.entity_data)
            }

            fn update_data_before_sync(&self) {
                if let Some(display) =
                    $crate::entity::sync_dirty_mob_effects(&self.living_base, &self.entity_data)
                {
                    $crate::entity::EntitySyncedData::set_base_glowing_flag(
                        &self.entity_data,
                        $crate::entity::Entity::has_glowing_tag(self) || display.glowing,
                    );
                }
            }

            fn base_tick(&self) {
                $crate::entity::Mob::base_tick_mob(self);
            }

            fn tick(self: std::sync::Arc<Self>) {
                let entity: $crate::entity::SharedEntity = std::sync::Arc::<Self>::clone(&self);
                $crate::entity::LivingEntity::tick_living_entity(self.as_ref(), &entity);
                $crate::entity::AbstractHorse::tick_horse(self.as_ref());
            }

            /// Vanilla `AbstractHorse.isPushable`: not while ridden.
            fn is_pushable(&self) -> bool {
                !$crate::entity::Entity::is_vehicle(self)
            }

            fn controlling_passenger(&self) -> Option<$crate::entity::SharedEntity> {
                $crate::entity::AbstractHorse::horse_controlling_passenger(self)
            }

            /// Vanilla `AbstractHorse.onClimbable`.
            fn on_climbable(&self) -> bool {
                false
            }

            fn play_step_sound(
                &self,
                pos: steel_utils::BlockPos,
                block_state: steel_utils::BlockStateId,
            ) {
                $crate::entity::AbstractHorse::horse_step_sound(self, pos, block_state);
            }

            fn passenger_attachment_point(&self, passenger: &dyn $crate::entity::Entity) -> glam::DVec3 {
                $crate::entity::AbstractHorse::horse_passenger_attachment_point(self, passenger)
            }

            /// Vanilla `AbstractHorse.addPassenger`: the rider turns to face the horse's way.
            fn on_passenger_added(&self, passenger: &dyn $crate::entity::Entity) {
                passenger.set_rotation($crate::entity::Entity::rotation(self));
            }

            /// Vanilla `AbstractHorse.positionRider`: riders turn their bodies with it.
            fn position_rider(
                &self,
                passenger: &dyn $crate::entity::Entity,
                move_behavior: $crate::entity::RiderMove,
            ) {
                $crate::entity::position_rider_default(self, passenger, move_behavior);
                if let Some(living) = passenger.as_living_entity() {
                    living.set_y_body_rot($crate::entity::LivingEntity::y_body_rot(self));
                }
            }

            fn dimensions_for_pose(
                &self,
                pose: steel_registry::entity_data::EntityPose,
            ) -> steel_registry::entity_type::EntityDimensions {
                let dimensions = $crate::entity::AbstractHorse::default_dimensions(self, pose);
                if self.entity_type.fixed {
                    dimensions
                } else {
                    dimensions.scale($crate::entity::LivingEntity::get_scale(self))
                }
            }

            fn apply_implicit_item_components(
                &self,
                item_stack: &steel_registry::item_stack::ItemStack,
            ) {
                $crate::entity::AbstractHorse::apply_horse_item_components(self, item_stack);
            }

            fn save_additional(&self, nbt: &mut simdnbt::owned::NbtCompound) {
                $crate::entity::AbstractHorse::save_horse(self, nbt);
            }

            fn load_additional(&self, nbt: simdnbt::borrow::NbtCompound<'_, '_>) {
                $crate::entity::AbstractHorse::load_horse(self, nbt);
            }

            $($entity)*
        }

        impl $crate::entity::LivingEntity for $ty {
            fn living_base(&self) -> &$crate::entity::LivingEntityBase {
                &self.living_base
            }

            fn living_synced_data(&self) -> Option<&dyn $crate::entity::LivingEntitySyncedData> {
                Some(&self.entity_data)
            }

            fn get_health(&self) -> f32 {
                *self.entity_data.lock().living_entity().health.get()
            }

            fn set_health(&self, health: f32) {
                let max_health = self.get_max_health();
                self.entity_data
                    .lock()
                    .living_entity_mut()
                    .health
                    .set(health.clamp(0.0, max_health));
            }

            fn hurt_sound(
                &self,
                source: &$crate::entity::damage::DamageSource,
            ) -> Option<steel_registry::sound_event::SoundEventRef> {
                $crate::entity::AbstractHorse::horse_hurt_sound(self, source)
            }

            fn death_sound(&self) -> Option<steel_registry::sound_event::SoundEventRef> {
                $crate::entity::AbstractHorse::horse_death_sound(self)
            }

            fn sound_volume(&self) -> f32 {
                $crate::entity::AbstractHorse::horse_sound_volume(self)
            }

            fn can_use_slot(&self, slot: $crate::inventory::equipment::EquipmentSlot) -> bool {
                $crate::entity::AbstractHorse::horse_can_use_slot(self, slot)
            }

            fn can_dispenser_equip_into_slot(
                &self,
                slot: $crate::inventory::equipment::EquipmentSlot,
            ) -> bool {
                $crate::entity::AbstractHorse::can_dispenser_equip_into_slot_abstract_horse(self, slot)
            }

            fn equip_sound(
                &self,
                slot: $crate::inventory::equipment::EquipmentSlot,
                stack: &steel_registry::item_stack::ItemStack,
            ) -> Option<steel_registry::sound_event::SoundEventRef> {
                $crate::entity::AbstractHorse::horse_equip_sound(self, slot, stack)
            }

            fn server_ai_step(&self, entity: &$crate::entity::SharedEntity) {
                $crate::entity::Mob::mob_server_ai_step(self, entity);
            }

            fn tick_ridden(&self, controller: &$crate::player::Player, ridden_input: glam::DVec3) {
                $crate::entity::AbstractHorse::tick_horse_ridden(self, controller, ridden_input);
            }

            fn ridden_input(&self, controller: &$crate::player::Player, _self_input: glam::DVec3) -> glam::DVec3 {
                $crate::entity::AbstractHorse::horse_ridden_input(self, controller)
            }

            fn ridden_speed(&self, controller: &$crate::player::Player) -> f32 {
                $crate::entity::AbstractHorse::horse_ridden_speed(self, controller)
            }

            fn ai_step(&self, entity: &$crate::entity::SharedEntity) -> Option<$crate::physics::MoveResult> {
                $crate::entity::AbstractHorse::ai_step_horse(self, entity)
            }

            fn hurt_server(
                &self,
                world: &$crate::world::World,
                source: &$crate::entity::damage::DamageSource,
                amount: f32,
            ) -> bool {
                let was_hurt = self.default_hurt_server(world, source, amount);
                $crate::entity::AbstractHorse::after_hurt_abstract_horse(self, was_hurt);
                was_hurt
            }

            fn is_immobile(&self) -> bool {
                $crate::entity::AbstractHorse::horse_is_immobile(self)
            }

            fn drop_equipment(&self) {
                $crate::entity::AbstractHorse::drop_horse_equipment(self);
            }

            fn cause_living_fall_damage(
                &self,
                fall_distance: f64,
                damage_modifier: f32,
                source: &$crate::entity::damage::DamageSource,
            ) -> bool {
                $crate::entity::AbstractHorse::cause_horse_fall_damage(
                    self,
                    fall_distance,
                    damage_modifier,
                    source,
                )
            }

            $($living)*
        }

        impl $crate::entity::AgeableMob for $ty {
            fn ageable_base(&self) -> &$crate::entity::AgeableMobBase {
                &self.ageable_base
            }

            fn is_age_locked(&self) -> bool {
                *self.entity_data.lock().ageable_mob().age_locked.get()
            }

            fn set_age_locked(&self, age_locked: bool) {
                self.entity_data
                    .lock()
                    .ageable_mob_mut()
                    .age_locked
                    .set(age_locked);
            }

            fn set_synced_baby(&self, baby: bool) {
                self.entity_data.lock().ageable_mob_mut().baby.set(baby);
            }

            fn can_age_up(&self) -> bool {
                $crate::entity::AbstractHorse::horse_can_age_up(self)
            }

            fn get_breed_offspring(
                &self,
                world: &std::sync::Arc<$crate::world::World>,
                partner: &dyn $crate::entity::AgeableMob,
            ) -> Option<$crate::entity::SharedEntity> {
                $crate::entity::AbstractHorse::horse_breed_offspring(self, world, partner)
            }

            $($ageable)*
        }

        impl $crate::entity::Animal for $ty {
            fn animal_base(&self) -> &$crate::entity::AnimalBase {
                &self.animal_base
            }

            fn is_food(&self, item_stack: &steel_registry::item_stack::ItemStack) -> bool {
                $crate::entity::AbstractHorse::horse_is_food(self, item_stack)
            }

            fn can_mate(&self, partner: &dyn $crate::entity::Animal) -> bool {
                $crate::entity::AbstractHorse::horse_can_mate(self, partner)
            }

            fn can_fall_in_love(&self) -> bool {
                $crate::entity::AbstractHorse::horse_can_fall_in_love(self)
            }

            $($animal)*
        }

        impl $crate::entity::Mob for $ty {
            fn mob_base(&self) -> &$crate::entity::MobBase {
                &self.mob_base
            }

            fn mob_flags(&self) -> i8 {
                *self.entity_data.lock().mob().mob_flags.get()
            }

            fn set_mob_flags(&self, flags: i8) {
                self.entity_data.lock().mob_mut().mob_flags.set(flags);
            }

            fn tick_goal_selectors(&self, entity: &$crate::entity::SharedEntity) {
                $crate::entity::PathfinderMob::tick_pathfinder_goal_selectors(self, entity);
            }

            fn tick_path_navigation(&self) {
                $crate::entity::PathfinderMob::tick_pathfinder_path_navigation(self);
            }

            fn custom_server_ai_step(&self, entity: &$crate::entity::SharedEntity) {
                $crate::entity::AbstractHorse::custom_server_ai_step_horse(self, entity);
            }

            fn ambient_sound(&self) -> Option<steel_registry::sound_event::SoundEventRef> {
                $crate::entity::AbstractHorse::horse_ambient_sound(self)
            }

            fn ambient_sound_interval(&self) -> i32 {
                $crate::entity::AbstractHorse::horse_ambient_sound_interval(self)
            }

            fn max_spawn_cluster_size(&self) -> i32 {
                $crate::entity::AbstractHorse::horse_max_spawn_cluster_size(self)
            }

            fn finalize_spawn(
                &self,
                level: &dyn $crate::world::ServerLevelAccessor,
                difficulty: $crate::world::DifficultyInstance,
                spawn_reason: $crate::entity::EntitySpawnReason,
                group_data: Option<$crate::entity::SpawnGroupData>,
            ) -> Option<$crate::entity::SpawnGroupData> {
                $crate::entity::AbstractHorse::finalize_horse_spawn(
                    self,
                    level,
                    difficulty,
                    spawn_reason,
                    group_data,
                )
            }

            fn mob_interact(
                &self,
                player: &$crate::player::Player,
                hand: steel_utils::types::InteractionHand,
            ) -> $crate::behavior::InteractionResult {
                $crate::entity::AbstractHorse::horse_mob_interact(self, player, hand)
            }

            fn remove_when_far_away(&self, dist_sqr: f64) -> bool {
                $crate::entity::AbstractHorse::horse_remove_when_far_away(self, dist_sqr)
            }

            fn mob_can_be_leashed(&self) -> bool {
                $crate::entity::AbstractHorse::horse_can_be_leashed(self)
            }

            fn mob_support_quad_leash(&self) -> bool {
                $crate::entity::AbstractHorse::horse_support_quad_leash(self)
            }

            fn mob_on_elastic_leash_pull(&self) {
                $crate::entity::AbstractHorse::horse_on_elastic_leash_pull(self);
            }

            $($mob)*
        }

        impl $crate::entity::PlayerRideableJumping for $ty {
            fn on_player_jump(&self, jump_amount: i32) {
                $crate::entity::AbstractHorse::on_player_jump(self, jump_amount);
            }

            fn can_jump(&self) -> bool {
                $crate::entity::AbstractHorse::can_jump(self)
            }

            fn handle_start_jump(&self, jump_scale: i32) {
                $crate::entity::AbstractHorse::handle_start_jump(self, jump_scale);
            }

            fn handle_stop_jump(&self) {
                $crate::entity::AbstractHorse::handle_stop_jump(self);
            }

            fn jump_cooldown(&self) -> i32 {
                $crate::entity::AbstractHorse::jump_cooldown(self)
            }
        }

        impl $crate::entity::OwnableEntity for $ty {
            fn owner_reference(&self) -> Option<$crate::entity::EntityReference> {
                $crate::entity::AbstractHorse::abstract_horse_base(self).owner_reference()
            }
        }

        impl $crate::entity::HasCustomInventoryScreen for $ty {
            fn open_custom_inventory_screen(&self, player: &$crate::player::Player) {
                $crate::entity::AbstractHorse::open_custom_inventory_screen(self, player);
            }
        }

        impl $crate::entity::PathfinderMob for $ty {
            fn follow_leash_speed(&self) -> f64 {
                $crate::entity::AbstractHorse::horse_follow_leash_speed(self)
            }

            $($pathfinder)*
        }
    };
}

pub(crate) use abstract_horse_entity;
