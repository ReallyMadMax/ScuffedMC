use std::sync::Arc;

use glam::DVec3;
use rustc_hash::FxHashMap;
use steel_protocol::packets::game::{ClickType, HashedStack, SContainerClick};
use steel_registry::{vanilla_blocks, vanilla_items};
use steel_utils::locks::SyncMutex;
use steel_utils::types::UpdateFlags;
use steel_utils::{BlockPos, ChunkPos};

use steel_registry::data_components::components::{MapId, MapPostProcessing};
use steel_registry::data_components::vanilla_components::{MAP_ID, MAP_POST_PROCESSING};

use super::*;
use crate::behavior::items::MapItem;
use crate::bootstrap::init_globals;
use crate::entity::Entity as _;
use crate::inventory::click::{Click, MouseButton};
use crate::map::{MAX_SCALE, MapItemSavedData};
use crate::player::Player;
use crate::test_support::{
    TestPlayerBuilder, TestWorld, fresh_test_world, insert_ready_full_chunk,
};
use crate::world::World;

const POS: BlockPos = BlockPos::new(0, 64, 0);
const RESULT_SLOT: usize = 45;
const PLANKS_PER_LOG: i32 = 4;
/// The state id the full sync of a newly opened menu leaves.
const OPENED_STATE_ID: i32 = 1;
/// A click state id the server never sent, which makes it resend the whole menu.
const STALE_STATE_ID: i32 = 1234;

#[test]
fn result_previews_the_recipe_and_cannot_be_taken() {
    init_globals();
    let fixture = fresh_test_world("crafter_menu_preview");
    let world = &fixture.world;
    insert_ready_full_chunk(world, ChunkPos::from_block_pos(POS));
    assert!(world.set_block(
        POS,
        vanilla_blocks::CRAFTER.default_state(),
        UpdateFlags::UPDATE_ALL
    ));
    let Some(block_entity) = world.get_block_entity(POS) else {
        panic!("crafter has no block entity");
    };
    let Some(crafter) = block_entity.downcast_ref::<CrafterBlockEntity>() else {
        panic!("block entity is not a crafter");
    };
    let container = crafter.container();
    let data = crafter.data();
    crafter.set_slot_state(0, false);
    {
        let Ok(mut guard) = ContainerLockGuard::lock_all(&[&container]) else {
            panic!("crafter container should lock");
        };
        guard.set_item(
            container.container_id(),
            CRAFTER_SLOTS - 1,
            ItemStack::new(&vanilla_items::OAK_LOG),
        );
    }
    let player = TestPlayerBuilder::new(Arc::clone(world), "Crafter", 1).build();
    player.base().set_position_local(DVec3::new(0.5, 64.0, 0.5));
    let mut menu = crafter_menu(
        Arc::clone(&player.inventory),
        1,
        Arc::clone(&block_entity),
        container,
        data,
    );
    menu.on_open(&player);

    let Some(kind) = menu.kind().downcast_ref::<CrafterKind>() else {
        panic!("crafter menu kind");
    };
    let preview = kind.result_container.lock().get_item(0).clone();
    assert!(preview.is(&vanilla_items::OAK_PLANKS));
    assert_eq!(preview.count(), PLANKS_PER_LOG);

    menu.clicked(
        Click::Pickup {
            slot: RESULT_SLOT,
            button: MouseButton::Left,
        },
        &player,
    );
    assert!(menu.behavior().carried().is_empty());

    *menu.behavior_mut().carried_mut() = ItemStack::new(&vanilla_items::STONE);
    menu.clicked(
        Click::Pickup {
            slot: 0,
            button: MouseButton::Left,
        },
        &player,
    );
    assert!(
        menu.behavior().carried().is(&vanilla_items::STONE),
        "a disabled slot refuses the carried stack"
    );
}

#[test]
fn result_previews_map_extending_from_the_players_world() {
    init_globals();
    let fixture = fresh_test_world("crafter_menu_map_preview");
    let world = &fixture.world;
    insert_ready_full_chunk(world, ChunkPos::from_block_pos(POS));
    assert!(world.set_block(
        POS,
        vanilla_blocks::CRAFTER.default_state(),
        UpdateFlags::UPDATE_ALL
    ));
    let Some(block_entity) = world.get_block_entity(POS) else {
        panic!("crafter has no block entity");
    };
    let Some(crafter) = block_entity.downcast_ref::<CrafterBlockEntity>() else {
        panic!("block entity is not a crafter");
    };
    let container = crafter.container();
    let data = crafter.data();
    let map = MapItem::create(world, 0, 0, 0, true, false).expect("map storage");
    {
        let Ok(mut guard) = ContainerLockGuard::lock_all(&[&container]) else {
            panic!("crafter container should lock");
        };
        for slot in 0..CRAFTER_SLOTS {
            let stack = if slot == CRAFTER_SLOTS / 2 {
                map.clone()
            } else {
                ItemStack::new(&vanilla_items::PAPER)
            };
            guard.set_item(container.container_id(), slot, stack);
        }
    }
    let player = TestPlayerBuilder::new(Arc::clone(world), "Crafter", 1).build();
    let mut menu = crafter_menu(
        Arc::clone(&player.inventory),
        1,
        Arc::clone(&block_entity),
        container,
        data,
    );
    menu.on_open(&player);

    let Some(kind) = menu.kind().downcast_ref::<CrafterKind>() else {
        panic!("crafter menu kind");
    };
    let preview = kind.result_container.lock().get_item(0).clone();
    assert!(preview.is(&vanilla_items::FILLED_MAP));
    assert_eq!(preview.get(MAP_ID), map.get(MAP_ID));
    assert_eq!(
        preview.get(MAP_POST_PROCESSING),
        Some(&MapPostProcessing::Scale)
    );
}

