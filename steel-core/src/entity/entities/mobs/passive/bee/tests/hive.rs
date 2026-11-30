//! Bees entering and leaving their hive (vanilla `BeehiveBlockEntity`).

use std::sync::Arc;

use glam::DVec3;
use simdnbt::owned::NbtTag;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::{BlockStateProperties, Direction};
use steel_registry::data_components::components::BeehiveOccupant;
use steel_registry::data_components::vanilla_components::BEES;
use steel_registry::item_stack::ItemStack;
use steel_registry::{vanilla_blocks, vanilla_items};
use steel_utils::types::UpdateFlags;
use steel_utils::{BlockPos, Downcast as _};

use super::super::BeeEntity;
use super::{
    bees, center, field, honey_level, on_floor, place_hive, set, set_time_of_day, spawn_bee,
    spawn_player, tick_hive, with_hive,
};
use crate::block_entity::BlockEntity;
use crate::block_entity::entities::{BeeReleaseStatus, BeehiveBlockEntity};
use crate::entity::{AgeableMob, Animal, Entity, Mob, RemovalReason};
use crate::world::World;

/// Vanilla `MIN_OCCUPATION_TICKS_NECTAR` and `MIN_OCCUPATION_TICKS_NECTARLESS`.
const MIN_TICKS_NECTAR: i32 = 2400;
const MIN_TICKS_NECTARLESS: i32 = 600;
/// Vanilla `MIN_TICKS_BEFORE_REENTERING_HIVE`.
const STAY_OUT_WHEN_SEDATED: i32 = 400;
const MAX_HONEY: u8 = 5;
/// Vanilla `releaseOccupant` puts a bee this far out of the hive's front, plus half its
/// width, half its height below the hive's center.
const EXIT_OFFSET: f64 = 0.55;
const MIDNIGHT: i64 = 18_000;
/// Ten tries at vanilla's 90% chance leave one failure in ten billion runs.
const FLOWER_HANDOFF_TRIES: usize = 10;
const BABY_AGE: i32 = -24_000;
const TICKS_IN_HIVE: i32 = 1_000;
const IN_LOVE_TIME: i32 = 600;

const HIVE: BlockPos = on_floor(0, 0);

fn hive_state(world: &World) -> steel_utils::BlockStateId {
    world.get_block_state(HIVE)
}

/// Ticks the hive until it holds no bees, returning how many ticks that took.
fn tick_hive_until_empty(world: &Arc<World>, max_ticks: usize) -> Option<usize> {
    (1..=max_ticks).find(|_| {
        tick_hive(world, HIVE);
        with_hive(world, HIVE, BeehiveBlockEntity::is_empty)
    })
}

#[test]
fn a_bee_with_nectar_comes_back_out_after_2400_ticks_and_fills_the_hive() {
    let fixture = field("bee_hive_honey");
    let world = &fixture.world;
    place_hive(world, HIVE, Direction::South);
    let bee = spawn_bee(world, center(HIVE.south()));
    bee.set_has_nectar(true);
    bee.set_hive_pos(HIVE);

    with_hive(world, HIVE, |hive| hive.add_occupant(&bee));
    assert!(bee.is_removed(), "the bee went inside");
    let occupants = with_hive(world, HIVE, BeehiveBlockEntity::occupants);
    assert_eq!(occupants.len(), 1);
    assert_eq!(occupants[0].min_ticks_in_hive(), MIN_TICKS_NECTAR);
    assert_eq!(occupants[0].ticks_in_hive(), 0);

    let ticks = tick_hive_until_empty(world, MIN_TICKS_NECTAR as usize + 2);
    assert_eq!(
        ticks,
        Some(MIN_TICKS_NECTAR as usize + 2),
        "vanilla releases on the tick after the minimum has passed"
    );
    let level = honey_level(world, HIVE);
    assert!(
        (1..=2).contains(&level),
        "honey rose by one, or by two in a hundred"
    );

    let bees = bees(world);
    assert_eq!(bees.len(), 1);
    let released = bees[0]
        .downcast_ref::<BeeEntity>()
        .unwrap_or_else(|| panic!("a bee came out"));
    assert!(!released.has_nectar(), "the nectar stayed in the hive");
    assert_eq!(released.hive_pos(), Some(HIVE));
    assert!(released.is_no_gravity());
    let width = f64::from(released.base().dimensions().width);
    let height = f64::from(released.base().dimensions().height);
    let expected = DVec3::new(
        0.5,
        f64::from(HIVE.y()) + 0.5 - height / 2.0,
        0.5 + EXIT_OFFSET + width / 2.0,
    );
    assert!(
        released.position().distance(expected) < 1.0e-6,
        "out the front: {:?}",
        released.position()
    );
}

