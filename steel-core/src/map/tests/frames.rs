//! Maps shown in item frames.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::io::Cursor;
use std::sync::{Arc, Weak};

use glam::DVec3;
use simdnbt::borrow::read_compound;
use simdnbt::owned::NbtCompound;
use steel_registry::RegistryReference;
use steel_registry::data_components::components::{MapDecorationEntry, MapDecorations};
use steel_registry::data_components::vanilla_components::MAP_DECORATIONS;
use steel_registry::item_stack::ItemStack;
use steel_registry::vanilla_map_decoration_types;
use steel_registry::{init_vanilla_registry, vanilla_entities, vanilla_items};
use steel_utils::{BlockPos, Direction};

use super::{loaded_world, map_updates, new_map, player_at};
use crate::entity::entities::ItemFrameEntity;
use crate::entity::{Entity as _, ItemFrame as _, SharedEntity, next_entity_id};
use crate::entity::{EntityChangeSenders, EntityTracker};
use crate::inventory::container::Container as _;
use crate::map::MapItemSavedData;
use crate::test_support::TestEntity;
use crate::world::World;

fn frame(
    world: &Arc<World>,
    pos: BlockPos,
    direction: Direction,
    item: &ItemStack,
) -> Arc<ItemFrameEntity> {
    let frame = Arc::new(ItemFrameEntity::new_attached(
        &vanilla_entities::ITEM_FRAME,
        next_entity_id(),
        pos,
        direction,
        Arc::downgrade(world),
    ));
    frame.set_item_with_update(item.clone(), false);
    world
        .try_add_entity(Arc::<ItemFrameEntity>::clone(&frame))
        .expect("the frame attaches to the loaded chunk");
    frame
}

fn frame_marker(data: &MapItemSavedData, frame: &ItemFrameEntity) -> Option<(i8, i8, i8)> {
    data.get_decorations()
        .find(|(key, _)| *key == format!("frame-{}", frame.id()))
        .map(|(_, decoration)| (decoration.x(), decoration.y(), decoration.rot()))
}

#[test]
fn framed_maps_mark_their_frame_and_update_everyone_in_the_world() {
    let fixture = loaded_world("map_frame_marker", 1);
    let world = &fixture.world;
    let (id, data, stack) = new_map(world, 0, 0, 0);
    let (viewer, packets) = player_at(world, "Viewer", DVec3::new(0.5, 64.0, 0.5));
    let wall = frame(world, BlockPos::new(5, 64, 7), Direction::North, &stack);
    let floor = frame(world, BlockPos::new(-2, 64, 3), Direction::Up, &stack);

    world.send_framed_map_updates(wall.as_ref());
    world.send_framed_map_updates(floor.as_ref());

    let data = data.lock();
    assert_eq!(frame_marker(&data, &wall), Some((10, 14, 8)));
    assert_eq!(
        frame_marker(&data, &floor),
        Some((-3, 6, 12)),
        "floor frames face vanilla's -90 degrees, and negatives round toward zero"
    );
    let frames = data.to_persistent().frames;
    assert_eq!(frames.len(), 2);
    assert_eq!(
        (frames[0].pos, frames[0].rotation, frames[0].entity_id),
        ([5, 64, 7], 180, wall.id())
    );
    assert!(
        data.get_decorations().all(|(key, _)| key != "Viewer"),
        "frame viewers get no player marker"
    );
    assert!(data.is_dirty());
    let updates = map_updates(&packets);
    assert_eq!(updates.first().map(|update| update.map_id), Some(id.id()));
    assert_eq!(
        updates.first().and_then(|update| update.patch),
        Some((0, 0, 128, 128))
    );
    drop(viewer);
}

#[test]
fn frame_viewers_without_the_map_lose_their_carried_marker() {
    let fixture = loaded_world("map_frame_drops_holder", 0);
    let world = &fixture.world;
    let (_, data, stack) = new_map(world, 0, 0, 0);
    let (former, _) = player_at(world, "Former", DVec3::new(0.5, 64.0, 0.5));
    former.inventory.lock().set_item(0, stack.clone());
    data.lock().tick_carried_by(&former, &stack, None);
    let wall = frame(world, BlockPos::new(5, 64, 7), Direction::North, &stack);

    former.inventory.lock().set_item(0, ItemStack::empty());
    world.send_framed_map_updates(wall.as_ref());

    assert!(
        data.lock()
            .get_decorations()
            .all(|(key, _)| key != "Former"),
        "a viewer no longer carrying the map is unmarked"
    );
}

#[test]
fn refreshing_an_unchanged_frame_keeps_its_marker_and_the_map_clean() {
    let fixture = loaded_world("map_frame_refresh", 0);
    let world = &fixture.world;
    let (_, data, mut stack) = new_map(world, 0, 0, 0);
    stack.set(
        MAP_DECORATIONS,
        MapDecorations::new(BTreeMap::from([(
            "+".to_owned(),
            MapDecorationEntry::new(
                RegistryReference::new(&vanilla_map_decoration_types::TARGET_X),
                1.0,
                1.0,
                0.0,
            ),
        )])),
    );
    let _viewer = player_at(world, "Viewer", DVec3::new(0.5, 64.0, 0.5));
    let wall = frame(world, BlockPos::new(5, 64, 7), Direction::North, &stack);
    world.send_framed_map_updates(wall.as_ref());
    data.lock().clear_dirty();

    world.send_framed_map_updates(wall.as_ref());

    let data = data.lock();
    assert!(
        !data.is_dirty(),
        "an unchanged frame does not dirty the map"
    );
    let keys = data
        .get_decorations()
        .map(|(key, _)| key.to_owned())
        .collect::<Vec<_>>();
    assert_eq!(
        keys,
        vec![format!("frame-{}", wall.id()), "+".to_owned()],
        "the frame keeps its marker in place"
    );
}

