use std::sync::Arc;

use glam::DVec3;
use steel_math::vector::normalize;
use steel_registry::entity_type::EntityTypeRef;
use steel_registry::item_stack::ItemStack;
use steel_registry::{vanilla_entities, vanilla_items};
use steel_utils::value_providers::UniformIntProvider;
use steel_utils::{BlockPos, SectionPos};

use super::{EntityTracker, PositionTracker};
use crate::behavior::BlockStateBehaviorExt as _;
use crate::entity::ai::brain::memory::{self, EntityMemoryValue, MemoryModuleType, WalkTarget};
use crate::entity::ai::goal::random_pos::default_random_pos;
use crate::entity::ai::path::PathComputationType;
use crate::entity::entities::ItemEntity;
use crate::entity::{Entity, LivingEntity, Mob, PathfinderMob, SharedEntity, next_entity_id};
use crate::inventory::equipment::EquipmentSlot;
use crate::world::World;

/// Extra attempts at finding a swimmable position.
const MAX_SWIMMABLE_POS_RETRIES: i32 = 10;
/// Vanilla `throwItem`'s default throw speed along each axis.
const THROW_VELOCITY: f32 = 0.3;
/// How far below the eyes a thrown item leaves the hand.
const HAND_Y_DISTANCE_FROM_EYE: f32 = 0.3;

/// Vanilla `BowItem.getDefaultProjectileRange`.
const BOW_PROJECTILE_RANGE: i32 = 15;
/// Vanilla `CrossbowItem.getDefaultProjectileRange`.
const CROSSBOW_PROJECTILE_RANGE: i32 = 8;

/// Shared behavior helpers (vanilla `BehaviorUtils`).
pub struct BehaviorUtils;

impl BehaviorUtils {
    /// Vanilla `isWithinAttackRange`: within its projectile weapon's range less
    /// `projectile_attack_range_margin`, or else within melee reach.
    pub fn is_within_attack_range<E: Mob + ?Sized>(
        body: &E,
        target: &dyn LivingEntity,
        projectile_attack_range_margin: i32,
    ) -> bool {
        let main_hand = body.equipment_in_slot(EquipmentSlot::MainHand);
        if let Some(range) = Self::default_projectile_range(&main_hand)
            && body.can_use_non_melee_weapon(&main_hand)
        {
            let max_allowed_distance = f64::from(range - projectile_attack_range_margin);
            return target.position().distance_squared(body.position())
                < max_allowed_distance * max_allowed_distance;
        }
        body.is_within_melee_attack_range(target)
    }

    /// Vanilla `ProjectileWeaponItem.getDefaultProjectileRange`: bows reach fifteen
    /// blocks and crossbows eight; anything else is no projectile weapon.
    fn default_projectile_range(item: &ItemStack) -> Option<i32> {
        if item.is(&vanilla_items::BOW) {
            Some(BOW_PROJECTILE_RANGE)
        } else if item.is(&vanilla_items::CROSSBOW) {
            Some(CROSSBOW_PROJECTILE_RANGE)
        } else {
            None
        }
    }

    /// Vanilla `findSectionClosestToVillage`: the first of the sections at most `radius`
    /// away that is nearest a village and nearer than `center`, else `center` itself.
    #[must_use]
    pub fn find_section_closest_to_village(
        world: &World,
        center: SectionPos,
        radius: i32,
    ) -> SectionPos {
        let storage = world.poi_storage.lock();
        let center_distance = storage.sections_to_village(center);
        SectionPos::cube(center, radius)
            .map(|section| (section, storage.sections_to_village(section)))
            .filter(|&(_, distance)| distance < center_distance)
            .min_by_key(|&(_, distance)| distance)
            .map_or(center, |(section, _)| section)
    }

    /// Vanilla `UniformInt.sample` on the runtime RNG.
    #[must_use]
    pub fn sample(range: UniformIntProvider) -> i32 {
        rand::random_range(range.min_inclusive..=range.max_inclusive)
    }

    /// Whether `body` remembers a breeding partner.
    #[must_use]
    pub fn is_breeding(body: &dyn LivingEntity) -> bool {
        body.living_base()
            .brain()
            .has_memory_value(&memory::BREED_TARGET)
    }

    /// Whether `body` sees `target` among its visible living entities.
    #[must_use]
    pub fn entity_is_visible(body: &dyn LivingEntity, target: &dyn Entity) -> bool {
        body.living_base()
            .brain()
            .get_memory(&memory::NEAREST_VISIBLE_LIVING_ENTITIES)
            .is_some_and(|visible| visible.contains(body, target))
    }

    /// Whether `memory` holds a living entity of `target_type` that `body` sees.
    #[must_use]
    pub fn target_is_valid<T: EntityMemoryValue>(
        body: &dyn LivingEntity,
        memory: &'static MemoryModuleType<T>,
        target_type: EntityTypeRef,
    ) -> bool {
        body.living_base()
            .brain()
            .get_memory(memory)
            .map(|target| target.shared_entity())
            .filter(|target| target.entity_type() == target_type)
            .filter(|target| {
                target
                    .as_living_entity()
                    .is_some_and(LivingEntity::is_alive)
            })
            .is_some_and(|target| Self::entity_is_visible(body, target.as_ref()))
    }