#[test]
fn a_bee_without_nectar_comes_out_after_600_ticks_leaving_the_honey_alone() {
    let fixture = field("bee_hive_nectarless");
    let world = &fixture.world;
    place_hive(world, HIVE, Direction::South);
    let bee = spawn_bee(world, center(HIVE.south()));

    with_hive(world, HIVE, |hive| hive.add_occupant(&bee));
    assert_eq!(
        with_hive(world, HIVE, BeehiveBlockEntity::occupants)[0].min_ticks_in_hive(),
        MIN_TICKS_NECTARLESS
    );
    assert_eq!(
        tick_hive_until_empty(world, MIN_TICKS_NECTAR as usize),
        Some(MIN_TICKS_NECTARLESS as usize + 2)
    );
    assert_eq!(honey_level(world, HIVE), 0);
}

#[test]
fn honey_stops_at_five() {
    let fixture = field("bee_hive_full_of_honey");
    let world = &fixture.world;
    place_hive(world, HIVE, Direction::South);
    let full = hive_state(world).set_value(&BlockStateProperties::LEVEL_HONEY, MAX_HONEY);
    assert!(world.set_block(HIVE, full, UpdateFlags::UPDATE_ALL));
    let bee = spawn_bee(world, center(HIVE.south()));
    bee.set_has_nectar(true);

    with_hive(world, HIVE, |hive| hive.add_occupant(&bee));
    assert!(tick_hive_until_empty(world, MIN_TICKS_NECTAR as usize + 2).is_some());
    assert_eq!(honey_level(world, HIVE), MAX_HONEY);
}

#[test]
fn a_double_honey_delivery_never_overflows_the_hive() {
    assert_eq!(BeehiveBlockEntity::honey_level_increase(0, false), 1);
    assert_eq!(BeehiveBlockEntity::honey_level_increase(0, true), 2);
    assert_eq!(
        BeehiveBlockEntity::honey_level_increase(MAX_HONEY - 1, true),
        1
    );
    assert_eq!(
        BeehiveBlockEntity::honey_level_increase(MAX_HONEY - 2, true),
        2
    );
}

#[test]
fn a_full_hive_turns_a_fourth_bee_away() {
    let fixture = field("bee_hive_full");
    let world = &fixture.world;
    place_hive(world, HIVE, Direction::South);
    let residents: Vec<_> = (0..3)
        .map(|_| spawn_bee(world, center(HIVE.south())))
        .collect();
    for bee in &residents {
        with_hive(world, HIVE, |hive| hive.add_occupant(bee));
    }
    assert!(with_hive(world, HIVE, BeehiveBlockEntity::is_full));

    let latecomer = spawn_bee(world, center(HIVE.south()));
    with_hive(world, HIVE, |hive| hive.add_occupant(&latecomer));
    assert!(!latecomer.is_removed(), "the fourth bee stays outside");
    assert_eq!(
        with_hive(world, HIVE, BeehiveBlockEntity::occupant_count),
        3
    );
}

