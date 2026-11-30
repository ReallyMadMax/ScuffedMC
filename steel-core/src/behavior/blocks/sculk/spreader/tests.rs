use std::io::Cursor;

use simdnbt::borrow::{NbtCompound as NbtCompoundView, read_compound};
use simdnbt::owned::{NbtCompound, NbtList, NbtTag};
use steel_registry::init_vanilla_registry;
use steel_utils::random::legacy_random::LegacyRandom;
use steel_utils::{BlockPos, ChunkPos, Direction};

use super::charge_map::ChargeMap;
use super::{ChargeCursor, SculkSpreader};
use crate::behavior::init_behaviors;
use crate::test_support::{fresh_test_world, insert_ready_full_chunk, insert_unready_full_chunk};

const SEED: u64 = 1;

fn load(nbt: &NbtCompound) -> SculkSpreader {
    let mut bytes = Vec::new();
    nbt.write(&mut bytes);
    let Ok(borrowed) = read_compound(&mut Cursor::new(bytes.as_slice())) else {
        panic!("written spreader NBT should parse");
    };
    let view: NbtCompoundView<'_, '_> = (&borrowed).into();
    let mut spreader = SculkSpreader::create_level_spreader();
    spreader.load(&view);
    spreader
}

fn cursors_nbt(cursors: Vec<NbtCompound>) -> NbtCompound {
    let mut nbt = NbtCompound::new();
    nbt.insert("cursors", NbtList::Compound(cursors));
    nbt
}

fn cursor_nbt(entries: Vec<(&str, NbtTag)>) -> NbtCompound {
    let mut nbt = NbtCompound::new();
    for (key, value) in entries {
        nbt.insert(key, value);
    }
    nbt
}

fn pos_tag(values: Vec<i32>) -> NbtTag {
    NbtTag::IntArray(values)
}

/// Expected orders printed by fastutil 8.5.18 `Object2IntOpenHashMap` for the same adds.
#[test]
fn charge_map_iterates_in_fastutil_order() {
    let mut few = ChargeMap::new();
    let few_positions = [
        (0, 64, 0),
        (1, 64, 0),
        (0, 65, 0),
        (-1, 64, 2),
        (3, 63, -2),
        (0, 64, 1),
    ];
    for (charge, (x, y, z)) in (1..).zip(few_positions) {
        few.add(BlockPos::new(x, y, z), charge);
    }
    assert_eq!(
        few.iter()
            .map(|(pos, charge)| (pos.x(), pos.y(), pos.z(), charge))
            .collect::<Vec<_>>(),
        [
            (1, 64, 0, 2),
            (0, 64, 1, 6),
            (0, 64, 0, 1),
            (-1, 64, 2, 4),
            (3, 63, -2, 5),
            (0, 65, 0, 3),
        ]
    );

    // Thirty positions outgrow the default table, then four repeat to sum.
    let mut many = ChargeMap::new();
    let positions = (0..30)
        .map(|i| BlockPos::new((i * 7) % 11 - 5, 60 + i % 5, (i * 13) % 9 - 4))
        .collect::<Vec<_>>();
    for (charge, pos) in (1..).zip(positions.iter().chain(&positions[..4])) {
        many.add(*pos, charge);
    }
    assert_eq!(
        many.iter()
            .map(|(pos, charge)| (pos.x(), pos.y(), pos.z(), charge))
            .collect::<Vec<_>>(),
        [
            (2, 63, -2, 24),
            (-3, 62, -4, 28),
            (-4, 63, 1, 9),
            (5, 60, -3, 26),
            (-2, 62, 4, 36),
            (-1, 60, 0, 11),
            (5, 63, -1, 38),
            (5, 64, -2, 15),
            (-3, 60, -2, 6),
            (-5, 62, 3, 23),
            (4, 63, 0, 29),
            (-5, 61, 4, 12),
            (-2, 63, 3, 14),
            (-5, 60, -4, 32),
            (-3, 61, -3, 17),
            (4, 62, 1, 18),
            (3, 64, -4, 10),
            (-4, 64, 0, 20),
            (0, 64, 4, 30),
            (1, 61, 1, 27),
            (2, 61, 0, 34),
            (-1, 61, -1, 22),
            (1, 60, 2, 16),
            (0, 62, -3, 8),
            (2, 62, -1, 13),
            (3, 60, 4, 21),
            (4, 61, 2, 7),
            (1, 64, 3, 5),
            (0, 63, -4, 19),
            (-2, 64, 2, 25),
        ]
    );
}