    /// Makes `looker` look at `target`'s eyes.
    pub fn look_at_entity(looker: &dyn LivingEntity, target: &SharedEntity) {
        looker.living_base().brain().set_memory(
            &memory::LOOK_TARGET,
            EntityTracker::new(Arc::clone(target), true).into(),
        );
    }

    /// Makes two living entities look and walk at each other.
    pub fn lock_gaze_and_walk_to_each_other(
        entity1: &SharedEntity,
        entity2: &SharedEntity,
        speed_modifier: f32,
        close_enough_distance: i32,
    ) {
        let (Some(living1), Some(living2)) =
            (entity1.as_living_entity(), entity2.as_living_entity())
        else {
            return;
        };
        Self::look_at_entity(living1, entity2);
        Self::look_at_entity(living2, entity1);
        Self::set_walk_and_look_target_memories(
            living1,
            EntityTracker::new(Arc::clone(entity2), true).into(),
            speed_modifier,
            close_enough_distance,
        );
        Self::set_walk_and_look_target_memories(
            living2,
            EntityTracker::new(Arc::clone(entity1), true).into(),
            speed_modifier,
            close_enough_distance,
        );
    }

    /// Throws `item` from `thrower`'s hand towards `target_pos` (vanilla `throwItem`).
    pub fn throw_item(thrower: &dyn LivingEntity, item: ItemStack, target_pos: DVec3) {
        let throw_velocity = f64::from(THROW_VELOCITY);
        Self::throw_item_with_velocity(
            thrower,
            item,
            target_pos,
            DVec3::splat(throw_velocity),
            HAND_Y_DISTANCE_FROM_EYE,
        );
    }

    /// Throws `item` from `hand_y_distance_from_eye` below `thrower`'s eyes towards
    /// `target_pos`, at `throw_velocity` along each axis (vanilla's five-argument
    /// `throwItem`).
    pub fn throw_item_with_velocity(
        thrower: &dyn LivingEntity,
        item: ItemStack,
        target_pos: DVec3,
        throw_velocity: DVec3,
        hand_y_distance_from_eye: f32,
    ) {
        let Some(world) = thrower.level() else {
            return;
        };
        let position = thrower.position();
        let hand = DVec3::new(
            position.x,
            thrower.get_eye_y() - f64::from(hand_y_distance_from_eye),
            position.z,
        );
        let throw_vector = normalize(target_pos - position) * throw_velocity;
        let item_entity = ItemEntity::with_item_and_velocity(
            &vanilla_entities::ITEM,
            next_entity_id(),
            hand,
            item,
            throw_vector,
            Arc::downgrade(&world),
        );
        item_entity.set_thrower(thrower.uuid());
        item_entity.set_default_pickup_delay();
        if let Err(error) = world.try_add_entity(Arc::new(item_entity)) {
            log::debug!("failed to add an item thrown by {}: {error}", thrower.id());
        }
    }

    /// Vanilla `getNearestTarget`: whichever of the remembered and the new target is closer.
    #[must_use]
    pub fn nearest_target(
        body: &dyn LivingEntity,
        current: Option<SharedEntity>,
        other: SharedEntity,
    ) -> SharedEntity {
        let Some(current) = current else {
            return other;
        };
        let position = body.position();
        if current.position().distance_squared(position)
            < other.position().distance_squared(position)
        {
            current
        } else {
            other
        }
    }

    /// Vanilla `isOtherTargetMuchFurtherAwayThanCurrentAttackTarget`.
    #[must_use]
    pub fn is_other_target_much_further_away_than_current_attack_target(
        body: &dyn LivingEntity,
        other: &dyn Entity,
        how_much_further_away: f64,
    ) -> bool {
        let Some(current) = body
            .living_base()
            .brain()
            .get_memory(&memory::ATTACK_TARGET)
        else {
            return false;
        };
        let position = body.position();
        let to_current = current.entity().position().distance_squared(position);
        let to_other = other.position().distance_squared(position);
        to_other > to_current + how_much_further_away * how_much_further_away
    }

    /// Makes `walker` look and walk at `target`.
    pub fn set_walk_and_look_target_memories(
        walker: &dyn LivingEntity,
        target: PositionTracker,
        speed_modifier: f32,
        close_enough_distance: i32,
    ) {
        let brain = walker.living_base().brain();
        brain.set_memory(&memory::LOOK_TARGET, target.clone());
        brain.set_memory(
            &memory::WALK_TARGET,
            WalkTarget::new(target, speed_modifier, close_enough_distance),
        );
    }

    /// A random nearby position the body can swim through.
    pub fn get_random_swimmable_pos<E: PathfinderMob + ?Sized>(
        body: &E,
        max_horizontal_distance: i32,
        max_vertical_distance: i32,
    ) -> Option<DVec3> {
        let world = body.level()?;
        let mut target = default_random_pos(body, max_horizontal_distance, max_vertical_distance);
        let mut count = 0;
        while let Some(position) = target {
            let pos = BlockPos::containing(position.x, position.y, position.z);
            if world
                .get_block_state(pos)
                .is_pathfindable(PathComputationType::Water)
            {
                break;
            }
            if count >= MAX_SWIMMABLE_POS_RETRIES {
                break;
            }
            count += 1;
            target = default_random_pos(body, max_horizontal_distance, max_vertical_distance);
        }
        target
    }
}
