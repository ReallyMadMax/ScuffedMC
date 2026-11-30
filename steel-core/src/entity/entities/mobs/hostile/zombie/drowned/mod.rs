//! Vanilla `Drowned`: the underwater zombie. It swims after targets in water, heads to
//! the beach at night, throws tridents and rarely carries a nautilus shell.

mod goals;
mod move_control;

use std::sync::{Arc, Weak};

use glam::DVec3;
use steel_macros::entity_behavior;
use steel_registry::biome::BiomeRef;
use steel_registry::entity_type::{EntityAttachments, EntityDimensions, EntityTypeRef};
use steel_registry::fluid::FluidStateExt as _;
use steel_registry::item_stack::ItemStack;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_biome_tags::BiomeTag;
use steel_registry::vanilla_entity_data::DrownedEntityData;
use steel_registry::vanilla_item_tags::ItemTag;
use steel_registry::{
    REGISTRY, TaggedRegistryExt as _, sound_events, vanilla_entities, vanilla_items,
};
use steel_utils::locks::SyncMutex;
use steel_utils::random::{Random as _, RandomSource};
use steel_utils::types::Difficulty;
use steel_utils::{BlockPos, BlockStateId, DowncastType, DowncastTypeKey};

use super::{goals as zombie_goals, zombie_dimensions};
use crate::enchantment_helper;
use crate::entity::ai::navigation::NavigationType;
use crate::entity::ai::path::{Path, PathType};
use crate::entity::damage::DamageSource;
use crate::entity::entities::ThrownTridentEntity;
use crate::entity::monster::is_dark_enough_to_spawn;
use crate::entity::zombie::{
    BABY_HEIGHT, BABY_VEHICLE_ATTACHMENTS, BABY_WIDTH, ZombieBase, zombie_entity,
};
use crate::entity::{
    ENTITIES, Entity, EntityBase, EntityBaseLoad, EntityPose, EntitySpawnReason, LivingEntity,
    LivingEntityBase, Mob, MobBase, Monster, Projectile as _, RangedAttackMob, SharedEntity,
    SpawnGroupData, SpawnRule, Zombie, next_entity_id,
};
use crate::fluid::get_fluid_state_from_block;
use crate::inventory::equipment::EquipmentSlot;
use crate::physics::{MoveResult, MoverType};
use crate::world::{DifficultyInstance, ServerLevelAccessor, World};

const STEP_SOUND_VOLUME: f32 = 0.15;
const STEP_SOUND_PITCH: f32 = 1.0;
const BABY_EYE_HEIGHT: f32 = 0.775;
const BABY_DIMENSIONS: EntityDimensions = EntityDimensions::new_with_attachments(
    BABY_WIDTH,
    BABY_HEIGHT,
    BABY_EYE_HEIGHT,
    EntityAttachments::new(&[], &BABY_VEHICLE_ATTACHMENTS, &[], &[]),
);
/// Vanilla `NAUTILUS_SHELL_CHANCE`.
const NAUTILUS_SHELL_CHANCE: f32 = 0.03;
/// Vanilla `ZOMBIE_NAUTILUS_JOCKEY_CHANCE`.
const ZOMBIE_NAUTILUS_JOCKEY_CHANCE: f32 = 0.5;
/// One spawn in ten gets a trident or fishing rod...
const WEAPON_CHANCE: f32 = 0.9;
/// ...a trident ten times in sixteen.
const WEAPON_ROLL_BOUND: i32 = 16;
const TRIDENT_ROLLS: i32 = 10;
/// Spawns away from drowned-heavy biomes pass one roll in this many...
const SPAWN_ROLL_BOUND: i32 = 40;
/// ...in drowned-heavy biomes (rivers) one in this many.
const FREQUENT_SPAWN_ROLL_BOUND: i32 = 15;
/// Away from rivers, natural drowned spawn deeper than this below sea level.
const MIN_SPAWN_DEPTH: i32 = 5;
const TRIDENT_POWER: f32 = 1.6;
/// Tridents aim at a third of the target's height...
const TRIDENT_AIM_HEIGHT: f64 = 0.333_333_333_333_333_3;
/// ...and this much higher per block of horizontal distance.
const TRIDENT_ARC: f64 = 0.2_f32 as f64;
const SHOOT_PITCH_SPREAD: f32 = 0.4;
const SHOOT_PITCH_MIN: f32 = 0.8;
/// Swimming under water, a drowned keeps this much speed per tick.
const SWIM_DRAG: f64 = 0.9;
const SWIM_ACCELERATION: f32 = 0.01;
/// Path targets nearer than this (squared) count as reached.
const NEXT_POS_CLOSE_SQR: f64 = 4.0;