/// A crafter at [`POS`] in a fresh world.
fn placed_crafter(key: &'static str) -> (TestWorld, SharedBlockEntity) {
    init_globals();
    let fixture = fresh_test_world(key);
    let world = &fixture.world;
    insert_ready_full_chunk(world, ChunkPos::from_block_pos(POS));
    assert!(world.set_block(
        POS,
        vanilla_blocks::CRAFTER.default_state(),
        UpdateFlags::UPDATE_ALL
    ));
    let Some(block_entity) = world.get_block_entity(POS) else {
        panic!("crafter has no block entity");
    };
    (fixture, block_entity)
}

/// An opened crafter menu over `crafter` for a new player named `name`.
fn open_crafter(
    world: &Arc<World>,
    crafter: &SharedBlockEntity,
    name: &str,
    entity_id: i32,
) -> (Arc<Player>, Menu) {
    let Some(entity) = crafter.downcast_ref::<CrafterBlockEntity>() else {
        panic!("block entity is not a crafter");
    };
    let player = TestPlayerBuilder::new(Arc::clone(world), name, entity_id).build();
    player.base().set_position_local(DVec3::new(0.5, 64.0, 0.5));
    let mut menu = crafter_menu(
        Arc::clone(&player.inventory),
        1,
        Arc::clone(crafter),
        entity.container(),
        entity.data(),
    );
    menu.on_open(&player);
    (player, menu)
}

fn preview(menu: &Menu) -> ItemStack {
    let Some(kind) = menu.kind().downcast_ref::<CrafterKind>() else {
        panic!("crafter menu kind");
    };
    kind.result_container.lock().get_item(0).clone()
}

// Vanilla `CrafterMenu` listens to its own slots, so automation filling the
// grid shows on the viewer's next `broadcastChanges`.
#[test]
fn a_hopper_filling_the_grid_updates_the_preview_on_the_next_broadcast() {
    let (fixture, crafter) = placed_crafter("crafter_menu_hopper");
    let world = &fixture.world;
    let hopper_pos = POS.above();
    assert!(world.set_block(
        hopper_pos,
        vanilla_blocks::HOPPER.default_state(),
        UpdateFlags::UPDATE_ALL
    ));
    let Some(hopper) = world.get_block_entity(hopper_pos) else {
        panic!("hopper has no block entity");
    };
    let Some(hopper_container) = hopper.container_ref() else {
        panic!("a hopper is a container");
    };
    {
        let Ok(mut guard) = ContainerLockGuard::lock_all(&[&hopper_container]) else {
            panic!("hopper container should lock");
        };
        guard.set_item(
            hopper_container.container_id(),
            0,
            ItemStack::new(&vanilla_items::OAK_LOG),
        );
    }
    let (player, mut menu) = open_crafter(world, &crafter, "Viewer", 1);
    assert!(preview(&menu).is_empty());

    hopper.tick(world);
    assert!(
        preview(&menu).is_empty(),
        "the hopper tells the menu nothing"
    );

    menu.broadcast_changes(&player);
    let planks = preview(&menu);
    assert!(planks.is(&vanilla_items::OAK_PLANKS));
    assert_eq!(planks.count(), PLANKS_PER_LOG);
}

#[test]
fn every_viewer_of_a_crafter_sees_its_grid_change() {
    let (fixture, crafter) = placed_crafter("crafter_menu_two_viewers");
    let world = &fixture.world;
    let (first, mut first_menu) = open_crafter(world, &crafter, "First", 1);
    let (second, mut second_menu) = open_crafter(world, &crafter, "Second", 2);

    *first_menu.behavior_mut().carried_mut() = ItemStack::new(&vanilla_items::OAK_LOG);
    first_menu.clicked(
        Click::Pickup {
            slot: 0,
            button: MouseButton::Left,
        },
        &first,
    );
    first_menu.broadcast_changes(&first);
    second_menu.broadcast_changes(&second);

    assert!(preview(&first_menu).is(&vanilla_items::OAK_PLANKS));
    assert!(preview(&second_menu).is(&vanilla_items::OAK_PLANKS));
}

