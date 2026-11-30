//! Vanilla `SkeletonTrapGoal`: a lightning trap horse springs on a nearby player.

use std::sync::Arc;

use glam::DVec3;
use steel_registry::data_components::components::ItemEnchantments;
use steel_registry::data_components::vanilla_components::ENCHANTMENTS;
use steel_registry::item_stack::ItemStack;
use steel_registry::{vanilla_enchantment_providers, vanilla_entities, vanilla_items};
use steel_utils::Downcast as _;

use crate::enchantment_helper;
use crate::entity::ai::goal::{Goal, GoalControls};
use crate::entity::entities::{LightningBoltEntity, SkeletonEntity};
use crate::entity::projectile::triangle_random;
use crate::entity::tamable_animal::runtime_random;
use crate::entity::{
    AbstractHorse, AgeableMob, Entity, EntitySpawnReason, LivingEntity, Mob, PathfinderMob,
    SharedEntity, next_entity_id, start_riding_entities,
};
use crate::inventory::equipment::EquipmentSlot;
use crate::world::{DifficultyInstance, World};

use super::SkeletonHorseEntity;

/// Vanilla `canUse`: a living, non-spectating player this close springs the trap.
const TRAP_TRIGGER_RANGE: f64 = 10.0;
/// The trap brings this many more horses, each with a rider.
const OTHER_HORSES: usize = 3;
/// Vanilla `triangle(0.0, 1.1485)`: the spread of the other horses' push.
const OTHER_HORSE_PUSH: f64 = 1.1485;
const TRAP_INVULNERABLE_TICKS: i32 = 60;

/// Springs a trap horse: it tames, grows up and calls down a visual bolt.
pub struct SkeletonTrapGoal;

impl Goal for SkeletonTrapGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::EMPTY
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        mob.downcast_ref::<SkeletonHorseEntity>()
            .is_some_and(SkeletonHorseEntity::is_trap)
            && mob.level().is_some_and(|world| {
                world
                    .nearest_player(mob.position(), TRAP_TRIGGER_RANGE, |player| {
                        !player.is_spectator() && LivingEntity::is_alive(player)
                    })
                    .is_some()
            })
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, entity: &SharedEntity) {
        let Some(horse) = mob.downcast_ref::<SkeletonHorseEntity>() else {
            return;
        };
        let Some(world) = mob.level() else {
            return;
        };
        let difficulty = world.get_current_difficulty_at(mob.block_position());
        horse.spring_trap();
        horse.set_tamed(true);
        horse.set_age(0);
        let bolt = LightningBoltEntity::new(
            &vanilla_entities::LIGHTNING_BOLT,
            next_entity_id(),
            mob.position(),
            Arc::downgrade(&world),
        );
        bolt.set_visual_only(true);
        if let Err(error) = world.try_add_entity(Arc::new(bolt)) {
            log::debug!("failed to add the skeleton trap's bolt: {error}");
        }

        let position = mob.position();
        let rider = create_skeleton(&world, difficulty, position);
        let _ = start_riding_entities(&rider, entity);
        if let Err(error) = world.try_add_fresh_entity_with_passengers(rider) {
            log::debug!("failed to add the skeleton trap's rider: {error}");
        }
        for _ in 0..OTHER_HORSES {
            let other_horse = create_horse(&world, difficulty, position);
            let other_rider = create_skeleton(&world, difficulty, position);
            let _ = start_riding_entities(&other_rider, &other_horse);
            other_horse.set_velocity(
                other_horse.velocity()
                    + DVec3::new(
                        triangle_random(0.0, OTHER_HORSE_PUSH),
                        0.0,
                        triangle_random(0.0, OTHER_HORSE_PUSH),
                    ),
            );
            other_horse.mark_velocity_sync();
            if let Err(error) = world.try_add_fresh_entity_with_passengers(other_horse) {
                log::debug!("failed to add a skeleton trap horse: {error}");
            }
        }
    }
}

/// Vanilla `SkeletonTrapGoal.createHorse`: a tame, grown, persistent trap horse.
fn create_horse(
    world: &Arc<World>,
    difficulty: DifficultyInstance,
    position: DVec3,
) -> SharedEntity {
    let horse = Arc::new(SkeletonHorseEntity::new(
        &vanilla_entities::SKELETON_HORSE,
        next_entity_id(),
        position,
        Arc::downgrade(world),
    ));
    let _ = horse.finalize_spawn(world, difficulty, EntitySpawnReason::Triggered, None);
    horse.set_invulnerable_time(TRAP_INVULNERABLE_TICKS);
    horse.set_persistence_required();
    horse.set_tamed(true);
    horse.set_age(0);
    horse
}

/// Vanilla `SkeletonTrapGoal.createSkeleton`: a persistent rider in at least an iron
/// helmet, its weapon and helmet enchanted anew.
fn create_skeleton(
    world: &Arc<World>,
    difficulty: DifficultyInstance,
    position: DVec3,
) -> SharedEntity {
    let skeleton = Arc::new(SkeletonEntity::new(
        &vanilla_entities::SKELETON,
        next_entity_id(),
        position,
        Arc::downgrade(world),
    ));
    let _ = skeleton.finalize_spawn(world, difficulty, EntitySpawnReason::Triggered, None);
    skeleton.set_invulnerable_time(TRAP_INVULNERABLE_TICKS);
    skeleton.set_persistence_required();
    if skeleton.equipment_in_slot(EquipmentSlot::Head).is_empty() {
        skeleton.living_base().equipment().lock().set(
            EquipmentSlot::Head,
            ItemStack::new(&vanilla_items::IRON_HELMET),
        );
    }
    enchant(skeleton.as_ref(), EquipmentSlot::MainHand, difficulty);
    enchant(skeleton.as_ref(), EquipmentSlot::Head, difficulty);
    skeleton
}

/// Vanilla `SkeletonTrapGoal.enchant`: replaces the slot's enchantments with a roll from
/// `mob_spawn_equipment`.
fn enchant(skeleton: &SkeletonEntity, slot: EquipmentSlot, difficulty: DifficultyInstance) {
    let mut stack = skeleton.equipment_in_slot(slot);
    if stack.is_empty() {
        return;
    }
    stack.set(ENCHANTMENTS, ItemEnchantments::empty());
    enchantment_helper::enchant_item_from_provider(
        &mut stack,
        &vanilla_enchantment_providers::MOB_SPAWN_EQUIPMENT,
        difficulty,
        &mut runtime_random(),
    );
    skeleton.living_base().equipment().lock().set(slot, stack);
}