/// Vanilla `Drowned`.
#[entity_behavior(class = "Drowned", spawn_rule)]
pub struct DrownedEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    zombie_base: ZombieBase,
    entity_data: SyncMutex<DrownedEntityData>,
    /// Vanilla `searchingForLand`, set while swimming up to the surface.
    searching_for_land: SyncMutex<bool>,
}

// SAFETY: The owner-scoped type key uniquely identifies DrownedEntity.
unsafe impl DowncastType for DrownedEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/drowned");
}

impl DrownedEntity {
    pub(crate) const SPAWN_RULE: SpawnRule = Self::check_drowned_spawn_rules;

    /// Creates a new drowned.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Loads a saved drowned.
    #[must_use]
    pub fn from_saved(entity_type: EntityTypeRef, load: EntityBaseLoad) -> Self {
        Self::new_with_base(
            EntityBase::from_load(load, entity_type.dimensions),
            entity_type,
        )
    }

    fn new_with_base(base: EntityBase, entity_type: EntityTypeRef) -> Self {
        let living_base = LivingEntityBase::new(entity_type);
        let mob_base = MobBase::new();
        mob_base
            .pathfinding_malus()
            .lock()
            .set(PathType::Water, 0.0);
        mob_base
            .navigation()
            .lock()
            .set_navigation_type(NavigationType::Amphibious);
        let mut entity_data = DrownedEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);
        ZombieBase::register_goals(&mob_base, zombie_goals::TURTLE_EGG_SOUNDS);
        goals::add_behaviour_goals(&mob_base);

        let drowned = Self {
            base,
            entity_type,
            living_base,
            mob_base,
            zombie_base: ZombieBase::new(),
            entity_data: SyncMutex::new(entity_data),
            searching_for_land: SyncMutex::new(false),
        };
        drowned.set_xp_reward(drowned.default_xp_reward_monster());
        drowned
    }

    /// Vanilla `checkDrownedSpawnRules`: in water over water, rarely, and away from
    /// rivers only deep down.
    pub(crate) fn check_drowned_spawn_rules(
        _entity_type: EntityTypeRef,
        level: &dyn ServerLevelAccessor,
        spawn_reason: EntitySpawnReason,
        pos: BlockPos,
        random: &mut RandomSource,
    ) -> bool {
        let is_water =
            |pos: BlockPos| get_fluid_state_from_block(level.get_block_state(pos)).is_water();
        if !is_water(pos.below()) && !spawn_reason.is_spawner() {
            return false;
        }
        let more_frequent = level
            .biome_at(pos)
            .is_some_and(|biome: BiomeRef| biome.has_tag(&BiomeTag::MORE_FREQUENT_DROWNED_SPAWNS));
        let can_monster_spawn = level.difficulty() != Difficulty::Peaceful
            && (spawn_reason.ignores_light_requirements()
                || is_dark_enough_to_spawn(level, pos, random))
            && (spawn_reason.is_spawner() || is_water(pos));
        if can_monster_spawn
            && (spawn_reason.is_spawner() || spawn_reason == EntitySpawnReason::Reinforcement)
        {
            return true;
        }
        if more_frequent {
            random.next_i32_bounded(FREQUENT_SPAWN_ROLL_BOUND) == 0 && can_monster_spawn
        } else {
            random.next_i32_bounded(SPAWN_ROLL_BOUND) == 0
                && pos.y() < level.sea_level() - MIN_SPAWN_DEPTH
                && can_monster_spawn
        }
    }

    pub(crate) fn is_searching_for_land(&self) -> bool {
        *self.searching_for_land.lock()
    }

    pub(crate) fn set_searching_for_land(&self, searching_for_land: bool) {
        *self.searching_for_land.lock() = searching_for_land;
    }

    /// Vanilla `wantsToSwim`: while heading for land or after a target in water.
    pub(crate) fn wants_to_swim(&self) -> bool {
        self.is_searching_for_land() || self.target().is_some_and(|target| target.is_in_water())
    }

    /// Vanilla `closeToNextPos`: the path's target is within two blocks.
    pub(crate) fn close_to_next_pos(&self) -> bool {
        let target = self.mob_base.navigation().lock().path().map(Path::target);
        target.is_some_and(|pos| {
            let position = self.position();
            let dx = f64::from(pos.x()) - position.x;
            let dy = f64::from(pos.y()) - position.y;
            let dz = f64::from(pos.z()) - position.z;
            dx * dx + dy * dy + dz * dz < NEXT_POS_CLOSE_SQR
        })
    }

    /// Vanilla `Drowned.finalizeSpawn`: the zombie spawn, then rarely a nautilus shell.
    fn finalize_spawn_drowned(
        &self,
        level: &dyn ServerLevelAccessor,
        difficulty: DifficultyInstance,
        spawn_reason: EntitySpawnReason,
        group_data: Option<SpawnGroupData>,
    ) -> Option<SpawnGroupData> {
        let group_data = self.finalize_spawn_zombie(level, difficulty, spawn_reason, group_data);
        if self.equipment_in_slot(EquipmentSlot::OffHand).is_empty()
            && rand::random::<f32>() < NAUTILUS_SHELL_CHANCE
        {
            self.living_base.equipment().lock().set(
                EquipmentSlot::OffHand,
                ItemStack::new(&vanilla_items::NAUTILUS_SHELL),
            );
            self.set_guaranteed_drop(EquipmentSlot::OffHand);
        }
        if matches!(
            spawn_reason,
            EntitySpawnReason::Natural | EntitySpawnReason::Structure
        ) && self
            .equipment_in_slot(EquipmentSlot::MainHand)
            .is(&vanilla_items::TRIDENT)
            && rand::random::<f32>() < ZOMBIE_NAUTILUS_JOCKEY_CHANCE
            && !self.is_baby()
            && !level
                .biome_at(self.block_position())
                .is_some_and(|biome: BiomeRef| {
                    biome.has_tag(&BiomeTag::MORE_FREQUENT_DROWNED_SPAWNS)
                })
        {
            self.ride_new_zombie_nautilus(level, difficulty, spawn_reason);
        }
        group_data
    }

    /// The jockey part of vanilla `Drowned.finalizeSpawn`: a new zombie nautilus, kept
    /// for structure spawns, that this drowned boards once it is in a world.
    fn ride_new_zombie_nautilus(
        &self,
        level: &dyn ServerLevelAccessor,
        difficulty: DifficultyInstance,
        spawn_reason: EntitySpawnReason,
    ) {
        let world = level.get_level();
        let Some(zombie_nautilus) = ENTITIES.create(
            &vanilla_entities::ZOMBIE_NAUTILUS,
            self.position(),
            Arc::downgrade(&world),
        ) else {
            return;
        };
        zombie_nautilus.set_rotation((self.rotation().0, 0.0));
        if let Some(mob) = zombie_nautilus.as_mob() {
            if spawn_reason == EntitySpawnReason::Structure {
                mob.set_persistence_required();
            }
            let _ = mob.finalize_spawn(level, difficulty, spawn_reason, None);
        }
        self.base().queue_spawn_vehicle(zombie_nautilus, false);
    }

    /// Vanilla `travelInWater`: under water and wanting to swim, it drifts freely.
    fn travel_in_water_drowned(
        &self,
        entity: &SharedEntity,
        input: DVec3,
        base_gravity: f64,
        is_falling: bool,
        old_y: f64,
    ) -> Option<MoveResult> {
        if !(self.is_under_water() && self.wants_to_swim()) {
            return self.default_travel_in_water(entity, input, base_gravity, is_falling, old_y);
        }
        self.move_relative(SWIM_ACCELERATION, input);
        let result = Arc::clone(entity).move_entity(MoverType::SelfMovement, self.velocity());
        self.set_velocity(self.velocity() * SWIM_DRAG);
        result
    }
}

