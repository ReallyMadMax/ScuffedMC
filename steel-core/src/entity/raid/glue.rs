//! The entity trait impls every raider shares.

/// Implements the vanilla `Raider` (and `PatrollingMonster`) plumbing for a raider kind.
///
/// The struct needs the fields `base`, `entity_type`, `living_base`, `mob_base`,
/// `raider_base` and `entity_data` (a `SyncMutex` of generated entity data with a
/// `raider` layer). `sounds` names the ambient, hurt and death sounds. The `raider` block
/// holds the kind's [`Raider`](crate::entity::Raider) methods (`apply_raid_buffs`,
/// `celebrate_sound`, hooks); `entity`, `living` and `mob` add overrides the glue does
/// not define.
macro_rules! raider_entity {
    (
        $ty:ty;
        sounds { ambient: $ambient:expr, hurt: $hurt:expr, death: $death:expr $(,)? }
        raider { $($raider:tt)* }
        entity { $($entity:tt)* }
        living { $($living:tt)* }
        mob { $($mob:tt)* }
    ) => {
        impl $crate::entity::Raider for $ty {
            fn raider_base(&self) -> &$crate::entity::RaiderBase {
                &self.raider_base
            }

            fn is_celebrating(&self) -> bool {
                *self.entity_data.lock().raider().is_celebrating.get()
            }

            fn set_celebrating(&self, celebrating: bool) {
                self.entity_data
                    .lock()
                    .raider_mut()
                    .is_celebrating
                    .set(celebrating);
            }

            $($raider)*
        }

        impl $crate::entity::DefaultEntityPush for $ty {}

        impl $crate::entity::Entity for $ty {
            fn as_default_entity_push(&self) -> Option<&dyn $crate::entity::DefaultEntityPush> {
                Some(self)
            }

            fn base(&self) -> &$crate::entity::EntityBase {
                &self.base
            }

            fn entity_type(&self) -> ::steel_registry::entity_type::EntityTypeRef {
                self.entity_type
            }

            fn base_tick(&self) {
                $crate::entity::Mob::base_tick_mob(self);
            }

            fn dimensions_for_pose(
                &self,
                _pose: $crate::entity::EntityPose,
            ) -> ::steel_registry::entity_type::EntityDimensions {
                self.entity_type
                    .dimensions
                    .scale($crate::entity::LivingEntity::get_scale(self))
            }

            fn synced_data(&self) -> Option<&dyn $crate::entity::EntitySyncedData> {
                Some(&self.entity_data)
            }

            fn update_data_before_sync(&self) {
                $crate::entity::sync_dirty_mob_effects(&self.living_base, &self.entity_data);
            }

            fn sound_source(&self) -> ::steel_protocol::packets::game::SoundSource {
                $crate::entity::Monster::sound_source_monster(self)
            }

            fn fall_sounds(
                &self,
            ) -> (
                ::steel_registry::sound_event::SoundEventRef,
                ::steel_registry::sound_event::SoundEventRef,
            ) {
                $crate::entity::Monster::fall_sounds_monster(self)
            }

            fn swim_sound(&self) -> ::steel_registry::sound_event::SoundEventRef {
                $crate::entity::Monster::swim_sound_monster(self)
            }

            fn swim_splash_sound(&self) -> ::steel_registry::sound_event::SoundEventRef {
                $crate::entity::Monster::swim_splash_sound_monster(self)
            }

            fn save_additional(&self, nbt: &mut ::simdnbt::owned::NbtCompound) {
                $crate::entity::Mob::save_mob(self, nbt);
                $crate::entity::Raider::save_raider(self, nbt);
                $crate::entity::Raider::save_raider_extra(self, nbt);
            }

            fn load_additional(&self, nbt: ::simdnbt::borrow::NbtCompound<'_, '_>) {
                $crate::entity::Mob::load_mob(self, nbt);
                $crate::entity::Raider::load_raider(self, nbt);
                $crate::entity::Raider::load_raider_extra(self, nbt);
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

            fn hurt_sound(
                &self,
                _source: &$crate::entity::damage::DamageSource,
            ) -> Option<::steel_registry::sound_event::SoundEventRef> {
                Some($hurt)
            }

            fn death_sound(&self) -> Option<::steel_registry::sound_event::SoundEventRef> {
                Some($death)
            }

            /// Vanilla `Raider.hurtServer`: the raid's bar updates first.
            fn hurt_server(
                &self,
                world: &$crate::world::World,
                source: &$crate::entity::damage::DamageSource,
                damage: f32,
            ) -> bool {
                $crate::entity::Raider::raider_before_hurt(self);
                self.default_hurt_server(world, source, damage)
            }

            /// Vanilla `Raider.die`: the raider leaves its raid.
            fn die(&self, source: &$crate::entity::damage::DamageSource) {
                $crate::entity::Raider::raider_die(self, source);
                self.default_die(source);
            }

            fn is_using_item(&self) -> bool {
                self.living_base.is_using_item()
            }

            fn get_projectile(
                &self,
                weapon: &::steel_registry::item_stack::ItemStack,
            ) -> ::steel_registry::item_stack::ItemStack {
                $crate::entity::Monster::monster_get_projectile(self, weapon)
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
                // Vanilla ticks item use for every living entity; Steel's mobs opt in.
                $crate::entity::mob_item_use::tick_using_item(self, entity);
                $crate::entity::Raider::raider_pre_ai_step(self, entity);
                $crate::entity::Raider::raider_ai_step(self, entity);
                let result = $crate::entity::Monster::monster_ai_step(self, entity);
                $crate::entity::Raider::raider_post_ai_step(self, entity);
                result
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

            fn ambient_sound(&self) -> Option<::steel_registry::sound_event::SoundEventRef> {
                Some($ambient)
            }

            fn remove_when_far_away(&self, dist_sqr: f64) -> bool {
                $crate::entity::Raider::raider_remove_when_far_away(self, dist_sqr)
            }

            fn requires_custom_persistence(&self) -> bool {
                self.is_passenger()
                    || $crate::entity::leash::Leashable::is_leashed(self)
                    || $crate::entity::Raider::raider_requires_custom_persistence(self)
            }

            fn finalize_spawn(
                &self,
                level: &dyn $crate::world::ServerLevelAccessor,
                difficulty: $crate::world::DifficultyInstance,
                spawn_reason: $crate::entity::EntitySpawnReason,
                group_data: Option<$crate::entity::SpawnGroupData>,
            ) -> Option<$crate::entity::SpawnGroupData> {
                $crate::entity::Raider::raider_finalize_spawn_extra(
                    self,
                    level,
                    difficulty,
                    spawn_reason,
                );
                $crate::entity::raid::finalize_raider_spawn(
                    self,
                    level,
                    difficulty,
                    spawn_reason,
                    group_data,
                )
            }

            /// Vanilla `Raider.pickUpItem`.
            fn pick_up_item(
                &self,
                world: &::std::sync::Arc<$crate::world::World>,
                item_entity: &$crate::entity::entities::ItemEntity,
            ) {
                if !$crate::entity::Raider::raider_pick_up_banner(self, world, item_entity) {
                    $crate::entity::Raider::raider_pick_up_other(self, world, item_entity);
                }
            }

            $($mob)*
        }

        impl $crate::entity::Monster for $ty {
            fn update_no_action_time(&self) {
                $crate::entity::Raider::raider_update_no_action_time(self);
            }
        }

        impl $crate::entity::PathfinderMob for $ty {
            fn get_walk_target_value_in(
                &self,
                pos: ::steel_utils::BlockPos,
                level: &dyn $crate::world::LevelReader,
            ) -> f32 {
                $crate::entity::Raider::raider_walk_target_value(self, pos, level)
            }
        }
    };
}

pub(crate) use raider_entity;
