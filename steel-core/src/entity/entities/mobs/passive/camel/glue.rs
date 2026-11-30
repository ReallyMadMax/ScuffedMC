//! Wires a [`Camel`](super::Camel) struct's `AbstractHorse` and entity traits to its
//! `Camel` implementation, like the methods vanilla `CamelHusk` inherits from `Camel`.

/// Implements `AbstractHorse` for a [`Camel`] struct and wires its entity traits with
/// `abstract_horse_entity!`. The sections take each kind's extra overrides.
macro_rules! camel_entity {
    (
        $ty:ty;
        horse { $($horse:tt)* }
        entity { $($entity:tt)* }
        ageable { $($ageable:tt)* }
        mob { $($mob:tt)* }
    ) => {
        impl $crate::entity::AbstractHorse for $ty {
            fn abstract_horse_base(&self) -> &$crate::entity::AbstractHorseBase {
                &self.horse_base
            }

            fn horse_flags(&self) -> i8 {
                *self.entity_data.lock().abstract_horse().id_flags.get()
            }

            fn set_horse_flags(&self, flags: i8) {
                self.entity_data
                    .lock()
                    .abstract_horse_mut()
                    .id_flags
                    .set(flags);
            }

            fn horse_baby_dimensions(&self) -> steel_registry::entity_type::EntityDimensions {
                $crate::entity::entities::mobs::passive::camel::BABY_STANDING_DIMENSIONS
            }

            fn default_dimensions(
                &self,
                pose: steel_registry::entity_data::EntityPose,
            ) -> steel_registry::entity_type::EntityDimensions {
                $crate::entity::entities::mobs::passive::camel::Camel::camel_default_dimensions(self, pose)
            }

            fn horse_age_scale(&self) -> f32 {
                $crate::entity::entities::mobs::passive::camel::Camel::camel_age_scale(self)
            }

            /// Vanilla `Camel.isTamed`: always.
            fn is_tamed(&self) -> bool {
                true
            }

            /// Vanilla `Camel.canPerformRearing`.
            fn can_perform_rearing(&self) -> bool {
                false
            }

            fn horse_hurt_sound(
                &self,
                _source: &$crate::entity::damage::DamageSource,
            ) -> Option<steel_registry::sound_event::SoundEventRef> {
                Some($crate::entity::entities::mobs::passive::camel::Camel::camel_sounds(self).hurt)
            }

            fn horse_death_sound(&self) -> Option<steel_registry::sound_event::SoundEventRef> {
                Some($crate::entity::entities::mobs::passive::camel::Camel::camel_sounds(self).death)
            }

            fn horse_ambient_sound(&self) -> Option<steel_registry::sound_event::SoundEventRef> {
                Some($crate::entity::entities::mobs::passive::camel::Camel::camel_sounds(self).ambient)
            }

            fn eating_sound(&self) -> Option<steel_registry::sound_event::SoundEventRef> {
                Some($crate::entity::entities::mobs::passive::camel::Camel::camel_sounds(self).eat)
            }

            fn horse_step_sound(&self, _pos: steel_utils::BlockPos, block_state: steel_utils::BlockStateId) {
                $crate::entity::entities::mobs::passive::camel::Camel::camel_step_sound(self, block_state);
            }

            fn horse_equip_sound(
                &self,
                slot: $crate::inventory::equipment::EquipmentSlot,
                stack: &steel_registry::item_stack::ItemStack,
            ) -> Option<steel_registry::sound_event::SoundEventRef> {
                $crate::entity::entities::mobs::passive::camel::Camel::camel_equip_sound(self, slot, stack)
            }

            fn horse_is_food(&self, item_stack: &steel_registry::item_stack::ItemStack) -> bool {
                $crate::entity::entities::mobs::passive::camel::Camel::camel_is_food(self, item_stack)
            }

            fn handle_eating(
                &self,
                player: &$crate::player::Player,
                item_stack: &steel_registry::item_stack::ItemStack,
            ) -> bool {
                $crate::entity::entities::mobs::passive::camel::Camel::handle_camel_eating(self, player, item_stack)
            }

            fn horse_can_mate(&self, partner: &dyn $crate::entity::Animal) -> bool {
                $crate::entity::entities::mobs::passive::camel::Camel::camel_can_mate(self, partner)
            }

            fn horse_breed_offspring(
                &self,
                world: &std::sync::Arc<$crate::world::World>,
                partner: &dyn $crate::entity::AgeableMob,
            ) -> Option<$crate::entity::SharedEntity> {
                $crate::entity::entities::mobs::passive::camel::Camel::camel_breed_offspring(self, world, partner)
            }

            fn horse_mob_interact(
                &self,
                player: &$crate::player::Player,
                hand: steel_utils::types::InteractionHand,
            ) -> $crate::behavior::InteractionResult {
                $crate::entity::entities::mobs::passive::camel::Camel::camel_mob_interact(self, player, hand)
            }

            /// Vanilla `Camel.openCustomInventoryScreen`: no tamed or rider check.
            fn open_custom_inventory_screen(&self, player: &$crate::player::Player) {
                self.open_horse_inventory(player);
            }

            fn finalize_horse_spawn(
                &self,
                level: &dyn $crate::world::ServerLevelAccessor,
                difficulty: $crate::world::DifficultyInstance,
                spawn_reason: $crate::entity::EntitySpawnReason,
                group_data: Option<$crate::entity::SpawnGroupData>,
            ) -> Option<$crate::entity::SpawnGroupData> {
                $crate::entity::entities::mobs::passive::camel::Camel::finalize_camel_spawn(
                    self,
                    level,
                    difficulty,
                    spawn_reason,
                    group_data,
                )
            }

            fn custom_server_ai_step_horse(&self, entity: &$crate::entity::SharedEntity) {
                if let Some(world) = $crate::entity::Entity::level(self) {
                    self.living_base.brain().tick(&world, entity);
                    $crate::entity::entities::mobs::passive::camel::ai::CamelAi::update_activity(self);
                }
                $crate::entity::Animal::custom_server_ai_step_animal(self);
            }

            fn tick_horse(&self) {
                self.tick_abstract_horse();
                $crate::entity::entities::mobs::passive::camel::Camel::tick_camel(self);
            }

            fn tick_horse_ridden(&self, controller: &$crate::player::Player, ridden_input: glam::DVec3) {
                $crate::entity::entities::mobs::passive::camel::Camel::tick_camel_ridden(self, controller, ridden_input);
            }

            fn ridden_rotation(&self, controller: &$crate::player::Player) -> (f32, f32) {
                $crate::entity::entities::mobs::passive::camel::Camel::camel_ridden_rotation(self, controller)
            }

            fn horse_ridden_input(&self, controller: &$crate::player::Player) -> glam::DVec3 {
                $crate::entity::entities::mobs::passive::camel::Camel::camel_ridden_input(self, controller)
            }

            fn horse_ridden_speed(&self, controller: &$crate::player::Player) -> f32 {
                $crate::entity::entities::mobs::passive::camel::Camel::camel_ridden_speed(self, controller)
            }

            /// Vanilla `Camel.canJump`.
            fn can_jump(&self) -> bool {
                !$crate::entity::entities::mobs::passive::camel::Camel::refuse_to_move(self) && self.is_saddled()
            }

            fn on_player_jump(&self, jump_amount: i32) {
                $crate::entity::entities::mobs::passive::camel::Camel::camel_on_player_jump(self, jump_amount);
            }

            fn execute_riders_jump(&self, amount: f32, _input: glam::DVec3) {
                $crate::entity::entities::mobs::passive::camel::Camel::execute_camel_riders_jump(self, amount);
            }

            fn handle_start_jump(&self, _jump_scale: i32) {
                $crate::entity::entities::mobs::passive::camel::Camel::handle_camel_start_jump(self);
            }

            fn jump_cooldown(&self) -> i32 {
                *$crate::entity::entities::mobs::passive::camel::Camel::dash_cooldown(self).lock()
            }

            fn horse_on_elastic_leash_pull(&self) {
                $crate::entity::entities::mobs::passive::camel::Camel::camel_on_elastic_leash_pull(self);
            }

            fn horse_passenger_attachment_point(
                &self,
                passenger: &dyn $crate::entity::Entity,
            ) -> glam::DVec3 {
                $crate::entity::entities::mobs::passive::camel::Camel::camel_passenger_attachment_point(self, passenger)
            }

            fn save_horse(&self, nbt: &mut simdnbt::owned::NbtCompound) {
                $crate::entity::entities::mobs::passive::camel::Camel::save_camel(self, nbt);
            }

            fn load_horse(&self, nbt: simdnbt::borrow::NbtCompound<'_, '_>) {
                $crate::entity::entities::mobs::passive::camel::Camel::load_camel(self, nbt);
            }

            $($horse)*
        }

        $crate::entity::abstract_horse::abstract_horse_entity! {
            $ty;
            entity {
                fn can_add_passenger(&self, _passenger: &dyn $crate::entity::Entity) -> bool {
                    $crate::entity::entities::mobs::passive::camel::Camel::camel_can_add_passenger(self)
                }

                $($entity)*
            }
            living {
                /// Vanilla `Camel.travel`: a resting camel on the ground only falls.
                fn travel(
                    &self,
                    entity: &$crate::entity::SharedEntity,
                    input: glam::DVec3,
                ) -> Option<$crate::physics::MoveResult> {
                    let mut input = input;
                    if $crate::entity::entities::mobs::passive::camel::Camel::refuse_to_move(self)
                        && $crate::entity::Entity::on_ground(self)
                    {
                        let velocity = $crate::entity::Entity::velocity(self);
                        $crate::entity::Entity::set_velocity(
                            self,
                            glam::DVec3::new(0.0, velocity.y, 0.0),
                        );
                        input = glam::DVec3::new(0.0, input.y, 0.0);
                    }
                    self.default_travel(entity, input)
                }

                /// Vanilla `Camel.actuallyHurt`: a hit brings it to its feet.
                fn actually_hurt(
                    &self,
                    world: &$crate::world::World,
                    source: &$crate::entity::damage::DamageSource,
                    amount: f32,
                ) {
                    $crate::entity::entities::mobs::passive::camel::Camel::stand_up_instantly(self);
                    self.default_actually_hurt(world, source, amount);
                }
            }
            ageable {
                $($ageable)*
            }
            animal {}
            mob {
                fn max_head_y_rot(&self) -> f32 {
                    $crate::entity::entities::mobs::passive::camel::MAX_HEAD_Y_ROT
                }

                /// Vanilla `CamelMoveControl.tick`: heading somewhere stands a free camel up.
                fn tick_move_control(&self) {
                    let moving = self.mob_base().controls().lock().move_control.operation()
                        == $crate::entity::ai::control::MoveControlOperation::MoveTo;
                    if moving
                        && $crate::entity::entities::mobs::passive::camel::Camel::camel_wants_to_stand_for_move(self)
                    {
                        $crate::entity::entities::mobs::passive::camel::Camel::stand_up(self);
                    }
                    self.mob_tick_move_control();
                }

                /// Vanilla `CamelLookControl.tick`: the rider does the looking.
                fn tick_look_control(&self) {
                    if !$crate::entity::Entity::has_controlling_passenger(self) {
                        self.mob_tick_look_control();
                    }
                }

                /// Vanilla `CamelBodyRotationControl.clientTick`: a resting camel keeps
                /// its body.
                fn tick_body_rotation_control(&self) {
                    if !$crate::entity::entities::mobs::passive::camel::Camel::refuse_to_move(self) {
                        self.mob_tick_body_rotation_control();
                    }
                }

                $($mob)*
            }
            pathfinder {}
        }
    };
}

pub(super) use camel_entity;
