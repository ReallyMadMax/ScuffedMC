//! The cat's goals: sitting on blocks, lying on beds and on its sleeping owner, the morning
//! gift, shyness, tempting and hunting.

use std::sync::Arc;

use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::{BedPart, BlockStateProperties};
use steel_registry::{vanilla_biomes, vanilla_blocks, vanilla_entities, vanilla_items};
use steel_utils::types::UpdateFlags;
use steel_utils::{BlockPos, Direction};

use super::super::goals::CatRelaxOnOwnerGoal;
use super::{
    FLOOR_Y, cat, hold, meadow, on_floor, set, shared, spawn_player, tamed_cat, tick_until,
};
use crate::entity::ai::goal::{CatSitOnBlockGoal, Goal as _};
use crate::entity::entities::{RabbitEntity, TurtleEntity};
use crate::entity::{Entity, LivingEntity, Mob, TamableAnimal, next_entity_id};
use crate::test_support::{dropped_items, legacy_random};
use crate::world::World;

const SIT_TICKS: usize = 2000;
const TARGET_TICKS: usize = 400;
const FLEE_TICKS: usize = 600;
const TEMPT_TICKS: usize = 200;
/// A goal that should not run gets this many ticks to prove it.
const QUIET_TICKS: usize = 200;

/// A red bed whose foot is at `foot`, its head one block north.
fn place_bed(world: &Arc<World>, foot: BlockPos) {
    let foot_state = vanilla_blocks::RED_BED
        .default_state()
        .set_value(&BlockStateProperties::HORIZONTAL_FACING, Direction::North)
        .set_value(&BlockStateProperties::BED_PART, BedPart::Foot);
    let head_state = foot_state.set_value(&BlockStateProperties::BED_PART, BedPart::Head);
    assert!(world.set_block(foot, foot_state, UpdateFlags::UPDATE_ALL));
    assert!(world.set_block(foot.north(), head_state, UpdateFlags::UPDATE_ALL));
}

fn targets(mob: &dyn Mob, target: &dyn Entity) -> bool {
    mob.target()
        .is_some_and(|current| current.id() == target.id())
}

#[test]
fn cats_sit_on_closed_chests_lit_furnaces_and_bed_feet_with_room_above() {
    let fixture = meadow("cat_sit_targets", &vanilla_biomes::PLAINS);
    let world = &fixture.world;
    let above = |x: i32| BlockPos::new(x, FLOOR_Y + 1, 0);
    set(world, above(0), &vanilla_blocks::CHEST);
    set(world, above(2), &vanilla_blocks::FURNACE);
    let lit = vanilla_blocks::FURNACE
        .default_state()
        .set_value(&BlockStateProperties::LIT, true);
    assert!(world.set_block(above(4), lit, UpdateFlags::UPDATE_ALL));
    place_bed(world, above(6));
    set(world, above(8), &vanilla_blocks::CRAFTING_TABLE);
    set(world, above(10), &vanilla_blocks::CHEST);
    set(
        world,
        BlockPos::new(10, FLOOR_Y + 2, 0),
        &vanilla_blocks::STONE,
    );

    assert!(
        CatSitOnBlockGoal::is_valid_target(world, above(0)),
        "a closed chest"
    );
    assert!(
        !CatSitOnBlockGoal::is_valid_target(world, above(2)),
        "a cold furnace"
    );
    assert!(
        CatSitOnBlockGoal::is_valid_target(world, above(4)),
        "a lit furnace"
    );
    assert!(
        CatSitOnBlockGoal::is_valid_target(world, above(6)),
        "a bed's foot"
    );
    assert!(
        !CatSitOnBlockGoal::is_valid_target(world, above(6).north()),
        "a bed's head"
    );
    assert!(!CatSitOnBlockGoal::is_valid_target(world, above(8)));
    assert!(
        !CatSitOnBlockGoal::is_valid_target(world, above(10)),
        "no room above"
    );
}

#[test]
fn a_tame_cat_settles_on_a_chest() {
    let fixture = meadow("cat_sits_on_chest", &vanilla_biomes::PLAINS);
    let world = &fixture.world;
    let owner = spawn_player(world, "Owner", on_floor(-4, 0));
    let chest = BlockPos::new(3, FLOOR_Y + 1, 0);
    set(world, chest, &vanilla_blocks::CHEST);
    let cat = tamed_cat(world, on_floor(0, 0), &owner);

    assert!(
        tick_until(world, &[shared(&cat)], SIT_TICKS, || {
            cat.is_in_sitting_pose() && cat.block_position() == chest.above()
        }),
        "the cat sat on the chest, ending at {}",
        cat.position()
    );
}

/// Vanilla `CatLieOnBlockGoal` searches from two blocks below the cat's feet in the order
/// `-2, 3, -3, 4, ...`, which skips beds level with the cat; this bed stands two blocks
/// up, on a staircase.
#[test]
fn a_tame_cat_lies_down_on_a_raised_bed() {
    let fixture = meadow("cat_lies_on_bed", &vanilla_biomes::PLAINS);
    let world = &fixture.world;
    let owner = spawn_player(world, "Owner", on_floor(-4, 0));
    // Steps up to a bed two blocks above the floor, its foot towards the steps.
    set(
        world,
        BlockPos::new(2, FLOOR_Y + 1, 0),
        &vanilla_blocks::STONE,
    );
    for z in [-1, 0] {
        for x in [3, 4] {
            for y in 1..=2 {
                set(
                    world,
                    BlockPos::new(x, FLOOR_Y + y, z),
                    &vanilla_blocks::STONE,
                );
            }
        }
    }
    place_bed(world, BlockPos::new(4, FLOOR_Y + 3, 0));
    let cat = tamed_cat(world, on_floor(0, 0), &owner);

    assert!(
        tick_until(world, &[shared(&cat)], SIT_TICKS, || cat.is_lying()),
        "the cat lay on the bed, ending at {}",
        cat.position()
    );
}

