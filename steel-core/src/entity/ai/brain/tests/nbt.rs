use std::io::Cursor;

use simdnbt::borrow::read_compound;
use simdnbt::owned::{NbtCompound, NbtList, NbtTag};
use steel_utils::{BlockPos, GlobalPos, Identifier, UuidExt as _};
use uuid::Uuid;

use super::{BrainFixture, TestBrainMob};
use crate::entity::ai::brain::memory::{self, GlobalPosList, MemoryKey, MemoryStatus};
use crate::entity::ai::brain::{Activity, ActivityData, Brain, BrainProvider};

static MEMORIES: [MemoryKey; 3] = [
    memory::IS_PANICKING.key(),
    memory::ANGRY_AT.key(),
    memory::ATTACK_COOLING_DOWN.key(),
];

fn activities() -> Vec<ActivityData<TestBrainMob>> {
    vec![ActivityData::with_conditions(
        Activity::FIGHT,
        0,
        Vec::new(),
        Vec::new(),
    )]
}

static PROVIDER: BrainProvider<TestBrainMob> =
    BrainProvider::with_memories(&MEMORIES, &[], activities);

const ANGRY_AT: Uuid = Uuid::from_u128(0x0123_4567_89ab_cdef_0123_4567_89ab_cdef);
const PANIC_TIME_TO_LIVE: i64 = 7;

fn entry(value: NbtTag, ttl: Option<NbtTag>) -> NbtTag {
    let mut entry = NbtCompound::new();
    entry.insert("value", value);
    if let Some(ttl) = ttl {
        entry.insert("ttl", ttl);
    }
    NbtTag::Compound(entry)
}

fn packed(memories: Vec<(&str, NbtTag)>) -> NbtCompound {
    let mut saved = NbtCompound::new();
    for (key, entry) in memories {
        saved.insert(key, entry);
    }
    let mut packed = NbtCompound::new();
    packed.insert("memories", NbtTag::Compound(saved));
    packed
}

fn load(brain: &Brain, nbt: &NbtCompound) {
    let mut bytes = Vec::new();
    nbt.write(&mut bytes);
    let borrowed = read_compound(&mut Cursor::new(&bytes))
        .unwrap_or_else(|error| panic!("saved brain should parse: {error}"));
    brain.load((&borrowed).into());
}

fn angry_at_tag() -> NbtTag {
    NbtTag::IntArray(ANGRY_AT.to_int_array().to_vec())
}

#[test]
fn pack_saves_serializable_memories_with_their_time_to_live() {
    let fixture = BrainFixture::new("brain_nbt_pack", &PROVIDER);
    let brain = fixture.brain();
    brain.set_memory_with_expiry(&memory::IS_PANICKING, true, PANIC_TIME_TO_LIVE);
    brain.set_memory(&memory::ANGRY_AT, ANGRY_AT);
    brain.set_memory(&memory::ATTACK_COOLING_DOWN, true);

    let expected = packed(vec![
        (
            "minecraft:is_panicking",
            entry(NbtTag::Byte(1), Some(NbtTag::Long(PANIC_TIME_TO_LIVE))),
        ),
        ("minecraft:angry_at", entry(angry_at_tag(), None)),
    ]);
    assert_eq!(brain.pack(), expected);
}

#[test]
fn brains_without_saved_memories_pack_an_empty_map() {
    assert_eq!(Brain::new().pack(), packed(Vec::new()));
}

#[test]
fn saved_memories_round_trip_with_their_time_to_live() {
    let source = BrainFixture::new("brain_nbt_round_trip_source", &PROVIDER);
    source
        .brain()
        .set_memory_with_expiry(&memory::IS_PANICKING, false, PANIC_TIME_TO_LIVE);
    source.brain().set_memory(&memory::ANGRY_AT, ANGRY_AT);

    let loaded = BrainFixture::new("brain_nbt_round_trip_loaded", &PROVIDER);
    load(loaded.brain(), &source.brain().pack());

    let brain = loaded.brain();
    assert_eq!(brain.get_memory(&memory::IS_PANICKING), Some(false));
    assert_eq!(
        brain.time_until_expiry(&memory::IS_PANICKING),
        Some(PANIC_TIME_TO_LIVE)
    );
    assert_eq!(brain.get_memory(&memory::ANGRY_AT), Some(ANGRY_AT));
    assert_eq!(brain.time_until_expiry(&memory::ANGRY_AT), Some(i64::MAX));
}

