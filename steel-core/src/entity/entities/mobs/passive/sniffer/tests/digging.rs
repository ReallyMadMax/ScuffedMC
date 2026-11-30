//! Scenting out dig spots, digging them up and remembering them.

use std::io::Cursor;
use std::sync::{Arc, Weak};

use glam::DVec3;
use simdnbt::borrow::read_compound;
use simdnbt::owned::NbtCompound;
use steel_registry::blocks::BlockRef;
use steel_registry::entity_data::SnifferState;
use steel_registry::{vanilla_blocks, vanilla_entities, vanilla_items};
use steel_utils::{BlockPos, Downcast as _, GlobalPos, Identifier};

use super::{
    FIELD_MAX, FIELD_MIN, FLOOR_Y, entities_of_type, field, fill_floor, on_floor, set,
    spawn_sniffer, tick_until,
};
use crate::entity::ai::brain::memory::{self, GlobalPosList};
use crate::entity::ai::path::PathType;
use crate::entity::entities::{ItemEntity, SnifferEntity};
use crate::entity::{AgeableMob, Entity, LivingEntity, Mob, PathfinderMob};
use crate::test_support::TestWorld;

/// A sniffer at the field's center faces south, so its head is over this block.
const HEAD_GROUND: BlockPos = BlockPos::new(8, FLOOR_Y, 10);
/// Ticks within which a lone sniffer sniffs out a spot and digs it up.
const DIG_CYCLE_TICKS: usize = 8000;
const DIG_POSITION_ATTEMPTS: usize = 20;

fn center_sniffer(key: &'static str, floor: BlockRef) -> (TestWorld, Arc<SnifferEntity>) {
    let fixture = field(key, floor);
    let sniffer = spawn_sniffer(&fixture.world, on_floor(8.5, 8.5));
    (fixture, sniffer)
}

#[test]
fn digging_needs_diggable_ground_in_front_of_the_head() {
    let (fixture, sniffer) = center_sniffer("sniffer_can_dig", &vanilla_blocks::GRASS_BLOCK);
    assert!(sniffer.can_dig(), "grass is diggable");

    set(&fixture.world, HEAD_GROUND, &vanilla_blocks::STONE);
    assert!(!sniffer.can_dig(), "stone is not");

    set(&fixture.world, HEAD_GROUND, &vanilla_blocks::MOSS_BLOCK);
    assert!(sniffer.can_dig());
    sniffer.set_baby(true);
    assert!(!sniffer.can_dig(), "babies never dig");
}

#[test]
fn explored_ground_is_never_dug_again() {
    let (_fixture, sniffer) = center_sniffer("sniffer_explored", &vanilla_blocks::GRASS_BLOCK);
    sniffer.store_explored_position(HEAD_GROUND);
    assert!(!sniffer.can_dig(), "the spot was dug before");

    let elsewhere = GlobalPos::new(Identifier::vanilla("the_nether".to_owned()), HEAD_GROUND);
    sniffer.living_base().brain().set_memory(
        &memory::SNIFFER_EXPLORED_POSITIONS,
        GlobalPosList::new(vec![elsewhere]),
    );
    assert!(
        sniffer.can_dig(),
        "explored positions belong to their dimension"
    );
}

#[test]
fn scenting_out_a_dig_spot_skips_explored_and_undiggable_ground() {
    let (fixture, sniffer) = center_sniffer("sniffer_dig_position", &vanilla_blocks::GRASS_BLOCK);
    let world = &fixture.world;

    let found: Vec<BlockPos> = (0..DIG_POSITION_ATTEMPTS)
        .filter_map(|_| sniffer.calculate_dig_position())
        .collect();
    assert!(!found.is_empty(), "an open grass field has dig spots");
    for pos in &found {
        assert_eq!(pos.y(), FLOOR_Y, "{pos:?} is the ground itself");
    }

    let everywhere = (FIELD_MIN..=FIELD_MAX)
        .flat_map(|x| (FIELD_MIN..=FIELD_MAX).map(move |z| BlockPos::new(x, FLOOR_Y, z)))
        .map(|pos| GlobalPos::new(world.key.clone(), pos))
        .collect();
    sniffer.living_base().brain().set_memory(
        &memory::SNIFFER_EXPLORED_POSITIONS,
        GlobalPosList::new(everywhere),
    );
    assert!(
        (0..DIG_POSITION_ATTEMPTS).all(|_| sniffer.calculate_dig_position().is_none()),
        "every spot is explored"
    );

    sniffer
        .living_base()
        .brain()
        .erase_memory(&memory::SNIFFER_EXPLORED_POSITIONS);
    fill_floor(world, &vanilla_blocks::STONE);
    assert!(
        (0..DIG_POSITION_ATTEMPTS).all(|_| sniffer.calculate_dig_position().is_none()),
        "stone is never diggable"
    );
}