// The map extending preview needs the map's saved data, which can appear without
// any slot changing. Vanilla only looks again once some menu slot differs, even a
// player inventory slot.
#[test]
fn the_preview_is_refreshed_only_when_a_menu_slot_changed() {
    let (fixture, crafter) = placed_crafter("crafter_menu_slot_listener");
    let world = &fixture.world;
    let existing = MapItem::create(world, 0, 0, 0, true, false).expect("map storage");
    let existing_id = *existing.get(MAP_ID).expect("a created map has an id");
    let mut pending = existing;
    pending.set(MAP_ID, MapId::new(existing_id.id() + 1));
    {
        let Some(entity) = crafter.downcast_ref::<CrafterBlockEntity>() else {
            panic!("block entity is not a crafter");
        };
        let container = entity.container();
        let Ok(mut guard) = ContainerLockGuard::lock_all(&[&container]) else {
            panic!("crafter container should lock");
        };
        for slot in 0..CRAFTER_SLOTS {
            let stack = if slot == CRAFTER_SLOTS / 2 {
                pending.clone()
            } else {
                ItemStack::new(&vanilla_items::PAPER)
            };
            guard.set_item(container.container_id(), slot, stack);
        }
    }
    let (player, mut menu) = open_crafter(world, &crafter, "Viewer", 1);
    assert!(preview(&menu).is_empty(), "the map has no saved data yet");

    let created = MapItem::create(world, 0, 0, 0, true, false).expect("map storage");
    assert_eq!(created.get(MAP_ID), pending.get(MAP_ID));
    menu.broadcast_changes(&player);
    assert!(preview(&menu).is_empty());

    player
        .inventory
        .lock()
        .set_item(0, ItemStack::new(&vanilla_items::STONE));
    menu.broadcast_changes(&player);
    assert_eq!(preview(&menu).get(MAP_ID), pending.get(MAP_ID));

    // A fully zoomed map no longer extends, but no slot changed since that broadcast.
    let Some(id) = pending.get(MAP_ID).copied() else {
        panic!("the pending map has an id");
    };
    let Some(storage) = world.map_data_storage() else {
        panic!("the world has map storage");
    };
    storage.set(
        id,
        MapItemSavedData::create_fresh(0.0, 0.0, MAX_SCALE, true, false, world.key.clone(), false),
    );
    menu.broadcast_changes(&player);
    assert_eq!(preview(&menu).get(MAP_ID), pending.get(MAP_ID));
}

// The player's tick and click handling broadcast an open crafter like vanilla's
// `broadcastChanges` and `broadcastFullState`, which run its slot listener.
#[test]
fn an_open_crafter_refreshes_its_preview_when_the_player_broadcasts() {
    let (fixture, crafter) = placed_crafter("crafter_menu_player_broadcasts");
    let world = &fixture.world;
    let Some(entity) = crafter.downcast_ref::<CrafterBlockEntity>() else {
        panic!("block entity is not a crafter");
    };
    let (container, data) = (entity.container(), entity.data());
    let player = TestPlayerBuilder::new(Arc::clone(world), "Viewer", 1).build();
    player.base().set_position_local(DVec3::new(0.5, 64.0, 0.5));
    let preview_container = Arc::new(SyncMutex::new(None));
    let opened = Arc::clone(&preview_container);
    let menu_container = container.clone();
    player.open_menu("Crafter", move |context| {
        let menu = crafter_menu(
            Arc::clone(&context.player.inventory),
            context.container_id,
            crafter,
            menu_container,
            data,
        );
        let Some(kind) = menu.kind().downcast_ref::<CrafterKind>() else {
            panic!("crafter menu kind");
        };
        *opened.lock() = Some((context.container_id, Arc::clone(&kind.result_container)));
        menu
    });
    let Some((container_id, result)) = preview_container.lock().clone() else {
        panic!("the crafter menu opened");
    };
    let set_grid = |stack: ItemStack| {
        let Ok(mut guard) = ContainerLockGuard::lock_all(&[&container]) else {
            panic!("crafter container should lock");
        };
        guard.set_item(container.container_id(), 0, stack);
    };

    let click = |state_id| {
        player.handle_container_click(SContainerClick {
            container_id: i32::from(container_id),
            state_id,
            slot_num: RESULT_SLOT as i16,
            button_num: 0,
            click_type: ClickType::Pickup,
            changed_slots: FxHashMap::default(),
            carried_item: HashedStack::Empty,
        });
    };

    set_grid(ItemStack::new(&vanilla_items::OAK_LOG));
    click(OPENED_STATE_ID);
    assert!(result.lock().get_item(0).is(&vanilla_items::OAK_PLANKS));

    set_grid(ItemStack::empty());
    player.tick_open_menu();
    player.broadcast_inventory_changes();
    assert!(result.lock().get_item(0).is_empty());

    set_grid(ItemStack::new(&vanilla_items::OAK_LOG));
    click(STALE_STATE_ID);
    assert!(result.lock().get_item(0).is(&vanilla_items::OAK_PLANKS));
}
