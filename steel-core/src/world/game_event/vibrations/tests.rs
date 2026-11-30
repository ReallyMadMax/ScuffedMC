use std::io::Cursor;
use std::ptr;

use glam::DVec3;
use simdnbt::borrow::{NbtCompound as NbtCompoundView, read_compound};
use simdnbt::owned::{NbtCompound, NbtList, NbtTag};
use steel_registry::game_events::GameEventRef;
use steel_registry::vanilla_game_events;
use steel_utils::UuidExt as _;
use steel_utils::nbt::nbt_compounds_equal;
use uuid::Uuid;

use super::{VibrationData, VibrationInfo, VibrationSelector};
use crate::bootstrap::init_globals;
use crate::test_support::fresh_test_world;

const TICK: i64 = 10;
const SOURCE_UUID: Uuid = Uuid::from_u128(0x1234);
const PROJECTILE_OWNER_UUID: Uuid = Uuid::from_u128(0x5678);

fn load_data(nbt: &NbtCompound) -> Option<VibrationData> {
    let mut bytes = Vec::new();
    nbt.write(&mut bytes);
    let Ok(borrowed) = read_compound(&mut Cursor::new(bytes.as_slice())) else {
        panic!("written NBT should parse");
    };
    let view: NbtCompoundView<'_, '_> = (&borrowed).into();
    VibrationData::load(&view)
}

/// `NbtCompound::insert` keeps earlier entries of the same key.
fn replace(nbt: &mut NbtCompound, key: &str, value: impl Into<NbtTag>) {
    while nbt.remove(key).is_some() {}
    nbt.insert(key, value.into());
}

/// A traveling vibration and a selector candidate, saved the way vanilla saves them.
fn vanilla_listener_nbt() -> NbtCompound {
    let mut event = NbtCompound::new();
    event.insert("game_event", "minecraft:projectile_land");
    event.insert("distance", 6.5_f32);
    event.insert("pos", NbtTag::List(NbtList::Double(vec![1.5, 64.0, -2.25])));
    event.insert(
        "source",
        NbtTag::IntArray(SOURCE_UUID.to_int_array().to_vec()),
    );
    event.insert(
        "projectile_owner",
        NbtTag::IntArray(PROJECTILE_OWNER_UUID.to_int_array().to_vec()),
    );

    let mut candidate = event.clone();
    replace(&mut candidate, "game_event", "minecraft:step");

    let mut selector = NbtCompound::new();
    selector.insert("event", NbtTag::Compound(candidate));
    selector.insert("tick", TICK);

    let mut listener = NbtCompound::new();
    listener.insert("event", NbtTag::Compound(event));
    listener.insert("selector", NbtTag::Compound(selector));
    listener.insert("event_delay", 3);
    listener
}

#[test]
fn the_selector_keeps_the_closest_then_highest_frequency_vibration_of_its_first_tick() {
    init_globals();
    let fixture = fresh_test_world("vibration_selector");
    let world = &fixture.world;
    let vibration = |event: GameEventRef, distance: f32| {
        VibrationInfo::new(world, event, distance, DVec3::ZERO, None)
    };
    let mut selector = VibrationSelector::default();

    selector.add_candidate(vibration(&vanilla_game_events::STEP, 5.0), TICK);
    // Closer wins.
    selector.add_candidate(vibration(&vanilla_game_events::STEP, 3.0), TICK);
    // At the same distance a higher frequency wins: block place is 13, block change 11.
    selector.add_candidate(vibration(&vanilla_game_events::BLOCK_PLACE, 3.0), TICK);
    selector.add_candidate(vibration(&vanilla_game_events::BLOCK_CHANGE, 3.0), TICK);
    // Farther loses whatever its frequency.
    selector.add_candidate(vibration(&vanilla_game_events::EXPLODE, 4.0), TICK);
    // A later tick never displaces the held candidate.
    selector.add_candidate(vibration(&vanilla_game_events::EXPLODE, 0.5), TICK + 1);

    assert!(selector.chosen_candidate(TICK).is_none());
    let Some(chosen) = selector.chosen_candidate(TICK + 1) else {
        panic!("the first tick's candidate is chosen on the next tick");
    };
    assert!(ptr::eq(
        chosen.game_event(),
        &raw const vanilla_game_events::BLOCK_PLACE
    ));
    assert!((chosen.distance() - 3.0).abs() < f32::EPSILON);
}

#[test]
fn vanilla_listener_data_round_trips_and_resends_its_particle() {
    init_globals();
    let saved = vanilla_listener_nbt();

    let Some(data) = load_data(&saved) else {
        panic!("vanilla listener data should load");
    };
    assert!(data.should_reload_vibration_particle());
    assert_eq!(data.travel_time_in_ticks(), 3);
    let Some(current) = data.current_vibration() else {
        panic!("the traveling vibration should load");
    };
    assert!(ptr::eq(
        current.game_event(),
        &raw const vanilla_game_events::PROJECTILE_LAND
    ));
    assert_eq!(current.pos(), DVec3::new(1.5, 64.0, -2.25));
    assert_eq!(current.uuid(), Some(SOURCE_UUID));
    assert_eq!(current.projectile_owner_uuid(), Some(PROJECTILE_OWNER_UUID));
    let Some(candidate) = data.selection_strategy().chosen_candidate(TICK + 1) else {
        panic!("the selector candidate should load with its tick");
    };
    assert!(ptr::eq(
        candidate.game_event(),
        &raw const vanilla_game_events::STEP
    ));
    assert!(data.selection_strategy().chosen_candidate(TICK).is_none());

    assert!(nbt_compounds_equal(&data.save(), &saved));
}

#[test]
fn listener_data_follows_the_vanilla_codec_failure_rules() {
    init_globals();

    // The selector is required.
    let mut without_selector = vanilla_listener_nbt();
    without_selector.remove("selector");
    assert!(load_data(&without_selector).is_none());

    // The delay must not be negative.
    let mut negative_delay = vanilla_listener_nbt();
    replace(&mut negative_delay, "event_delay", -1);
    assert!(load_data(&negative_delay).is_none());

    // The traveling vibration is lenient: an unknown event drops only the vibration.
    let mut unknown_event = vanilla_listener_nbt();
    if let Some(NbtTag::Compound(event)) = unknown_event.get_mut("event") {
        replace(event, "game_event", "minecraft:not_a_game_event");
    }
    let Some(data) = load_data(&unknown_event) else {
        panic!("a malformed traveling vibration keeps the rest of the data");
    };
    assert!(data.current_vibration().is_none());
    assert_eq!(data.travel_time_in_ticks(), 3);
}