#[test]
fn only_the_newest_twenty_one_explored_positions_are_kept() {
    const STORED: i32 = 25;
    const KEPT: usize = 21;
    let (fixture, sniffer) = center_sniffer("sniffer_explored_cap", &vanilla_blocks::GRASS_BLOCK);
    for x in 0..STORED {
        sniffer.store_explored_position(BlockPos::new(x, FLOOR_Y, 0));
    }

    let explored = sniffer.explored_positions();
    assert_eq!(explored.len(), KEPT, "vanilla keeps 20 and adds the newest");
    assert_eq!(
        explored[0],
        GlobalPos::new(
            fixture.world.key.clone(),
            BlockPos::new(STORED - 1, FLOOR_Y, 0)
        ),
        "newest first"
    );
    assert_eq!(
        explored[KEPT - 1].pos,
        BlockPos::new(STORED - KEPT as i32, FLOOR_Y, 0)
    );
}

#[test]
fn a_sniffer_sniffs_searches_digs_up_a_seed_rises_and_feels_happy() {
    let (fixture, sniffer) = center_sniffer("sniffer_dig_cycle", &vanilla_blocks::GRASS_BLOCK);
    let world = &fixture.world;
    let mut states = vec![sniffer.state()];
    let mut seed_dropped_while = None;
    let finished = tick_until(world, &[&sniffer], DIG_CYCLE_TICKS, || {
        let state = sniffer.state();
        if states.last() != Some(&state) {
            states.push(state);
        }
        if seed_dropped_while.is_none()
            && !entities_of_type(world, &vanilla_entities::ITEM).is_empty()
        {
            seed_dropped_while = Some(state);
        }
        sniffer
            .living_base()
            .brain()
            .has_memory_value(&memory::SNIFF_COOLDOWN)
            && state == SnifferState::Idling
            && !sniffer.explored_positions().is_empty()
    });
    assert!(finished, "the dig cycle completes: {states:?}");

    let dig_cycle = [
        SnifferState::Sniffing,
        SnifferState::Idling,
        SnifferState::Searching,
        SnifferState::Digging,
        SnifferState::Rising,
        SnifferState::Idling,
    ];
    let cycle_start = states
        .windows(dig_cycle.len())
        .position(|window| window == dig_cycle);
    assert!(cycle_start.is_some(), "states ran {states:?}");
    assert_eq!(seed_dropped_while, Some(SnifferState::Digging));

    let items = entities_of_type(world, &vanilla_entities::ITEM);
    assert_eq!(items.len(), 1, "one roll of the dig table");
    let item = items[0]
        .as_ref()
        .downcast_ref::<ItemEntity>()
        .expect("an item entity");
    let seed = item.get_item();
    assert!(
        seed.is(&vanilla_items::TORCHFLOWER_SEEDS) || seed.is(&vanilla_items::PITCHER_POD),
        "{seed:?} comes from gameplay/sniffer_digging"
    );
    let drop_position = item.position();
    assert_eq!(
        drop_position.x.fract(),
        0.0,
        "drops at the head block's corner"
    );
    assert_eq!(
        drop_position.z.fract(),
        0.0,
        "drops at the head block's corner"
    );
    assert!(item.has_pickup_delay());

    let explored = sniffer.explored_positions();
    assert_eq!(explored.len(), 1);
    assert_eq!(explored[0].pos.y(), FLOOR_Y, "the ground it stood on");
}