#[test]
fn a_tame_cat_curls_up_on_its_sleeping_owner() {
    let fixture = meadow("cat_relaxes_on_owner", &vanilla_biomes::PLAINS);
    let world = &fixture.world;
    let foot = BlockPos::new(0, FLOOR_Y + 1, 0);
    place_bed(world, foot);
    let owner = spawn_player(world, "Owner", on_floor(0, 0));
    assert!(owner.start_sleeping(foot).is_ok());
    assert!(owner.is_sleeping());
    let cat = tamed_cat(world, on_floor(4, 4), &owner);

    assert!(
        tick_until(world, &[shared(&cat)], SIT_TICKS, || {
            cat.is_lying() || cat.is_relax_state_one()
        }),
        "the cat came to bed, ending at {}",
        cat.position()
    );
}

#[test]
fn a_morning_gift_lands_beside_the_cat() {
    let fixture = meadow("cat_morning_gift", &vanilla_biomes::PLAINS);
    let world = &fixture.world;
    let owner = spawn_player(world, "Owner", on_floor(-6, -6));
    let cat = tamed_cat(world, on_floor(0, 0), &owner);

    cat.give_morning_gift(&mut legacy_random(0));

    let gifts = dropped_items(world, cat.position());
    assert!(!gifts.is_empty(), "the gift dropped");
    for gift in gifts {
        assert!(gift.position().distance(cat.position()) < 2.0);
    }
    assert!(cat.position().distance(on_floor(0, 0)) < 8.0);
}

#[test]
fn a_stray_cat_flees_players() {
    let fixture = meadow("cat_flees", &vanilla_biomes::PLAINS);
    let world = &fixture.world;
    let player = spawn_player(world, "Explorer", on_floor(0, 0));
    let stray = cat(world, on_floor(3, 0));

    assert!(
        tick_until(world, &[shared(&stray)], FLEE_TICKS, || {
            stray.position().distance(player.position()) > 8.0
        }),
        "the stray fled, ending at {}",
        stray.position()
    );
}

#[test]
fn raw_fish_tempts_a_stray() {
    let fixture = meadow("cat_tempted", &vanilla_biomes::PLAINS);
    let world = &fixture.world;
    let player = spawn_player(world, "Feeder", on_floor(0, 0));
    let stray = cat(world, on_floor(3, 0));
    hold(&player, &vanilla_items::COD, 1);

    assert!(tick_until(world, &[shared(&stray)], TEMPT_TICKS, || {
        stray.is_tempted()
    }));
}

fn rabbit(world: &Arc<World>, x: i32, z: i32) -> Arc<RabbitEntity> {
    let rabbit = Arc::new(RabbitEntity::new(
        &vanilla_entities::RABBIT,
        next_entity_id(),
        on_floor(x, z),
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<RabbitEntity>::clone(&rabbit))
        .expect("the rabbit attaches to the loaded chunk");
    rabbit
}

#[test]
fn a_stray_hunts_rabbits_and_baby_turtles_but_a_pet_does_not() {
    let fixture = meadow("cat_hunts", &vanilla_biomes::PLAINS);
    let world = &fixture.world;
    let owner = spawn_player(world, "Owner", on_floor(-40, -40));
    let rabbit_hunter = cat(world, on_floor(0, 0));
    let rabbit_prey = rabbit(world, 4, 2);
    let turtle_hunter = cat(world, on_floor(0, -30));
    let turtle = Arc::new(TurtleEntity::new(
        &vanilla_entities::TURTLE,
        next_entity_id(),
        on_floor(4, -28),
        Arc::downgrade(world),
    ));
    turtle.set_baby(true);
    world
        .try_add_entity(Arc::<TurtleEntity>::clone(&turtle))
        .expect("the turtle attaches to the loaded chunk");
    let pet = tamed_cat(world, on_floor(0, 30), &owner);
    pet.set_ordered_to_sit(true);
    let _pets_rabbit = rabbit(world, 3, 32);

    assert!(tick_until(
        world,
        &[shared(&rabbit_hunter)],
        TARGET_TICKS,
        || { targets(rabbit_hunter.as_ref(), rabbit_prey.as_ref()) }
    ));
    assert!(tick_until(
        world,
        &[shared(&turtle_hunter)],
        TARGET_TICKS,
        || { targets(turtle_hunter.as_ref(), turtle.as_ref()) }
    ));
    assert!(!tick_until(world, &[shared(&pet)], QUIET_TICKS, || {
        pet.target().is_some()
    }));
}

#[test]
fn a_tame_cat_leaves_its_owner_be_while_awake() {
    let fixture = meadow("cat_owner_awake", &vanilla_biomes::PLAINS);
    let world = &fixture.world;
    let foot = BlockPos::new(0, FLOOR_Y + 1, 0);
    place_bed(world, foot);
    let owner = spawn_player(world, "Owner", on_floor(0, 0));
    let cat = tamed_cat(world, on_floor(2, 2), &owner);
    let mut relax = CatRelaxOnOwnerGoal::new();

    assert!(!relax.can_use(cat.as_ref()), "the owner is awake");
    assert!(owner.start_sleeping(foot).is_ok());
    assert!(relax.can_use(cat.as_ref()));
}