#[test]
fn bees_stay_inside_at_night_unless_it_is_an_emergency() {
    let fixture = field("bee_hive_night");
    let world = &fixture.world;
    place_hive(world, HIVE, Direction::South);
    let bee = spawn_bee(world, center(HIVE.south()));
    with_hive(world, HIVE, |hive| hive.add_occupant(&bee));
    set_time_of_day(world, MIDNIGHT);

    assert_eq!(
        tick_hive_until_empty(world, 2 * MIN_TICKS_NECTARLESS as usize),
        None
    );

    let state = hive_state(world);
    with_hive(world, HIVE, |hive| {
        hive.empty_all_living_from_hive(None, state, BeeReleaseStatus::Emergency);
    });
    assert!(with_hive(world, HIVE, BeehiveBlockEntity::is_empty));
    assert_eq!(bees(world).len(), 1);
}

#[test]
fn bees_stay_inside_in_full_rain() {
    let fixture = field("bee_hive_rain");
    let world = &fixture.world;
    place_hive(world, HIVE, Direction::South);
    let bee = spawn_bee(world, center(HIVE.south()));
    with_hive(world, HIVE, |hive| hive.add_occupant(&bee));
    world.weather.lock().rain_level = 1.0;

    assert_eq!(
        tick_hive_until_empty(world, 2 * MIN_TICKS_NECTARLESS as usize),
        None
    );

    world.weather.lock().rain_level = 0.0;
    assert!(
        tick_hive_until_empty(world, 2).is_some(),
        "the rain is over"
    );
}

#[test]
fn a_blocked_front_keeps_bees_in_and_emergencies_drop_them_in_the_hive() {
    let fixture = field("bee_hive_blocked");
    let world = &fixture.world;
    place_hive(world, HIVE, Direction::South);
    set(world, HIVE.south(), &vanilla_blocks::STONE);
    let bee = spawn_bee(world, center(HIVE.north()));
    with_hive(world, HIVE, |hive| hive.add_occupant(&bee));

    assert_eq!(
        tick_hive_until_empty(world, 2 * MIN_TICKS_NECTARLESS as usize),
        None
    );

    let state = hive_state(world);
    with_hive(world, HIVE, |hive| {
        hive.empty_all_living_from_hive(None, state, BeeReleaseStatus::Emergency);
    });
    let bees = bees(world);
    assert_eq!(bees.len(), 1);
    let height = f64::from(bees[0].base().dimensions().height);
    let expected = DVec3::new(0.5, f64::from(HIVE.y()) + 0.5 - height / 2.0, 0.5);
    assert!(bees[0].position().distance(expected) < 1.0e-6);
}

#[test]
fn a_bee_brings_its_flower_home_and_the_hive_shares_it() {
    let fixture = field("bee_hive_flower");
    let world = &fixture.world;
    place_hive(world, HIVE, Direction::South);
    let flower = on_floor(5, 5);
    let scout = spawn_bee(world, center(HIVE.south()));
    scout.set_saved_flower_pos(flower);
    with_hive(world, HIVE, |hive| hive.add_occupant(&scout));
    assert_eq!(
        with_hive(world, HIVE, BeehiveBlockEntity::saved_flower_pos),
        Some(flower)
    );

    let state = hive_state(world);
    let mut told = false;
    for _ in 0..FLOWER_HANDOFF_TRIES {
        let newcomer = spawn_bee(world, center(HIVE.south()));
        with_hive(world, HIVE, |hive| {
            hive.empty_all_living_from_hive(None, state, BeeReleaseStatus::Emergency);
            hive.add_occupant(&newcomer);
        });
        with_hive(world, HIVE, |hive| {
            hive.empty_all_living_from_hive(None, state, BeeReleaseStatus::Emergency);
        });
        told |= bees(world).iter().any(|entity| {
            entity.id() != scout.id()
                && entity
                    .downcast_ref::<BeeEntity>()
                    .is_some_and(|bee| bee.saved_flower_pos() == Some(flower))
        });
    }
    assert!(told, "a bee without a flower learns the hive's");
}