#[test]
fn the_digging_box_is_lower_and_scales_with_age() {
    let (_fixture, sniffer) = center_sniffer("sniffer_digging_box", &vanilla_blocks::GRASS_BLOCK);
    let standing = sniffer.base().dimensions();

    sniffer.transition_to(SnifferState::Digging);
    let digging = sniffer.base().dimensions();
    assert!((digging.height - (standing.height - 0.4)).abs() < 1e-6);
    assert!((digging.eye_height - 0.81).abs() < 1e-6);
    assert_eq!(digging.width, standing.width);

    sniffer.set_baby(true);
    assert!((sniffer.base().dimensions().height - digging.height / 2.0).abs() < 1e-6);

    sniffer.transition_to(SnifferState::Idling);
    assert!((sniffer.base().dimensions().height - standing.height / 2.0).abs() < 1e-6);
}

#[test]
fn explored_positions_and_the_sniff_cooldown_round_trip_through_nbt() {
    const COOLDOWN_LEFT: i64 = 1234;
    let (fixture, sniffer) = center_sniffer("sniffer_nbt", &vanilla_blocks::GRASS_BLOCK);
    sniffer.store_explored_position(HEAD_GROUND);
    sniffer.store_explored_position(HEAD_GROUND.above());
    let brain = sniffer.living_base().brain();
    brain.set_memory_with_expiry(&memory::SNIFF_COOLDOWN, (), COOLDOWN_LEFT);
    sniffer.set_baby(true);

    let mut nbt = NbtCompound::new();
    sniffer.save_additional(&mut nbt);
    sniffer.save_persistent_living_data(&mut nbt);
    let mut bytes = Vec::new();
    nbt.write(&mut bytes);
    let borrowed = read_compound(&mut Cursor::new(&bytes))
        .unwrap_or_else(|error| panic!("saved sniffer should parse: {error}"));
    let loaded = SnifferEntity::new(&vanilla_entities::SNIFFER, 2, DVec3::ZERO, Weak::new());
    loaded.load_persistent_living_data((&borrowed).into());
    loaded.load_additional((&borrowed).into());

    assert_eq!(loaded.explored_positions(), sniffer.explored_positions());
    assert_eq!(loaded.explored_positions()[0].dimension, fixture.world.key);
    assert_eq!(
        loaded
            .living_base()
            .brain()
            .time_until_expiry(&memory::SNIFF_COOLDOWN),
        Some(COOLDOWN_LEFT)
    );
    assert_eq!(
        AgeableMob::get_age(&loaded),
        AgeableMob::get_age(sniffer.as_ref())
    );
    assert!(AgeableMob::is_baby(&loaded));
}

#[test]
fn sniffers_only_path_through_water_while_in_water_or_burning() {
    const MOAT_MIN_X: i32 = 10;
    const MOAT_MAX_X: i32 = 13;
    let (fixture, sniffer) = center_sniffer("sniffer_water_malus", &vanilla_blocks::GRASS_BLOCK);
    let world = &fixture.world;
    for x in MOAT_MIN_X..=MOAT_MAX_X {
        for z in FIELD_MIN..=FIELD_MAX {
            set(world, BlockPos::new(x, FLOOR_Y, z), &vanilla_blocks::WATER);
        }
    }
    let across = BlockPos::new(MOAT_MAX_X + 3, FLOOR_Y + 1, 8);
    let reaches = |sniffer: &SnifferEntity| {
        sniffer.mob_base().navigation().lock().stop();
        sniffer
            .create_path_to(across, 1)
            .is_some_and(|path| path.can_reach())
    };

    assert!(!reaches(&sniffer), "dry sniffers avoid water");
    sniffer.set_remaining_fire_ticks(100);
    assert!(reaches(&sniffer), "a burning sniffer heads through water");
    assert_eq!(
        sniffer.get_pathfinding_malus(PathType::Water),
        -1.0,
        "the malus is restored once pathfinding is done"
    );
}