#[test]
fn a_frames_first_refresh_dirties_the_map() {
    let fixture = loaded_world("map_frame_dirty", 0);
    let world = &fixture.world;
    let (_, data, stack) = new_map(world, 0, 0, 0);
    let _viewer = player_at(world, "Viewer", DVec3::new(0.5, 64.0, 0.5));
    let wall = frame(world, BlockPos::new(5, 64, 7), Direction::North, &stack);
    data.lock().clear_dirty();

    world.send_framed_map_updates(wall.as_ref());

    assert!(data.lock().is_dirty(), "the new frame marker must be saved");
}

#[test]
fn killing_or_reloading_a_frame_releases_its_map() {
    let fixture = loaded_world("map_frame_release", 0);
    let world = &fixture.world;
    let (_, data, stack) = new_map(world, 0, 0, 0);
    let _viewer = player_at(world, "Viewer", DVec3::new(0.5, 64.0, 0.5));
    let killed = frame(world, BlockPos::new(1, 64, 1), Direction::South, &stack);
    let reloaded = frame(world, BlockPos::new(3, 64, 1), Direction::South, &stack);
    world.send_framed_map_updates(killed.as_ref());
    world.send_framed_map_updates(reloaded.as_ref());

    killed.kill(world);
    let mut nbt = NbtCompound::new();
    nbt.insert(
        "Item",
        ItemStack::new(&vanilla_items::ELYTRA).to_nbt_tag_ref(),
    );
    let mut bytes = Vec::new();
    nbt.write(&mut bytes);
    let borrowed =
        read_compound(&mut Cursor::new(bytes.as_slice())).expect("test NBT should reborrow");
    reloaded.load_additional((&borrowed).into());

    let data = data.lock();
    assert!(frame_marker(&data, &killed).is_none());
    assert!(frame_marker(&data, &reloaded).is_none());
    assert!(data.to_persistent().frames.is_empty());
    assert!(reloaded.get_item().is(&vanilla_items::ELYTRA));
}

#[test]
fn a_new_frame_in_the_same_block_replaces_the_old_marker() {
    let fixture = loaded_world("map_frame_replace", 0);
    let world = &fixture.world;
    let (_, data, stack) = new_map(world, 0, 0, 0);
    let _viewer = player_at(world, "Viewer", DVec3::new(0.5, 64.0, 0.5));
    let pos = BlockPos::new(2, 64, 2);
    let old = frame(world, pos, Direction::South, &stack);
    world.send_framed_map_updates(old.as_ref());

    let new = frame(world, pos, Direction::South, &stack);
    world.send_framed_map_updates(new.as_ref());

    let data = data.lock();
    assert!(frame_marker(&data, &old).is_none());
    assert!(frame_marker(&data, &new).is_some());
    assert_eq!(data.to_persistent().frames.len(), 1);
}

#[test]
fn frames_holding_other_items_show_no_map() {
    let fixture = loaded_world("map_frame_other_item", 0);
    let world = &fixture.world;
    let (_, data, mut stack) = new_map(world, 0, 0, 0);
    let (_viewer, packets) = player_at(world, "Viewer", DVec3::new(0.5, 64.0, 0.5));
    stack.set_item(&vanilla_items::PAPER.key);
    let paper = frame(world, BlockPos::new(2, 64, 2), Direction::South, &stack);

    world.send_framed_map_updates(paper.as_ref());

    assert!(frame_marker(&data.lock(), &paper).is_none());
    assert!(map_updates(&packets).is_empty());
}

#[test]
fn tracked_frames_refresh_their_map_every_tenth_pass() {
    init_vanilla_registry();
    let tracker = EntityTracker::new();
    let frame: SharedEntity = Arc::new(ItemFrameEntity::new_attached(
        &vanilla_entities::ITEM_FRAME,
        next_entity_id(),
        BlockPos::new(0, 64, 0),
        Direction::South,
        Weak::new(),
    ));
    tracker.add(&frame, |_| Vec::new(), |_| None);
    let pig = TestEntity::shared(
        next_entity_id(),
        DVec3::new(2.0, 64.0, 2.0),
        Weak::new(),
        &vanilla_entities::PIG,
    );
    tracker.add(&pig, |_| Vec::new(), |_| None);
    let refreshed = Cell::new(Vec::new());

    for pass in 0..21 {
        tracker.send_changes(
            |_| Vec::new(),
            |_| None,
            EntityChangeSenders {
                movement: |_, _| {},
                self_movement: |_, _| {},
                entity_data: |_, _| {},
                attributes: |_, _| {},
                mob_effects: |_, _| {},
                equipment: |_, _| {},
                passengers: |_, _| {},
                entity_link: |_, _| {},
                framed_map: |entity: SharedEntity| {
                    assert_eq!(entity.id(), frame.id());
                    let mut passes = refreshed.take();
                    passes.push(pass);
                    refreshed.set(passes);
                },
            },
        );
    }

    assert_eq!(refreshed.take(), vec![0, 10, 20]);
}