#[test]
fn time_in_the_hive_counts_towards_growing_up_and_cooling_off() {
    let fixture = field("bee_hive_ageing");
    let world = &fixture.world;
    place_hive(world, HIVE, Direction::South);
    let baby = spawn_bee(world, center(HIVE.south()));
    baby.set_age(BABY_AGE);
    baby.set_in_love_time(IN_LOVE_TIME);
    let occupant = BeehiveBlockEntity::occupant_of(baby.as_ref())
        .unwrap_or_else(|| panic!("the baby bee saves as an occupant"));
    baby.set_removed(RemovalReason::Discarded);
    let occupant = BeehiveOccupant::new(
        occupant.entity_data().clone(),
        TICKS_IN_HIVE,
        occupant.min_ticks_in_hive(),
    );
    with_hive(world, HIVE, |hive| hive.store_bee(occupant));

    let state = hive_state(world);
    with_hive(world, HIVE, |hive| {
        hive.empty_all_living_from_hive(None, state, BeeReleaseStatus::Emergency);
    });
    let bees = bees(world);
    let bee = bees[0]
        .downcast_ref::<BeeEntity>()
        .unwrap_or_else(|| panic!("a bee came out"));
    assert_eq!(bee.get_age(), BABY_AGE + TICKS_IN_HIVE);
    assert_eq!(bee.in_love_time(), 0);
}

#[test]
fn bees_driven_out_near_a_player_attack_unless_the_hive_is_smoked() {
    let fixture = field("bee_hive_driven_out");
    let world = &fixture.world;
    place_hive(world, HIVE, Direction::South);
    let player = spawn_player(world, center(HIVE.south().south()));
    let bee = spawn_bee(world, center(HIVE.south()));
    with_hive(world, HIVE, |hive| hive.add_occupant(&bee));

    let state = hive_state(world);
    with_hive(world, HIVE, |hive| {
        hive.empty_all_living_from_hive(Some(&player), state, BeeReleaseStatus::Emergency);
    });
    let angry = bees(world);
    assert_eq!(angry.len(), 1);
    assert_eq!(
        angry[0]
            .as_mob()
            .and_then(Mob::target)
            .map(|target| target.id()),
        Some(player.id())
    );

    // Under smoke, they keep out of the hive for a while instead.
    let smoked_hive = HIVE.east().east().east();
    place_hive(world, smoked_hive, Direction::South);
    set(world, smoked_hive.below(), &vanilla_blocks::AIR);
    let campfire = vanilla_blocks::CAMPFIRE
        .default_state()
        .set_value(&BlockStateProperties::LIT, true);
    assert!(world.set_block(
        smoked_hive.below().below(),
        campfire,
        UpdateFlags::UPDATE_ALL
    ));
    let calm = spawn_bee(world, center(smoked_hive.south()));
    with_hive(world, smoked_hive, |hive| {
        assert!(hive.is_sedated());
        hive.add_occupant(&calm);
    });
    let smoked_state = world.get_block_state(smoked_hive);
    with_hive(world, smoked_hive, |hive| {
        hive.empty_all_living_from_hive(Some(&player), smoked_state, BeeReleaseStatus::Emergency);
    });
    let calmed = bees(world)
        .into_iter()
        .find(|entity| entity.position().x > 2.0)
        .unwrap_or_else(|| panic!("the smoked bee came out"));
    let calmed = calmed
        .downcast_ref::<BeeEntity>()
        .unwrap_or_else(|| panic!("it is a bee"));
    assert!(calmed.target().is_none());
    assert_eq!(calmed.stay_out_of_hive_countdown(), STAY_OUT_WHEN_SEDATED);
}

#[test]
fn fire_beside_the_hive_drives_the_bees_out() {
    let fixture = field("bee_hive_fire");
    let world = &fixture.world;
    place_hive(world, HIVE, Direction::South);
    let bee = spawn_bee(world, center(HIVE.south()));
    with_hive(world, HIVE, |hive| hive.add_occupant(&bee));
    assert!(!with_hive(world, HIVE, BeehiveBlockEntity::is_fire_nearby));

    // Diagonal to the hive, so no shape update reaches it; only `setChanged` looks.
    set(world, HIVE.east(), &vanilla_blocks::NETHERRACK);
    set(world, HIVE.east().above(), &vanilla_blocks::FIRE);
    assert!(with_hive(world, HIVE, BeehiveBlockEntity::is_fire_nearby));
    assert_eq!(
        with_hive(world, HIVE, BeehiveBlockEntity::occupant_count),
        1
    );
    with_hive(world, HIVE, BlockEntity::set_changed);
    assert!(with_hive(world, HIVE, BeehiveBlockEntity::is_empty));
    assert_eq!(bees(world).len(), 1);
}

