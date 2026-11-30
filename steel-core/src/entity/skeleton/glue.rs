//! Wires the shared entity traits of an [`AbstractSkeleton`](super::AbstractSkeleton)
//! mob to its implementation, like the methods vanilla subclasses inherit.

/// Implements `DefaultEntityPush`, `Entity`, `LivingEntity`, `Mob`, `Monster`,
/// `PathfinderMob`, `RangedAttackMob` and `AbstractSkeleton` for a skeleton struct.
///
/// The struct needs the fields `base`, `entity_type`, `living_base`, `mob_base`,
/// `skeleton_base` and `entity_data` (a `SyncMutex` of its generated entity data). Each
/// trait section takes the overrides that differ between skeletons.
macro_rules! abstract_skeleton_entity {
    (
        $ty:ty;
        entity { $($entity:tt)* }
        living { $($living:tt)* }
        mob { $($mob:tt)* }
        skeleton { $($skeleton:tt)* }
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

            fn movement_emission(&self) -> $crate::entity::EntityMovementEmission {
                $crate::entity::EntityMovementEmission::Events
            }

            fn tick(self: std::sync::Arc<Self>) {
                $crate::entity::AbstractSkeleton::skeleton_pre_tick(self.as_ref());
                $crate::entity::AbstractSkeleton::reassess_weapon_goal_if_changed(self.as_ref());
                let entity: $crate::entity::SharedEntity = std::sync::Arc::<Self>::clone(&self);
                $crate::entity::LivingEntity::tick_living_entity(self.as_ref(), &entity);
            }

            fn base_tick(&self) {
                $crate::entity::Mob::base_tick_mob(self);
            }

            fn synced_data(&self) -> Option<&dyn $crate::entity::EntitySyncedData> {
                Some(&self.entity_data)
            }

            fn update_data_before_sync(&self) {
                $crate::entity::sync_dirty_mob_effects(&self.living_base, &self.entity_data);
            }

            fn max_up_step(&self) -> f32 {
                $crate::entity::LivingEntity::attributes(self)
                    .lock()
                    .get_value(steel_registry::vanilla_attributes::STEP_HEIGHT)
                    .unwrap_or(f64::from($crate::entity::skeleton::DEFAULT_STEP_HEIGHT))
                    as f32
            }

            fn sound_source(&self) -> steel_protocol::packets::game::SoundSource {
                $crate::entity::Monster::sound_source_monster(self)
            }

            fn fall_sounds(
                &self,
            ) -> (
                steel_registry::sound_event::SoundEventRef,
                steel_registry::sound_event::SoundEventRef,
            ) {
                $crate::entity::Monster::fall_sounds_monster(self)
            }

            fn swim_sound(&self) -> steel_registry::sound_event::SoundEventRef {
                $crate::entity::Monster::swim_sound_monster(self)
            }

            fn swim_splash_sound(&self) -> steel_registry::sound_event::SoundEventRef {
                $crate::entity::Monster::swim_splash_sound_monster(self)
            }

            fn play_step_sound(
                &self,
                _pos: steel_utils::BlockPos,
                _state: steel_utils::BlockStateId,
            ) {
                $crate::entity::AbstractSkeleton::play_skeleton_step_sound(self);
            }

            fn save_additional(&self, nbt: &mut simdnbt::owned::NbtCompound) {
                $crate::entity::Mob::save_mob(self, nbt);
                $crate::entity::AbstractSkeleton::save_skeleton_extra(self, nbt);
            }

            fn load_additional(&self, nbt: simdnbt::borrow::NbtCompound<'_, '_>) {
                $crate::entity::Mob::load_mob(self, nbt);
                $crate::entity::AbstractSkeleton::reassess_weapon_goal(self);
                $crate::entity::AbstractSkeleton::load_skeleton_extra(self, nbt);
            }

            $($entity)*
        }

        impl $crate::entity::LivingEntity for $ty {
            fn living_base(&self) -> &$crate::entity::LivingEntityBase {
                &self.living_base
            }

            fn get_health(&self) -> f32 {
                *self.entity_data.lock().living_entity().health.get()
            }

            fn set_health(&self, health: f32) {
                let clamped = health.clamp(0.0, self.get_max_health());
                self.entity_data
                    .lock()
                    .living_entity_mut()
                    .health
                    .set(clamped);
            }

            fn is_using_item(&self) -> bool {
                self.living_base.is_using_item()
            }

            fn should_drop_experience(&self) -> bool {
                $crate::entity::Monster::should_drop_experience_monster(self)
            }

            fn should_drop_loot(&self, world: &$crate::world::World) -> bool {
                $crate::entity::Monster::should_drop_loot_monster(self, world)
            }

            fn server_ai_step(&self, entity: &$crate::entity::SharedEntity) {
                $crate::entity::Mob::mob_server_ai_step(self, entity);
            }

            fn ai_step(
                &self,
                entity: &$crate::entity::SharedEntity,
            ) -> Option<$crate::physics::MoveResult> {
                $crate::entity::AbstractSkeleton::skeleton_ai_step(self, entity)
            }

            $($living)*
        }

        impl $crate::entity::Mob for $ty {
            fn mob_base(&self) -> &$crate::entity::MobBase {
                &self.mob_base
            }

            fn tick_goal_selectors(&self, entity: &$crate::entity::SharedEntity) {
                $crate::entity::PathfinderMob::tick_pathfinder_goal_selectors(self, entity);
            }

            fn tick_path_navigation(&self) {
                $crate::entity::PathfinderMob::tick_pathfinder_path_navigation(self);
            }

            fn mob_flags(&self) -> i8 {
                *self.entity_data.lock().mob().mob_flags.get()
            }

            fn set_mob_flags(&self, flags: i8) {
                self.entity_data.lock().mob_mut().mob_flags.set(flags);
            }

            fn wants_to_pick_up(
                &self,
                item_stack: &steel_registry::item_stack::ItemStack,
            ) -> bool {
                $crate::entity::AbstractSkeleton::skeleton_wants_to_pick_up(self, item_stack)
            }

            fn can_use_non_melee_weapon(
                &self,
                item: &steel_registry::item_stack::ItemStack,
            ) -> bool {
                item.is(&steel_registry::vanilla_items::BOW)
            }

            fn get_preferred_weapon_type(&self) -> Option<steel_utils::Identifier> {
                $crate::entity::AbstractSkeleton::skeleton_preferred_weapon_type(self)
            }

            fn populate_default_equipment_slots(
                &self,
                difficulty: $crate::world::DifficultyInstance,
            ) {
                $crate::entity::AbstractSkeleton::populate_skeleton_equipment_slots(
                    self, difficulty,
                );
            }

            fn finalize_spawn(
                &self,
                level: &dyn $crate::world::ServerLevelAccessor,
                difficulty: $crate::world::DifficultyInstance,
                spawn_reason: $crate::entity::EntitySpawnReason,
                group_data: Option<$crate::entity::SpawnGroupData>,
            ) -> Option<$crate::entity::SpawnGroupData> {
                let group_data = $crate::entity::AbstractSkeleton::finalize_spawn_skeleton(
                    self,
                    level,
                    difficulty,
                    spawn_reason,
                    group_data,
                );
                $crate::entity::AbstractSkeleton::skeleton_post_finalize_spawn(self);
                group_data
            }

            $($mob)*
        }

        impl $crate::entity::Monster for $ty {}

        impl $crate::entity::PathfinderMob for $ty {
            fn get_walk_target_value_in(
                &self,
                pos: steel_utils::BlockPos,
                level: &dyn $crate::world::LevelReader,
            ) -> f32 {
                $crate::entity::Monster::get_walk_target_value_monster(self, pos, level)
            }
        }

        impl $crate::entity::RangedAttackMob for $ty {
            fn perform_ranged_attack(
                &self,
                entity: &$crate::entity::SharedEntity,
                target: &$crate::entity::SharedEntity,
                power: f32,
            ) {
                $crate::entity::AbstractSkeleton::perform_skeleton_ranged_attack(
                    self, entity, target, power,
                );
            }
        }

        impl $crate::entity::AbstractSkeleton for $ty {
            fn skeleton_base(&self) -> &$crate::entity::SkeletonBase {
                &self.skeleton_base
            }

            $($skeleton)*
        }
    };
}

pub(crate) use abstract_skeleton_entity;
