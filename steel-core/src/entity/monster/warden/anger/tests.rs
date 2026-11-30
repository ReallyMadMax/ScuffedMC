use std::io::Cursor;
use std::sync::Arc;

use glam::DVec3;
use simdnbt::borrow::read_compound;
use simdnbt::owned::{NbtCompound, NbtList, NbtTag};
use steel_registry::vanilla_entities;
use steel_utils::ChunkPos;

use super::{AngerLevel, AngerManagement};
use crate::bootstrap::init_globals;
use crate::entity::entities::PigEntity;
use crate::entity::{RemovalReason, SharedEntity, next_entity_id};
use crate::test_support::{TestPlayerBuilder, fresh_test_world, insert_ready_full_chunk};
use crate::world::World;

fn world(key: &'static str) -> Arc<World> {
    init_globals();
    let world = fresh_test_world(key).world;
    insert_ready_full_chunk(&world, ChunkPos::new(0, 0));
    world
}

fn pig(world: &Arc<World>) -> SharedEntity {
    let pig: SharedEntity = Arc::new(PigEntity::new(
        &vanilla_entities::PIG,
        next_entity_id(),
        DVec3::new(4.5, 64.0, 4.5),
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(SharedEntity::clone(&pig))
        .expect("pig should attach to the loaded chunk");
    pig
}

fn player(world: &Arc<World>) -> SharedEntity {
    TestPlayerBuilder::new(Arc::clone(world), "Suspect", next_entity_id()).build()
}

#[test]
fn anger_levels_start_at_forty_and_eighty() {
    assert_eq!(AngerLevel::by_anger(39), AngerLevel::Calm);
    assert_eq!(AngerLevel::by_anger(40), AngerLevel::Agitated);
    assert_eq!(AngerLevel::by_anger(79), AngerLevel::Agitated);
    assert!(AngerLevel::by_anger(80).is_angry());
}

#[test]
fn anger_is_capped_at_the_maximum() {
    let world = world("warden_anger_cap");
    let pig = pig(&world);
    let mut anger = AngerManagement::default();
    anger.increase_anger(&pig, 100);
    assert_eq!(anger.increase_anger(&pig, 100), AngerManagement::MAX_ANGER);
}

#[test]
fn an_angry_suspect_ranks_before_a_calmer_player() {
    let world = world("warden_anger_sort");
    let pig = pig(&world);
    let player = player(&world);
    let mut anger = AngerManagement::default();
    anger.increase_anger(&player, 50);
    anger.increase_anger(&pig, 90);
    assert_eq!(anger.suspects()[0].0, pig.id());

    anger.increase_anger(&player, 40);
    assert_eq!(
        anger.suspects()[0].0,
        player.id(),
        "both angry: the player ranks first"
    );
    assert_eq!(anger.active_anger(None), 90);
}

#[test]
fn ticking_cools_anger_and_forgets_spent_suspects() {
    let world = world("warden_anger_tick");
    let pig = pig(&world);
    let mut anger = AngerManagement::default();
    anger.increase_anger(&pig, 2);
    anger.tick(&world, |_| true);
    assert_eq!(anger.active_anger(Some(pig.as_ref())), 1);
    anger.tick(&world, |_| true);
    assert!(anger.suspects().is_empty());
}

#[test]
fn an_unloaded_suspect_is_kept_by_uuid_and_found_again() {
    let world = world("warden_anger_unload");
    let pig = pig(&world);
    let mut anger = AngerManagement::default();
    anger.increase_anger(&pig, 60);
    pig.set_removed(RemovalReason::UnloadedToChunk);
    anger.tick(&world, |_| true);
    assert!(anger.suspects().is_empty());
    assert_eq!(anger.anger_by_uuid(), &[(pig.uuid(), 59)]);

    let returned = self::pig(&world);
    let mut anger = AngerManagement::new(vec![(returned.uuid(), 30)]);
    assert_eq!(anger.increase_anger(&returned, 10), 40);
}

#[test]
fn saved_anger_loads_by_uuid() {
    let world = world("warden_anger_save");
    let pig = pig(&world);
    let mut anger = AngerManagement::default();
    anger.increase_anger(&pig, 35);

    let mut bytes = Vec::new();
    anger.save().write(&mut bytes);
    let nbt = read_compound(&mut Cursor::new(&bytes)).expect("saved anger should parse");
    let loaded = AngerManagement::load(&(&nbt).into());
    assert_eq!(loaded.anger_by_uuid(), &[(pig.uuid(), 35)]);
}

#[test]
fn one_negative_entry_drops_the_saved_suspects() {
    let mut nbt = AngerManagement::default().save();
    let mut entry = NbtCompound::new();
    entry.insert("uuid", NbtTag::IntArray(vec![1, 2, 3, 4]));
    entry.insert("anger", NbtTag::Int(-1));
    nbt.insert("suspects", NbtTag::List(NbtList::Compound(vec![entry])));
    let mut bytes = Vec::new();
    nbt.write(&mut bytes);
    let nbt = read_compound(&mut Cursor::new(&bytes)).expect("nbt should parse");
    assert!(
        AngerManagement::load(&(&nbt).into())
            .anger_by_uuid()
            .is_empty()
    );
}