impl RangedAttackMob for DrownedEntity {
    /// Vanilla `performRangedAttack`: throws a trident (its own, else a plain one).
    fn perform_ranged_attack(&self, entity: &SharedEntity, target: &SharedEntity, _power: f32) {
        let Some(world) = self.level() else {
            return;
        };
        let main_hand = self.equipment_in_slot(EquipmentSlot::MainHand);
        let mut trident_item = if main_hand.is(&vanilla_items::TRIDENT) {
            main_hand
        } else {
            ItemStack::new(&vanilla_items::TRIDENT)
        };
        let trident = ThrownTridentEntity::thrown_by(entity, next_entity_id(), &trident_item);
        let position = self.position();
        let target_position = target.position();
        let target_height = f64::from(target.base().dimensions().height);
        let xd = target_position.x - position.x;
        let yd = target_position.y + target_height * TRIDENT_AIM_HEIGHT - trident.position().y;
        let zd = target_position.z - position.z;
        let distance = (xd * xd + zd * zd).sqrt();
        trident.shoot(
            DVec3::new(xd, yd + distance * TRIDENT_ARC, zd),
            TRIDENT_POWER,
            self.ranged_attack_uncertainty(&world),
        );
        let trident: SharedEntity = Arc::new(trident);
        match world.try_add_entity(Arc::clone(&trident)) {
            Ok(()) => enchantment_helper::on_projectile_spawned(
                &world,
                &mut trident_item,
                trident.as_ref(),
                Some(entity),
            ),
            Err(error) => log::debug!("failed to add a drowned's trident: {error}"),
        }
        let pitch = 1.0 / (rand::random::<f32>() * SHOOT_PITCH_SPREAD + SHOOT_PITCH_MIN);
        self.play_sound(&sound_events::ENTITY_DROWNED_SHOOT, 1.0, pitch);
    }
}

