//! Skeleton horses (the lightning trap) and zombie horses.

use std::sync::Arc;

use glam::DVec3;

use simdnbt::owned::NbtCompound;
use steel_registry::item_stack::ItemStack;
use steel_registry::{vanilla_blocks, vanilla_entities, vanilla_items};
use steel_utils::types::UpdateFlags;
use steel_utils::{BlockPos, Downcast as _};

use super::super::{SkeletonHorseEntity, ZombieHorseEntity};
use super::{
    FIELD_MAX, FIELD_MIN, FLOOR_Y, field, held, hold, interact, on_floor, reload, save, shared,
    spawn, spawn_player, tame, tick,
};
use crate::behavior::InteractionResult;
use crate::entity::entities::LightningBoltEntity;
use crate::entity::leash::Leashable as _;
use crate::entity::{AbstractHorse, AgeableMob, Animal, Entity, LivingEntity, Mob, SharedEntity};
use crate::inventory::equipment::EquipmentSlot;
use crate::world::World;

/// Vanilla `SkeletonTrapGoal.canUse`: a player this close springs the trap.
const TRAP_RANGE: f64 = 10.0;
/// Vanilla `TRAP_MAX_LIFE`: ticks an unsprung trap waits before vanishing.
const TRAP_MAX_LIFE: i32 = 18_000;

fn bolts(world: &World) -> Vec<SharedEntity> {
    world.get_entities_in_aabb_matching(
        &steel_utils::WorldAabb::new(-32.0, -64.0, -32.0, 48.0, 320.0, 48.0),
        |entity| entity.entity_type() == &vanilla_entities::LIGHTNING_BOLT,
    )
}

#[test]
fn a_trap_horse_springs_when_a_player_comes_within_ten_blocks() {
    let fixture = field("skeleton_trap_spring");
    let world = &fixture.world;
    // A grazing horse skips its AI (vanilla `isImmobile`), so bare dirt keeps it alert.
    for x in FIELD_MIN..=FIELD_MAX {
        for z in FIELD_MIN..=FIELD_MAX {
            assert!(world.set_block(
                BlockPos::new(x, FLOOR_Y, z),
                vanilla_blocks::DIRT.default_state(),
                UpdateFlags::UPDATE_CLIENTS
            ));
        }
    }
    let horse = spawn(
        world,
        SkeletonHorseEntity::new,
        &vanilla_entities::SKELETON_HORSE,
        on_floor(0, 0),
    );
    horse.set_trap(true);
    horse.set_age(-100);
    let mobs = [shared(&horse)];
    let (player, _) = spawn_player(world, "Wanderer", on_floor(0, 12));
    // The horse wanders, so the player keeps its distance from where it stands.
    let keep_at = |distance: f64| {
        assert!(
            player
                .try_set_position(horse.position() + DVec3::new(0.0, 0.0, distance))
                .is_ok()
        );
    };

    for _ in 0..40 {
        keep_at(TRAP_RANGE + 0.5);
        tick(world, &mobs);
    }
    assert!(
        horse.is_trap(),
        "a player just past ten blocks springs nothing"
    );

    let sprung = (0..40).any(|_| {
        keep_at(TRAP_RANGE - 0.5);
        tick(world, &mobs);
        !horse.is_trap()
    });
    assert!(sprung, "the trap springs");
    assert!(horse.is_tamed());
    assert_eq!(horse.get_age(), 0);
    let bolts = bolts(world);
    assert_eq!(bolts.len(), 1, "a visual bolt marks the spring");
    let bolt = bolts[0]
        .downcast_ref::<LightningBoltEntity>()
        .expect("the bolt is a lightning bolt");
    assert!(bolt.is_visual_only());
    assert!(
        bolt.position().distance(horse.position()) < 0.5,
        "the bolt strikes where the horse stood, which may have walked on since"
    );

    let skeletons = world.get_entities_in_aabb_matching(
        &steel_utils::WorldAabb::new(-32.0, -64.0, -32.0, 48.0, 320.0, 48.0),
        |entity| entity.entity_type() == &vanilla_entities::SKELETON,
    );
    assert_eq!(
        skeletons.len(),
        4,
        "a rider for the trap horse and three more"
    );
    assert!(
        horse
            .passengers()
            .iter()
            .any(|passenger| passenger.entity_type() == &vanilla_entities::SKELETON),
        "the trap horse carries a skeleton"
    );
    for skeleton in &skeletons {
        let vehicle = skeleton.vehicle().expect("every trap skeleton rides");
        assert_eq!(vehicle.entity_type(), &vanilla_entities::SKELETON_HORSE);
        let rider = skeleton.as_mob().expect("skeletons are mobs");
        assert!(rider.is_persistence_required());
        assert!(!rider.equipment_in_slot(EquipmentSlot::Head).is_empty());
        assert!(
            rider
                .equipment_in_slot(EquipmentSlot::MainHand)
                .is(&vanilla_items::BOW)
        );
    }
}

