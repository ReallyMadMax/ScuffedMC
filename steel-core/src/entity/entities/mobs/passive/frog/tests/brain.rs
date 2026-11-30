//! The frog's brain: breeding and laying spawn, the tongue attack, croaking and
//! long jumps.

use std::sync::Arc;

use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::entity_data::EntityPose;
use steel_registry::fluid::FluidStateExt as _;
use steel_registry::item_stack::ItemStack;
use steel_registry::{vanilla_blocks, vanilla_entities, vanilla_items};
use steel_utils::BlockPos;
use steel_utils::types::InteractionHand;

use super::{FLOOR_Y, POOL_EDGE_X, TestPrey, meadow, on_floor, pen, spawn_frog, tick_until};
use crate::behavior::InteractionResult;
use crate::entity::ai::brain::memory;
use crate::entity::entities::FrogEntity;
use crate::entity::{Animal, Entity, LivingEntity, Mob, next_entity_id};
use crate::player::{Player, ResetReason};
use crate::test_support::TestPlayerBuilder;
use crate::world::World;

/// Ticks within which a frog pair finds each other and breeds.
const BREEDING_TICKS: usize = 600;
/// Ticks within which a pregnant frog on the shore lays its spawn.
const LAYING_TICKS: usize = 1200;
const TONGUE_TICKS: usize = 600;
/// Walls frogs cannot long-jump over.
const PEN_HEIGHT: i32 = 3;
/// Walls whose tops frogs can long-jump onto.
const LEDGE_HEIGHT: i32 = 2;
/// Longer than the eating animation that follows the catch.
const TONGUE_ANIMATION_TICKS: usize = 20;
const CROAK_TICKS: usize = 1200;
const LONG_JUMP_TICKS: usize = 1200;

fn feeder(world: &Arc<World>) -> Arc<Player> {
    let player = TestPlayerBuilder::new(Arc::clone(world), "Feeder", next_entity_id()).build();
    player.set_client_loaded(true);
    assert!(player.try_set_position(on_floor(15.5, 15.5)).is_ok());
    assert!(world.add_player(Arc::clone(&player), ResetReason::InitialJoin));
    player.inventory.lock().set_item_in_hand(
        InteractionHand::MainHand,
        ItemStack::with_count(&vanilla_items::SLIME_BALL, 64),
    );
    player
}

fn frogspawn_positions(world: &World) -> Vec<BlockPos> {
    (0..16)
        .flat_map(|x| (0..16).map(move |z| BlockPos::new(x, FLOOR_Y + 1, z)))
        .filter(|pos| world.get_block_state(*pos).get_block() == &vanilla_blocks::FROGSPAWN)
        .collect()
}

fn is_pregnant(frog: &FrogEntity) -> bool {
    frog.living_base()
        .brain()
        .has_memory_value(&memory::IS_PREGNANT)
}

#[test]
fn bred_frogs_get_pregnant_and_lay_frogspawn_on_water_near_land() {
    let fixture = meadow("frog_breeding");
    let world = &fixture.world;
    // A pen with one strip of the pool along its west side.
    pen(world, POOL_EDGE_X - 2..=POOL_EDGE_X + 4, 5..=11, PEN_HEIGHT);
    let player = feeder(world);
    let shore_x = f64::from(POOL_EDGE_X) + 0.5;
    let first = spawn_frog(world, on_floor(shore_x, 7.5));
    let second = spawn_frog(world, on_floor(shore_x + 1.0, 8.5));
    for frog in [&first, &second] {
        assert_eq!(
            frog.mob_interact(&player, InteractionHand::MainHand),
            InteractionResult::SuccessServer,
            "slime balls make frogs fall in love"
        );
        assert!(frog.is_in_love());
    }

    assert!(
        tick_until(world, &[&first, &second], BREEDING_TICKS, || {
            is_pregnant(&first) || is_pregnant(&second)
        }),
        "the pair breeds"
    );
    assert!(
        !(is_pregnant(&first) && is_pregnant(&second)),
        "only the frog that started breeding gets pregnant"
    );
    let mother = if is_pregnant(&first) { &first } else { &second };
    assert!(!first.is_in_love() && !second.is_in_love());

    assert!(
        tick_until(world, &[&first, &second], LAYING_TICKS, || {
            !frogspawn_positions(world).is_empty()
        }),
        "the mother lays spawn"
    );
    assert!(!is_pregnant(mother));
    for pos in frogspawn_positions(world) {
        assert!(pos.x() < POOL_EDGE_X, "{pos:?} must be over the pool");
        assert!(
            world
                .get_block_state(pos.below())
                .get_fluid_state()
                .is_water(),
            "{pos:?} floats on water"
        );
    }
}

#[test]
fn the_tongue_eats_nearby_frog_food() {
    let fixture = meadow("frog_tongue");
    let world = &fixture.world;
    pen(world, 8..=12, 6..=10, PEN_HEIGHT);
    let frog = spawn_frog(world, on_floor(9.5, 8.5));
    let slime = TestPrey::spawn(world, &vanilla_entities::SLIME, on_floor(11.0, 8.5));

    assert!(
        tick_until(world, &[&frog], TONGUE_TICKS, || slime.is_removed()),
        "the frog catches the slime"
    );
    assert!(slime.is_dead_or_dying(), "eaten prey is killed");
    assert!(
        tick_until(world, &[&frog], TONGUE_ANIMATION_TICKS, || {
            frog.pose() == EntityPose::Standing
        }),
        "the tongue retracts once the catch is eaten"
    );
    assert_eq!(frog.tongue_target().map(|target| target.id()), None);
}

#[test]
fn the_tongue_ignores_mobs_frogs_do_not_eat() {
    let fixture = meadow("frog_tongue_ignores");
    let world = &fixture.world;
    pen(world, 8..=12, 6..=10, PEN_HEIGHT);
    let frog = spawn_frog(world, on_floor(9.5, 8.5));
    let zombie = TestPrey::spawn(world, &vanilla_entities::ZOMBIE, on_floor(11.0, 8.5));

    assert!(!tick_until(world, &[&frog], TONGUE_TICKS, || {
        frog.living_base()
            .brain()
            .has_memory_value(&memory::ATTACK_TARGET)
    }));
    assert!(!zombie.is_dead_or_dying());
}

#[test]
fn idle_frogs_croak() {
    let fixture = meadow("frog_croak");
    let world = &fixture.world;
    let frog = spawn_frog(world, on_floor(10.5, 8.5));

    assert!(tick_until(world, &[&frog], CROAK_TICKS, || {
        frog.pose() == EntityPose::Croaking
    }));
}

#[test]
fn frogs_long_jump_onto_ledges_they_cannot_walk_up() {
    let fixture = meadow("frog_long_jump");
    let world = &fixture.world;
    // The pen keeps the frog within jumping range of its wall tops.
    pen(world, 8..=12, 6..=10, LEDGE_HEIGHT);
    let frog = spawn_frog(world, on_floor(10.5, 8.5));
    frog.living_base()
        .brain()
        .erase_memory(&memory::LONG_JUMP_COOLDOWN_TICKS);

    assert!(tick_until(world, &[&frog], LONG_JUMP_TICKS, || {
        frog.pose() == EntityPose::LongJumping
    }));
}