#[test]
fn worldgen_bees_are_plain_bees_part_way_through_their_stay() {
    let fixture = field("bee_hive_worldgen");
    let world = &fixture.world;
    place_hive(world, HIVE, Direction::South);
    let ticks_in_hive = 100;
    with_hive(world, HIVE, |hive| hive.store_worldgen_bee(ticks_in_hive));

    let occupants = with_hive(world, HIVE, BeehiveBlockEntity::occupants);
    assert_eq!(occupants[0].ticks_in_hive(), ticks_in_hive);
    assert_eq!(occupants[0].min_ticks_in_hive(), MIN_TICKS_NECTARLESS);
    assert!(occupants[0].entity_data().data().is_empty());
    assert_eq!(
        tick_hive_until_empty(world, MIN_TICKS_NECTARLESS as usize),
        Some((MIN_TICKS_NECTARLESS - ticks_in_hive) as usize + 2)
    );
}

#[test]
fn the_hive_round_trips_its_bees_through_nbt_and_item_components() {
    let fixture = field("bee_hive_storage");
    let world = &fixture.world;
    place_hive(world, HIVE, Direction::South);
    let bee = spawn_bee(world, center(HIVE.south()));
    bee.set_has_nectar(true);
    bee.set_saved_flower_pos(on_floor(3, 3));
    with_hive(world, HIVE, |hive| hive.add_occupant(&bee));

    let nbt = with_hive(world, HIVE, BlockEntity::save_custom_only);
    let bees_tag = nbt
        .list("bees")
        .and_then(|bees| bees.compounds())
        .unwrap_or_else(|| panic!("the hive saves a bees list"));
    assert_eq!(bees_tag.len(), 1);
    let entity_data = bees_tag[0]
        .compound("entity_data")
        .unwrap_or_else(|| panic!("each bee keeps its entity data"));
    assert_eq!(
        entity_data.string("id").map(ToString::to_string),
        Some("minecraft:bee".to_owned())
    );
    assert_eq!(entity_data.byte("HasNectar"), Some(1));
    for ignored in ["Pos", "Motion", "UUID", "hive_pos", "TicksSincePollination"] {
        assert!(entity_data.get(ignored).is_none(), "{ignored} is not kept");
    }
    assert_eq!(bees_tag[0].int("ticks_in_hive"), Some(0));
    assert_eq!(bees_tag[0].int("min_ticks_in_hive"), Some(MIN_TICKS_NECTAR));
    assert_eq!(
        nbt.get("flower_pos"),
        Some(&NbtTag::IntArray(vec![3, 64, 3]))
    );

    let other = HIVE.east().east().east();
    place_hive(world, other, Direction::South);
    with_hive(world, other, |hive| {
        hive.load_with_owned_components(&nbt)
            .unwrap_or_else(|error| panic!("the saved hive loads: {error}"));
    });
    assert_eq!(
        with_hive(world, other, BeehiveBlockEntity::occupants),
        with_hive(world, HIVE, BeehiveBlockEntity::occupants)
    );
    assert_eq!(
        with_hive(world, other, BeehiveBlockEntity::saved_flower_pos),
        Some(on_floor(3, 3))
    );

    let components = with_hive(world, HIVE, BlockEntity::collect_components);
    let stored = components
        .get(BEES)
        .unwrap_or_else(|| panic!("the hive's bees are an item component"));
    assert_eq!(stored.bees().len(), 1);

    let third = other.east().east().east();
    place_hive(world, third, Direction::South);
    let mut item = ItemStack::new(&vanilla_items::BEEHIVE);
    item.set(BEES, stored);
    with_hive(world, third, |hive| {
        hive.apply_components_from_item_stack(&item);
    });
    assert_eq!(
        with_hive(world, third, BeehiveBlockEntity::occupant_count),
        1
    );
}
