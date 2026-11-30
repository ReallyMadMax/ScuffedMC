//! The entity trait impls both guardians share.

/// Implements the vanilla `Guardian` methods both guardians share. The struct needs the
/// fields `base`, `entity_type`, `living_base`, `mob_base`, `stroll_triggered` and
/// `entity_data` (a `SyncMutex` of generated entity data with a `guardian` layer). The
/// `guardian` block holds the per-kind [`Guardian`](super::Guardian) methods; `mob` adds
/// `Mob` overrides.
macro_rules! guardian_entity {
    (
        $ty:ty;
        guardian { $($guardian:tt)* }
        mob { $($mob:tt)* }
    ) => {
        impl Guardian for $ty {
            fn is_moving(&self) -> bool {
                *self.entity_data.lock().guardian().id_moving.get()
            }

            fn set_moving(&self, moving: bool) {
                self.entity_data.lock().guardian_mut().id_moving.set(moving);
            }

            fn active_attack_target(&self) -> i32 {
                *self.entity_data.lock().guardian().id_attack_target.get()
            }

            fn set_active_attack_target(&self, entity_id: i32) {
                self.entity_data
                    .lock()
                    .guardian_mut()
                    .id_attack_target
                    .set(entity_id);
            }

            fn trigger_stroll(&self) {
                self.stroll_triggered
                    .store(true, ::std::sync::atomic::Ordering::Relaxed);
            }

            fn take_stroll_trigger(&self) -> bool {
                self.stroll_triggered
                    .swap(false, ::std::sync::atomic::Ordering::Relaxed)
            }

            $($guardian)*
        }

        impl $crate::entity::DefaultEntityPush for $ty {}

        impl Entity for $ty {
            fn as_default_entity_push(&self) -> Option<&dyn $crate::entity::DefaultEntityPush> {
                Some(self)
            }

            fn base(&self) -> &EntityBase {
                &self.base
            }

            fn entity_type(&self) -> EntityTypeRef {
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
                    .scale(LivingEntity::get_scale(self))
            }

            fn synced_data(&self) -> Option<&dyn $crate::entity::EntitySyncedData> {
                Some(&self.entity_data)
            }

            fn update_data_before_sync(&self) {
                $crate::entity::sync_dirty_mob_effects(&self.living_base, &self.entity_data);
            }

            fn sound_source(&self) -> ::steel_protocol::packets::game::SoundSource {
                Monster::sound_source_monster(self)
            }

            fn fall_sounds(&self) -> (SoundEventRef, SoundEventRef) {
                Monster::fall_sounds_monster(self)
            }

            fn swim_sound(&self) -> SoundEventRef {
                Monster::swim_sound_monster(self)
            }

            fn swim_splash_sound(&self) -> SoundEventRef {
                Monster::swim_splash_sound_monster(self)
            }

            fn movement_emission(&self) -> $crate::entity::EntityMovementEmission {
                $crate::entity::EntityMovementEmission::Events
            }

            fn save_additional(&self, nbt: &mut ::simdnbt::owned::NbtCompound) {
                self.save_mob(nbt);
            }

            fn load_additional(&self, nbt: ::simdnbt::borrow::NbtCompound<'_, '_>) {
                self.load_mob(nbt);
            }
        }

        impl LivingEntity for $ty {
            fn living_base(&self) -> &LivingEntityBase {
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

            fn hurt_sound(&self, _source: &DamageSource) -> Option<SoundEventRef> {
                let sounds = self.sounds();
                Some(if self.is_in_water() {
                    sounds.hurt
                } else {
                    sounds.hurt_land
                })
            }

            fn death_sound(&self) -> Option<SoundEventRef> {
                let sounds = self.sounds();
                Some(if self.is_in_water() {
                    sounds.death
                } else {
                    sounds.death_land
                })
            }

            fn hurt_server(&self, world: &World, source: &DamageSource, damage: f32) -> bool {
                self.guardian_hurt_server(world, source, damage)
            }

            fn travel_in_water(
                &self,
                entity: &SharedEntity,
                input: DVec3,
                _base_gravity: f64,
                _is_falling: bool,
                _old_y: f64,
            ) -> Option<MoveResult> {
                self.guardian_travel_in_water(entity, input)
            }

            fn should_drop_experience(&self) -> bool {
                Monster::should_drop_experience_monster(self)
            }

            fn should_drop_loot(&self, world: &World) -> bool {
                Monster::should_drop_loot_monster(self, world)
            }

            fn server_ai_step(&self, entity: &SharedEntity) {
                $crate::entity::Mob::mob_server_ai_step(self, entity);
            }

            fn ai_step(&self, entity: &SharedEntity) -> Option<MoveResult> {
                self.guardian_ai_step(entity)
            }
        }

        impl $crate::entity::Mob for $ty {
            fn mob_base(&self) -> &MobBase {
                &self.mob_base
            }

            fn tick_goal_selectors(&self, entity: &SharedEntity) {
                PathfinderMob::tick_pathfinder_goal_selectors(self, entity);
            }

            fn tick_path_navigation(&self) {
                PathfinderMob::tick_pathfinder_path_navigation(self);
            }

            fn tick_move_control(&self) {
                self.tick_guardian_move_control();
            }

            fn mob_flags(&self) -> i8 {
                *self.entity_data.lock().mob().mob_flags.get()
            }

            fn set_mob_flags(&self, flags: i8) {
                self.entity_data.lock().mob_mut().mob_flags.set(flags);
            }

            fn ambient_sound(&self) -> Option<SoundEventRef> {
                let sounds = self.sounds();
                Some(if self.is_in_water() {
                    sounds.ambient
                } else {
                    sounds.ambient_land
                })
            }

            fn ambient_sound_interval(&self) -> i32 {
                AMBIENT_SOUND_INTERVAL
            }

            /// Vanilla `Guardian.checkSpawnObstruction`: water does not obstruct.
            fn check_spawn_obstruction(
                &self,
                level: &dyn $crate::world::ServerLevelAccessor,
            ) -> bool {
                level.is_unobstructed(self)
            }

            fn max_head_x_rot(&self) -> f32 {
                MAX_HEAD_X_ROT
            }

            $($mob)*
        }

        impl Monster for $ty {}

        impl PathfinderMob for $ty {
            /// Vanilla `Guardian.getWalkTargetValue`: water, the darker the better.
            fn get_walk_target_value_in(&self, pos: BlockPos, level: &dyn LevelReader) -> f32 {
                if is_water(level, pos) {
                    WATER_WALK_TARGET_VALUE + level.pathfinding_cost_from_light_levels(pos)
                } else {
                    Monster::get_walk_target_value_monster(self, pos, level)
                }
            }
        }
    };
}

pub(super) use guardian_entity;
