//! Wires the shared entity traits of an [`AbstractNautilus`](super::AbstractNautilus)
//! mob to its `AbstractNautilus` implementation, like the methods vanilla `Nautilus` and
//! `ZombieNautilus` inherit from `AbstractNautilus`.

/// Implements `DefaultEntityPush`, `Entity`, `LivingEntity`, `AgeableMob`, `Animal`,
/// `OwnableEntity`, `TamableAnimal`, `HasCustomInventoryScreen`, `AbstractNautilus`,
/// `PlayerRideableJumping`, `Mob` and `PathfinderMob` for a nautilus struct.
///
/// The struct needs the fields `base`, `entity_type`, `living_base`, `mob_base`,
/// `ageable_base`, `animal_base`, `tamable_base`, `nautilus_base` and `entity_data` (a
/// `SyncMutex` of its generated entity data). Each trait section takes the kind's own
/// overrides: its sounds, brain, air and size.
macro_rules! abstract_nautilus_entity {
    (
        $ty:ty;
        entity { $($entity:tt)* }
        living { $($living:tt)* }
        ageable { $($ageable:tt)* }
        animal { $($animal:tt)* }
        nautilus { $($nautilus:tt)* }
        mob { $($mob:tt)* }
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

            fn tick(self: std::sync::Arc<Self>) {
                let entity: $crate::entity::SharedEntity = std::sync::Arc::<Self>::clone(&self);
                $crate::entity::LivingEntity::tick_living_entity(self.as_ref(), &entity);
                $crate::entity::entities::AbstractNautilus::tick_abstract_nautilus(self.as_ref());
            }

            fn synced_data(&self) -> Option<&dyn $crate::entity::EntitySyncedData> {
                Some(&self.entity_data)
            }

            fn update_data_before_sync(&self) {
                $crate::entity::sync_dirty_mob_effects(&self.living_base, &self.entity_data);
            }

            fn sound_source(&self) -> steel_protocol::packets::game::SoundSource {
                steel_protocol::packets::game::SoundSource::Neutral
            }

            /// Vanilla `AbstractNautilus.playStepSound`: silent.
            fn play_step_sound(&self, _pos: steel_utils::BlockPos, _block_state: steel_utils::BlockStateId) {}

            fn is_pushed_by_fluid(&self) -> bool {
                false
            }

            /// Vanilla `AbstractNautilus.interact`: any interaction makes it persistent.
            fn interact(
                &self,
                player: &$crate::player::Player,
                hand: steel_utils::types::InteractionHand,
                location: glam::DVec3,
            ) -> $crate::behavior::InteractionResult {
                $crate::entity::Mob::set_persistence_required(self);
                $crate::entity::Mob::interact_mob(self, player, hand, location)
            }

            fn can_add_passenger(&self, _passenger: &dyn $crate::entity::Entity) -> bool {
                !$crate::entity::Entity::is_vehicle(self)
            }

            fn controlling_passenger(&self) -> Option<$crate::entity::SharedEntity> {
                $crate::entity::entities::AbstractNautilus::nautilus_controlling_passenger(self)
            }

            fn considers_entity_as_ally(&self, other: &dyn $crate::entity::Entity) -> bool {
                $crate::entity::TamableAnimal::tamable_considers_entity_as_ally(self, other)
            }

            fn is_tame_owned_by(&self, owner: &dyn $crate::entity::LivingEntity) -> bool {
                $crate::entity::TamableAnimal::is_tame(self)
                    && $crate::entity::TamableAnimal::is_owned_by(self, owner)
            }

            fn save_additional(&self, nbt: &mut simdnbt::owned::NbtCompound) {
                $crate::entity::Mob::save_mob(self, nbt);
                $crate::entity::AgeableMob::save_ageable_mob(self, nbt);
                $crate::entity::Animal::save_animal(self, nbt);
                $crate::entity::TamableAnimal::save_tamable_animal(self, nbt);
                $crate::entity::entities::AbstractNautilus::save_nautilus_kind(self, nbt);
            }

            fn load_additional(&self, nbt: simdnbt::borrow::NbtCompound<'_, '_>) {
                $crate::entity::Mob::load_mob(self, nbt);
                $crate::entity::AgeableMob::load_ageable_mob(self, nbt);
                $crate::entity::Animal::load_animal(self, nbt);
                $crate::entity::TamableAnimal::load_tamable_animal(self, nbt);
                $crate::entity::entities::AbstractNautilus::load_nautilus_kind(self, nbt);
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
                let max_health = $crate::entity::LivingEntity::get_max_health(self);
                self.entity_data
                    .lock()
                    .living_entity_mut()
                    .health
                    .set(health.clamp(0.0, max_health));
            }

            /// Vanilla `AbstractNautilus.hurtServer`: a living attacker angers it.
            fn hurt_server(
                &self,
                world: &$crate::world::World,
                source: &$crate::entity::damage::DamageSource,
                amount: f32,
            ) -> bool {
                let was_hurt = self.default_hurt_server(world, source, amount);
                if was_hurt {
                    $crate::entity::entities::AbstractNautilus::nautilus_after_hurt(
                        self, world, source,
                    );
                }
                was_hurt
            }

            /// Vanilla `AbstractNautilus.canBeAffected`: poison does not affect it.
            fn can_be_affected(&self, effect: &$crate::entity::MobEffectInstance) -> bool {
                effect.effect() != steel_registry::vanilla_mob_effects::POISON
                    && self.default_can_be_affected(effect)
            }

            fn die(&self, source: &$crate::entity::damage::DamageSource) {
                $crate::entity::TamableAnimal::tamable_die(self, source);
            }

            fn can_use_slot(&self, slot: $crate::inventory::equipment::EquipmentSlot) -> bool {
                $crate::entity::entities::AbstractNautilus::nautilus_can_use_slot(self, slot)
            }

            fn can_dispenser_equip_into_slot(
                &self,
                slot: $crate::inventory::equipment::EquipmentSlot,
            ) -> bool {
                slot == $crate::inventory::equipment::EquipmentSlot::Body
                    || slot == $crate::inventory::equipment::EquipmentSlot::Saddle
                    || $crate::entity::Mob::can_pick_up_loot(self)
            }

            fn equip_sound(
                &self,
                slot: $crate::inventory::equipment::EquipmentSlot,
                stack: &steel_registry::item_stack::ItemStack,
            ) -> Option<steel_registry::sound_event::SoundEventRef> {
                $crate::entity::entities::AbstractNautilus::nautilus_equip_sound(self, slot, stack)
            }

            fn travel_in_water(
                &self,
                entity: &$crate::entity::SharedEntity,
                input: glam::DVec3,
                _base_gravity: f64,
                _is_falling: bool,
                _old_y: f64,
            ) -> Option<$crate::entity::MoveResult> {
                $crate::entity::entities::AbstractNautilus::nautilus_travel_in_water(
                    self, entity, input,
                )
            }

            fn ridden_input(
                &self,
                controller: &$crate::player::Player,
                _self_input: glam::DVec3,
            ) -> glam::DVec3 {
                $crate::entity::entities::AbstractNautilus::nautilus_ridden_input(self, controller)
            }

            fn tick_ridden(&self, controller: &$crate::player::Player, _ridden_input: glam::DVec3) {
                $crate::entity::entities::AbstractNautilus::nautilus_tick_ridden(self, controller);
            }

            fn ridden_speed(&self, _controller: &$crate::player::Player) -> f32 {
                $crate::entity::entities::AbstractNautilus::nautilus_ridden_speed(self)
            }

            fn server_ai_step(&self, entity: &$crate::entity::SharedEntity) {
                $crate::entity::Mob::mob_server_ai_step(self, entity);
            }

            fn ai_step(
                &self,
                entity: &$crate::entity::SharedEntity,
            ) -> Option<$crate::entity::MoveResult> {
                let result = $crate::entity::Mob::mob_ai_step(self, entity);
                $crate::entity::AgeableMob::tick_ageable_mob(self);
                $crate::entity::Animal::tick_animal_love(self);
                result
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

            fn age_boundary_changed(&self, _baby: bool) {
                $crate::entity::Entity::refresh_dimensions(self);
            }

            $($ageable)*
        }

        impl $crate::entity::Animal for $ty {
            fn animal_base(&self) -> &$crate::entity::AnimalBase {
                &self.animal_base
            }

            fn is_food(&self, item_stack: &steel_registry::item_stack::ItemStack) -> bool {
                $crate::entity::entities::AbstractNautilus::is_nautilus_food(self, item_stack)
            }

            $($animal)*
        }

        impl $crate::entity::OwnableEntity for $ty {
            fn owner_reference(&self) -> Option<$crate::entity::EntityReference> {
                self.tamable_base.owner_reference()
            }
        }

        impl $crate::entity::TamableAnimal for $ty {
            fn tamable_base(&self) -> &$crate::entity::TamableAnimalBase {
                &self.tamable_base
            }

            fn tamable_flags(&self) -> i8 {
                *self.entity_data.lock().tamable_animal().flags.get()
            }

            fn set_tamable_flags(&self, flags: i8) {
                self.entity_data
                    .lock()
                    .tamable_animal_mut()
                    .flags
                    .set(flags);
            }

            fn set_synced_owner(&self, owner: Option<uuid::Uuid>) {
                self.entity_data
                    .lock()
                    .tamable_animal_mut()
                    .owneruuid
                    .set(owner);
            }
        }

        impl $crate::entity::HasCustomInventoryScreen for $ty {
            fn open_custom_inventory_screen(&self, player: &$crate::player::Player) {
                $crate::entity::entities::AbstractNautilus::nautilus_open_custom_inventory_screen(
                    self, player,
                );
            }
        }

        impl $crate::entity::entities::AbstractNautilus for $ty {
            fn abstract_nautilus_base(&self) -> &$crate::entity::entities::AbstractNautilusBase {
                &self.nautilus_base
            }

            fn synced_dash(&self) -> bool {
                *self.entity_data.lock().abstract_nautilus().dash.get()
            }

            fn set_synced_dash(&self, dashing: bool) {
                self.entity_data
                    .lock()
                    .abstract_nautilus_mut()
                    .dash
                    .set(dashing);
            }

            $($nautilus)*
        }

        impl $crate::entity::PlayerRideableJumping for $ty {
            fn on_player_jump(&self, jump_amount: i32) {
                $crate::entity::entities::AbstractNautilus::nautilus_on_player_jump(
                    self,
                    jump_amount,
                    $crate::entity::PlayerRideableJumping::player_jump_pending_scale(
                        self,
                        jump_amount,
                    ),
                );
            }

            fn can_jump(&self) -> bool {
                $crate::entity::entities::AbstractNautilus::nautilus_can_jump(self)
            }

            fn handle_start_jump(&self, _jump_scale: i32) {
                $crate::entity::entities::AbstractNautilus::nautilus_handle_start_jump(self);
            }

            fn handle_stop_jump(&self) {}

            fn jump_cooldown(&self) -> i32 {
                $crate::entity::entities::AbstractNautilus::dash_cooldown(self)
            }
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

            fn can_attack(&self, target: &dyn $crate::entity::LivingEntity) -> bool {
                $crate::entity::TamableAnimal::tamable_can_attack(self, target)
            }

            fn tick_path_navigation(&self) {
                $crate::entity::PathfinderMob::tick_pathfinder_path_navigation(self);
            }

            fn tick_move_control(&self) {
                $crate::entity::entities::mobs::passive::nautilus::MOVE_CONTROL.tick(self);
            }

            fn tick_look_control(&self) {
                $crate::entity::entities::mobs::passive::nautilus::LOOK_CONTROL.tick(self);
            }

            /// Vanilla `checkSpawnObstruction`: water does not obstruct.
            fn check_spawn_obstruction(&self, level: &dyn $crate::world::ServerLevelAccessor) -> bool {
                level.is_unobstructed($crate::entity::EntityEventSource::as_entity_event_source(self))
            }

            fn remove_when_far_away(&self, _dist_sqr: f64) -> bool {
                true
            }

            fn requires_custom_persistence(&self) -> bool {
                $crate::entity::Entity::is_passenger(self)
                    || $crate::entity::leash::Leashable::is_leashed(self)
                    || $crate::entity::TamableAnimal::is_tame(self)
            }

            fn use_player_item(
                &self,
                player: &$crate::player::Player,
                hand: steel_utils::types::InteractionHand,
            ) {
                $crate::entity::entities::AbstractNautilus::nautilus_use_player_item(
                    self, player, hand,
                );
            }

            fn mob_interact(
                &self,
                player: &$crate::player::Player,
                hand: steel_utils::types::InteractionHand,
            ) -> $crate::behavior::InteractionResult {
                $crate::entity::entities::AbstractNautilus::nautilus_mob_interact(self, player, hand)
            }

            $($mob)*
        }

        impl $crate::entity::PathfinderMob for $ty {
            fn get_walk_target_value_in(
                &self,
                _pos: steel_utils::BlockPos,
                _level: &dyn $crate::world::LevelReader,
            ) -> f32 {
                $crate::entity::entities::mobs::passive::nautilus::WALK_TARGET_VALUE
            }
        }
    };
}

pub(super) use abstract_nautilus_entity;