#[test]
fn an_unsprung_trap_vanishes_unless_kept() {
    let fixture = field("skeleton_trap_expiry");
    let world = &fixture.world;
    let mut nbt = NbtCompound::new();
    nbt.insert("SkeletonTrap", 1_i8);
    nbt.insert("SkeletonTrapTime", TRAP_MAX_LIFE - 1);
    let loaded_trap = |x| {
        let horse = Arc::new(reload(
            world,
            SkeletonHorseEntity::new,
            &vanilla_entities::SKELETON_HORSE,
            &nbt,
        ));
        assert!(horse.try_set_position(on_floor(x, 0)).is_ok());
        world
            .try_add_entity(Arc::<SkeletonHorseEntity>::clone(&horse))
            .expect("the horse attaches");
        horse
    };
    let horse = loaded_trap(0);
    let kept = loaded_trap(4);
    assert!(horse.is_trap() && kept.is_trap());
    kept.set_persistence_required();

    tick(world, &[shared(&horse), shared(&kept)]);
    assert!(!horse.is_removed(), "the trap lasts its full life");
    tick(world, &[shared(&horse), shared(&kept)]);
    assert!(horse.is_removed());
    assert!(!kept.is_removed(), "a persistent trap stays");

    let saved = save(kept.as_ref());
    assert_eq!(saved.byte("SkeletonTrap"), Some(1));
    assert_eq!(
        saved.int("SkeletonTrapTime"),
        Some(TRAP_MAX_LIFE - 1),
        "a persistent trap's clock stands still"
    );
}

#[test]
fn skeleton_horses_ride_only_once_tamed_and_never_grow_up() {
    let fixture = field("skeleton_horse_ride");
    let world = &fixture.world;
    let horse = spawn(
        world,
        SkeletonHorseEntity::new,
        &vanilla_entities::SKELETON_HORSE,
        on_floor(0, 0),
    );
    let foal = spawn(
        world,
        SkeletonHorseEntity::new,
        &vanilla_entities::SKELETON_HORSE,
        on_floor(4, 0),
    );
    let (player, _) = spawn_player(world, "Rider", on_floor(0, 2));

    assert_eq!(interact(&player, horse.as_ref()), InteractionResult::Pass);
    assert!(
        !player.is_passenger(),
        "an untamed skeleton horse cannot be mounted"
    );
    tame(horse.as_ref());
    assert!(interact(&player, horse.as_ref()).consumes_action());
    assert!(player.is_passenger());

    foal.set_age(-24_000);
    tick(world, &[shared(&foal)]);
    assert_eq!(foal.get_age(), -24_000, "skeleton foals stay foals");
    assert!(!foal.can_age_up());
}

#[test]
fn zombie_horses_eat_red_mushrooms_never_breed_and_never_grow_up() {
    let fixture = field("zombie_horse_food");
    let world = &fixture.world;
    let horse = spawn(
        world,
        ZombieHorseEntity::new,
        &vanilla_entities::ZOMBIE_HORSE,
        on_floor(0, 0),
    );
    let (player, _) = spawn_player(world, "Keeper", on_floor(0, 2));
    horse.set_health(10.0);

    hold(&player, ItemStack::new(&vanilla_items::WHEAT));
    interact(&player, horse.as_ref());
    assert!(
        held(&player).is(&vanilla_items::WHEAT),
        "wheat is not zombie horse food"
    );
    assert!(horse.is_standing(), "it rears instead");

    hold(&player, ItemStack::new(&vanilla_items::RED_MUSHROOM));
    assert!(interact(&player, horse.as_ref()).consumes_action());
    assert_eq!(horse.get_health(), 13.0);
    assert_eq!(horse.temper(), 3);

    tame(horse.as_ref());
    assert!(!horse.can_fall_in_love(), "zombie horses never breed");
    horse.set_age(-24_000);
    assert!(!horse.can_age_up());
}

#[test]
fn touching_a_zombie_horse_keeps_it_from_despawning() {
    let fixture = field("zombie_horse_persist");
    let world = &fixture.world;
    let horse = spawn(
        world,
        ZombieHorseEntity::new,
        &vanilla_entities::ZOMBIE_HORSE,
        on_floor(0, 0),
    );
    let (player, _) = spawn_player(world, "Keeper", on_floor(0, 2));
    assert!(
        horse.remove_when_far_away(128.0 * 128.0),
        "a zombie horse despawns like a monster"
    );
    assert!(!horse.is_persistence_required());

    hold(&player, ItemStack::new(&vanilla_items::STICK));
    interact(&player, horse.as_ref());

    assert!(horse.is_persistence_required());
    assert!(
        horse.can_be_leashed(),
        "untamed zombie horses without a rider can be leashed"
    );
}

#[test]
fn a_zombie_horse_wears_its_armor_against_the_sun() {
    let fixture = field("zombie_horse_sun");
    let world = &fixture.world;
    let horse = spawn(
        world,
        ZombieHorseEntity::new,
        &vanilla_entities::ZOMBIE_HORSE,
        on_floor(0, 0),
    );
    assert_eq!(horse.sun_protection_slot(), EquipmentSlot::Body);
}