zombie_entity! {
    DrownedEntity;
    entity {
        fn dimensions_for_pose(&self, _pose: EntityPose) -> EntityDimensions {
            zombie_dimensions(self, BABY_DIMENSIONS)
        }

        fn play_step_sound(&self, _pos: BlockPos, _state: BlockStateId) {
            self.play_sound(&sound_events::ENTITY_DROWNED_STEP, STEP_SOUND_VOLUME, STEP_SOUND_PITCH);
        }

        /// Vanilla `isPushedByFluid`: not while swimming.
        fn is_pushed_by_fluid(&self) -> bool {
            !self.is_swimming()
        }

        /// Vanilla `updateSwimming`: swims while under water and wanting to.
        fn update_swimming(&self) {
            self.set_shared_swimming(
                self.is_effective_ai() && self.is_under_water() && self.wants_to_swim(),
            );
        }
    }
    living {
        fn hurt_sound(&self, _source: &DamageSource) -> Option<SoundEventRef> {
            Some(if self.is_in_water() {
                &sound_events::ENTITY_DROWNED_HURT_WATER
            } else {
                &sound_events::ENTITY_DROWNED_HURT
            })
        }

        fn death_sound(&self) -> Option<SoundEventRef> {
            Some(if self.is_in_water() {
                &sound_events::ENTITY_DROWNED_DEATH_WATER
            } else {
                &sound_events::ENTITY_DROWNED_DEATH
            })
        }

        fn travel_in_water(
            &self,
            entity: &SharedEntity,
            input: DVec3,
            base_gravity: f64,
            is_falling: bool,
            old_y: f64,
        ) -> Option<MoveResult> {
            self.travel_in_water_drowned(entity, input, base_gravity, is_falling, old_y)
        }
    }
    mob {
        fn ambient_sound(&self) -> Option<SoundEventRef> {
            Some(if self.is_in_water() {
                &sound_events::ENTITY_DROWNED_AMBIENT_WATER
            } else {
                &sound_events::ENTITY_DROWNED_AMBIENT
            })
        }

        fn do_hurt_target(&self, entity: &SharedEntity, world: &World, target: &SharedEntity) -> bool {
            self.do_hurt_target_zombie(entity, world, target)
        }

        fn finalize_spawn(
            &self,
            level: &dyn ServerLevelAccessor,
            difficulty: DifficultyInstance,
            spawn_reason: EntitySpawnReason,
            group_data: Option<SpawnGroupData>,
        ) -> Option<SpawnGroupData> {
            self.finalize_spawn_drowned(level, difficulty, spawn_reason, group_data)
        }

        /// Vanilla `canReplaceCurrentItem`: a nautilus shell is never swapped out.
        fn can_replace_current_item(
            &self,
            new_item_stack: &ItemStack,
            current_item_stack: &ItemStack,
            slot: EquipmentSlot,
        ) -> bool {
            !current_item_stack.is(&vanilla_items::NAUTILUS_SHELL)
                && self.mob_can_replace_current_item(new_item_stack, current_item_stack, slot)
        }

        /// Vanilla `checkSpawnObstruction`: water does not obstruct a drowned.
        fn check_spawn_obstruction(&self, level: &dyn ServerLevelAccessor) -> bool {
            level.is_unobstructed(self)
        }

        fn tick_move_control(&self) {
            move_control::tick(self);
        }
    }
    zombie {
        fn converts_in_water(&self) -> bool {
            false
        }

        fn can_spawn_in_liquids(&self) -> bool {
            true
        }

        fn zombie_swim_sound(&self) -> SoundEventRef {
            &sound_events::ENTITY_DROWNED_SWIM
        }

        /// Vanilla `Drowned.populateDefaultEquipmentSlots`: no armor; one in ten holds a
        /// trident or a fishing rod.
        fn populate_zombie_equipment_slots(&self, _difficulty: DifficultyInstance) {
            if rand::random::<f32>() <= WEAPON_CHANCE {
                return;
            }
            let weapon = if rand::random_range(0..WEAPON_ROLL_BOUND) < TRIDENT_ROLLS {
                &vanilla_items::TRIDENT
            } else {
                &vanilla_items::FISHING_ROD
            };
            self.living_base
                .equipment()
                .lock()
                .set(EquipmentSlot::MainHand, ItemStack::new(weapon));
        }

        /// Vanilla `Drowned.wantsToPickUp`: never spears.
        fn zombie_wants_to_pick_up(&self, item_stack: &ItemStack) -> bool {
            !REGISTRY.items.is_in_tag(item_stack.item(), &ItemTag::SPEARS)
                && !item_stack.is(&vanilla_items::GLOW_INK_SAC)
                && self.zombie_can_hold_item(item_stack)
        }
    }
}
