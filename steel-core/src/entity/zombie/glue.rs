//! Wires the shared entity traits of a [`Zombie`](super::Zombie) mob to its `Zombie`
//! implementation, like the methods vanilla subclasses inherit.

/// Implements `DefaultEntityPush`, `Entity`, `LivingEntity`, `Mob`, `Monster`,
/// `PathfinderMob` and `Zombie` for a zombie struct.
///
/// The struct needs the fields `base`, `entity_type`, `living_base`, `mob_base`,
/// `zombie_base` and `entity_data` (a `SyncMutex` of its generated entity data, which
/// has a `zombie_mut` layer). Each trait section takes the overrides that differ
/// between zombies.
macro_rules! zombie_entity {
    (
        $ty:ty;
        entity { $($entity:tt)* }
        living { $($living:tt)* }
        mob { $($mob:tt)* }
        zombie { $($zombie:tt)* }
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
                $crate::entity::Zombie::zombie_pre_tick(self.as_ref());
                let entity: $crate::entity::SharedEntity = std::sync::Arc::<Self>::clone(&self);
                $crate::entity::LivingEntity::tick_living_entity(self.as_ref(), &entity);
                $crate::entity::Zombie::tick_zombie_conversion(self.as_ref());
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
                    .unwrap_or(f64::from($crate::entity::zombie::DEFAULT_STEP_HEIGHT))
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
                $crate::entity::Zombie::zombie_swim_sound(self)
            }

            fn swim_splash_sound(&self) -> steel_registry::sound_event::SoundEventRef {
                $crate::entity::Monster::swim_splash_sound_monster(self)
            }

            fn killed_entity(
                &self,
                world: &$crate::world::World,
                entity: &dyn $crate::entity::LivingEntity,
                _source: &$crate::entity::damage::DamageSource,
            ) -> bool {
                $crate::entity::Zombie::zombie_killed_entity(self, world, entity)
            }

            fn save_additional(&self, nbt: &mut simdnbt::owned::NbtCompound) {
                $crate::entity::Zombie::save_zombie(self, nbt);
                $crate::entity::Zombie::save_zombie_extra(self, nbt);
            }

            fn load_additional(&self, nbt: simdnbt::borrow::NbtCompound<'_, '_>) {
                $crate::entity::Zombie::load_zombie(self, nbt);
                $crate::entity::Zombie::load_zombie_extra(self, nbt);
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

            fn is_baby(&self) -> bool {
                $crate::entity::Zombie::is_zombie_baby(self)
            }

            fn is_using_item(&self) -> bool {
                self.living_base.is_using_item()
            }

            fn base_experience_reward(&self) -> i32 {
                $crate::entity::Zombie::zombie_base_experience_reward(self)
            }

            fn hurt_server(
                &self,
                world: &$crate::world::World,
                source: &$crate::entity::damage::DamageSource,
                amount: f32,
            ) -> bool {
                $crate::entity::Zombie::hurt_server_zombie(self, world, source, amount)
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
                $crate::entity::Zombie::zombie_ai_step(self, entity)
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

            fn set_baby(&self, baby: bool) {
                $crate::entity::Zombie::set_zombie_baby(self, baby);
            }

            fn can_hold_item(&self, item_stack: &steel_registry::item_stack::ItemStack) -> bool {
                $crate::entity::Zombie::zombie_can_hold_item(self, item_stack)
            }

            fn wants_to_pick_up(
                &self,
                item_stack: &steel_registry::item_stack::ItemStack,
            ) -> bool {
                $crate::entity::Zombie::zombie_wants_to_pick_up(self, item_stack)
            }

            fn on_offspring_spawned_from_egg(
                &self,
                spawner: &$crate::player::Player,
                offspring: &$crate::entity::SharedEntity,
            ) {
                $crate::entity::Zombie::zombie_on_offspring_spawned_from_egg(
                    self, spawner, offspring,
                );
            }

            fn populate_default_equipment_slots(
                &self,
                difficulty: $crate::world::DifficultyInstance,
            ) {
                $crate::entity::Zombie::populate_zombie_equipment_slots(self, difficulty);
            }

            $($mob)*
        }

        impl $crate::entity::Monster for $ty {
            fn is_preventing_player_rest(
                &self,
                level: &$crate::world::World,
                player: &$crate::player::Player,
            ) -> bool {
                $crate::entity::Zombie::zombie_prevents_player_rest(self, level, player)
            }
        }

        impl $crate::entity::PathfinderMob for $ty {
            fn get_walk_target_value_in(
                &self,
                pos: steel_utils::BlockPos,
                level: &dyn $crate::world::LevelReader,
            ) -> f32 {
                $crate::entity::Monster::get_walk_target_value_monster(self, pos, level)
            }
        }

        impl $crate::entity::Zombie for $ty {
            fn zombie_base(&self) -> &$crate::entity::zombie::ZombieBase {
                &self.zombie_base
            }

            fn with_zombie_data(
                &self,
                f: &mut dyn FnMut(&mut steel_registry::vanilla_entity_data::ZombieEntityData),
            ) {
                f(self.entity_data.lock().zombie_mut());
            }

            $($zombie)*
        }
    };
}

pub(crate) use zombie_entity;