#[test]
fn cursor_nbt_round_trips_and_omits_defaults() {
    let mut spreader = SculkSpreader::create_level_spreader();
    spreader.cursors = vec![
        ChargeCursor::new(BlockPos::new(1, 2, 3), 0),
        ChargeCursor {
            pos: BlockPos::new(-4, 70, 9),
            charge: 250,
            update_delay: 1,
            decay_delay: 0,
            facings: Some(Vec::new()),
        },
        ChargeCursor {
            pos: BlockPos::new(0, -10, 0),
            charge: 7,
            update_delay: 0,
            decay_delay: 1,
            facings: Some(vec![Direction::Down, Direction::West]),
        },
    ];

    let mut saved = NbtCompound::new();
    spreader.save(&mut saved);

    let Some(NbtTag::List(NbtList::Compound(cursors))) = saved.get("cursors") else {
        panic!("cursors save as a compound list");
    };
    let fresh = &cursors[0];
    assert!(fresh.get("pos").is_some());
    for omitted in ["charge", "decay_delay", "update_delay", "facings"] {
        assert!(fresh.get(omitted).is_none(), "{omitted} equals its default");
    }
    assert_eq!(
        cursors[1].get("facings"),
        Some(&NbtTag::List(NbtList::Empty))
    );
    assert_eq!(cursors[1].get("decay_delay"), Some(&NbtTag::Int(0)));
    assert_eq!(
        cursors[2].get("facings"),
        Some(&NbtTag::List(NbtList::String(vec![
            "down".into(),
            "west".into()
        ])))
    );

    assert_eq!(load(&saved).cursors, spreader.cursors);
}

#[test]
fn cursor_nbt_load_follows_codec_edge_cases() {
    let valid_pos = || ("pos", pos_tag(vec![5, 6, 7]));
    let loaded = load(&cursors_nbt(vec![
        // Missing and short positions fail the cursor.
        cursor_nbt(vec![("charge", NbtTag::Int(3))]),
        cursor_nbt(vec![("pos", pos_tag(vec![1, 2]))]),
        // Extra position ints are ignored, and range errors keep the value.
        cursor_nbt(vec![
            ("pos", pos_tag(vec![1, 2, 3, 4])),
            ("charge", NbtTag::Int(5000)),
        ]),
        // A non-number fails the cursor; a bad facing only drops the facings.
        cursor_nbt(vec![valid_pos(), ("charge", NbtTag::String("10".into()))]),
        cursor_nbt(vec![
            valid_pos(),
            (
                "facings",
                NbtTag::List(NbtList::String(vec!["up".into(), "sideways".into()])),
            ),
        ]),
        // Facings are a set in direction order.
        cursor_nbt(vec![
            valid_pos(),
            (
                "facings",
                NbtTag::List(NbtList::String(vec![
                    "east".into(),
                    "up".into(),
                    "east".into(),
                ])),
            ),
        ]),
    ]));

    assert_eq!(
        loaded.cursors,
        [
            ChargeCursor::new(BlockPos::new(1, 2, 3), 5000),
            ChargeCursor::new(BlockPos::new(5, 6, 7), 0),
            ChargeCursor {
                facings: Some(vec![Direction::Up, Direction::East]),
                ..ChargeCursor::new(BlockPos::new(5, 6, 7), 0)
            },
        ]
    );
}

#[test]
fn cursor_nbt_load_keeps_at_most_max_cursors() {
    let entries = (0..40)
        .map(|i| cursor_nbt(vec![("pos", pos_tag(vec![i, 0, 0]))]))
        .collect();

    let loaded = load(&cursors_nbt(entries));

    assert_eq!(loaded.cursors.len(), SculkSpreader::MAX_CURSORS);
    assert_eq!(loaded.cursors[31].pos, BlockPos::new(31, 0, 0));
}

#[test]
fn live_cursors_meeting_on_one_block_merge_up_to_max_charge() {
    init_vanilla_registry();
    init_behaviors();
    let fixture = fresh_test_world("sculk_spreader_merge");
    let world = &fixture.world;
    let origin = BlockPos::new(8, 64, 8);
    insert_ready_full_chunk(world, ChunkPos::from_block_pos(origin));

    let mut spreader = SculkSpreader::create_level_spreader();
    spreader.add_cursors(origin, 300);
    spreader.add_cursors(origin, 400);
    // The merged 700 has no room for 600 more, so this cursor stays apart.
    spreader.add_cursors(origin, 600);
    spreader.update_cursors(world, origin, &mut LegacyRandom::from_seed(SEED), false);

    assert_eq!(
        spreader
            .cursors()
            .iter()
            .map(ChargeCursor::charge)
            .collect::<Vec<_>>(),
        [700, 600]
    );
}

#[test]
fn live_cursors_wait_while_the_origin_is_not_block_ticking() {
    init_vanilla_registry();
    init_behaviors();
    let fixture = fresh_test_world("sculk_spreader_not_ticking");
    let world = &fixture.world;
    let origin = BlockPos::new(8, 64, 8);
    insert_unready_full_chunk(world, ChunkPos::from_block_pos(origin));

    let mut spreader = SculkSpreader::create_level_spreader();
    spreader.add_cursors(origin, 300);
    spreader.update_cursors(world, origin, &mut LegacyRandom::from_seed(SEED), true);

    assert_eq!(spreader.cursors(), [ChargeCursor::new(origin, 300)]);
}