#[test]
fn loading_skips_entries_vanilla_cannot_decode() {
    let fixture = BrainFixture::new("brain_nbt_lenient_load", &PROVIDER);
    let nbt = packed(vec![
        ("angry_at", entry(angry_at_tag(), None)),
        (
            "minecraft:is_panicking",
            entry(NbtTag::Byte(1), Some(NbtTag::String("soon".into()))),
        ),
        (
            "minecraft:attack_cooling_down",
            entry(NbtTag::Byte(1), None),
        ),
        ("minecraft:not_a_memory", entry(NbtTag::Byte(1), None)),
    ]);

    load(fixture.brain(), &nbt);

    let brain = fixture.brain();
    assert_eq!(
        brain.get_memory(&memory::ANGRY_AT),
        Some(ANGRY_AT),
        "keys default to the minecraft namespace"
    );
    assert_eq!(
        brain.time_until_expiry(&memory::IS_PANICKING),
        Some(i64::MAX),
        "an unreadable ttl counts as absent"
    );
    assert!(
        brain.check_memory(&memory::ATTACK_COOLING_DOWN, MemoryStatus::ValueAbsent),
        "memories without a codec are never loaded"
    );
}

#[test]
fn loading_rebuilds_a_fresh_brain() {
    let fixture = BrainFixture::new("brain_nbt_rebuild", &PROVIDER);
    let brain = fixture.brain();
    brain.set_memory(&memory::ATTACK_COOLING_DOWN, true);
    brain.set_active_activity_if_possible(Activity::FIGHT);
    assert!(brain.is_active(Activity::FIGHT));

    load(brain, &packed(Vec::new()));

    assert!(!brain.has_memory_value(&memory::ATTACK_COOLING_DOWN));
    assert_eq!(
        brain.active_activities(),
        vec![Activity::CORE, Activity::IDLE]
    );
}

static POSITION_MEMORIES: [MemoryKey; 1] = [memory::SNIFFER_EXPLORED_POSITIONS.key()];
static POSITION_PROVIDER: BrainProvider<TestBrainMob> =
    BrainProvider::with_memories(&POSITION_MEMORIES, &[], Vec::<ActivityData<_>>::new);

fn global_pos_compound(dimension: &str, pos: [i32; 3]) -> NbtCompound {
    let mut compound = NbtCompound::new();
    compound.insert("dimension", dimension);
    compound.insert("pos", NbtTag::IntArray(pos.to_vec()));
    compound
}

fn explored(positions: &[(&str, [i32; 3])]) -> GlobalPosList {
    GlobalPosList::new(
        positions
            .iter()
            .map(|(dimension, [x, y, z])| {
                GlobalPos::new(
                    Identifier::vanilla((*dimension).to_owned()),
                    BlockPos::new(*x, *y, *z),
                )
            })
            .collect(),
    )
}

#[test]
fn global_position_lists_save_as_dimension_and_pos_compounds() {
    let fixture = BrainFixture::new("brain_nbt_global_pos_list", &POSITION_PROVIDER);
    let positions = explored(&[("overworld", [1, 64, -2]), ("the_nether", [0, 32, 7])]);
    fixture
        .brain()
        .set_memory(&memory::SNIFFER_EXPLORED_POSITIONS, positions.clone());

    let expected = packed(vec![(
        "minecraft:sniffer_explored_positions",
        entry(
            NbtTag::List(NbtList::Compound(vec![
                global_pos_compound("minecraft:overworld", [1, 64, -2]),
                global_pos_compound("minecraft:the_nether", [0, 32, 7]),
            ])),
            None,
        ),
    )]);
    assert_eq!(fixture.brain().pack(), expected);

    let loaded = BrainFixture::new("brain_nbt_global_pos_list_loaded", &POSITION_PROVIDER);
    load(loaded.brain(), &fixture.brain().pack());
    assert_eq!(
        loaded
            .brain()
            .get_memory(&memory::SNIFFER_EXPLORED_POSITIONS),
        Some(positions)
    );
}

#[test]
fn global_position_lists_skip_entries_that_do_not_parse() {
    let fixture = BrainFixture::new("brain_nbt_global_pos_list_lenient", &POSITION_PROVIDER);
    let mut short_pos = NbtCompound::new();
    short_pos.insert("dimension", "minecraft:overworld");
    short_pos.insert("pos", NbtTag::IntArray(vec![1, 2]));
    let nbt = packed(vec![(
        "minecraft:sniffer_explored_positions",
        entry(
            NbtTag::List(NbtList::Compound(vec![
                short_pos,
                global_pos_compound("minecraft:overworld", [3, 4, 5]),
            ])),
            None,
        ),
    )]);

    load(fixture.brain(), &nbt);

    assert_eq!(
        fixture
            .brain()
            .get_memory(&memory::SNIFFER_EXPLORED_POSITIONS),
        Some(explored(&[("overworld", [3, 4, 5])]))
    );
}
