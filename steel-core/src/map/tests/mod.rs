//! Filled maps: storage, the color scan, markers, the map items, item frames and crafting.

mod cartography;
mod chunk_loading;
mod crafting;
mod decorations;
mod frames;
mod items;
mod scan;
mod storage;

use std::io::Cursor;
use std::sync::Arc;

use glam::DVec3;
use steel_protocol::packet_traits::{CompressionInfo, EncodedPacket};
use steel_registry::data_components::components::MapId;
use steel_registry::data_components::vanilla_components::MAP_ID;
use steel_registry::item_stack::ItemStack;
use steel_registry::packets::play::{C_MAP_ITEM_DATA, C_SOUND};
use steel_registry::{init_vanilla_registry, vanilla_blocks};
use steel_utils::codec::VarInt;
use steel_utils::locks::SyncMutex;
use steel_utils::serial::ReadFrom as _;
use steel_utils::types::UpdateFlags;
use steel_utils::{BlockPos, BlockStateId, ChunkPos};
use text_components::TextComponent;

use super::SharedMapData;
use crate::behavior::init_behaviors;
use crate::behavior::items::MapItem;
use crate::block_entity::init_block_entities;
use crate::entity::{Entity as _, init_entities, next_entity_id};
use crate::inventory::click::{Click, MouseButton};
use crate::inventory::menu::Menu;
use crate::player::connection::NetworkConnection;
use crate::player::{Player, PlayerConnection, ResetReason};
use crate::test_support::{
    TestPlayerBuilder, TestWorld, fresh_test_world, insert_ready_full_chunk,
};
use crate::world::World;

/// The stone floor's top layer.
const FLOOR_Y: i32 = 63;

fn init() {
    init_vanilla_registry();
    init_behaviors();
    init_block_entities();
    init_entities();
}

/// A world whose chunks within `chunk_radius` of chunk (0, 0) are loaded.
fn loaded_world(key: &'static str, chunk_radius: i32) -> TestWorld {
    init();
    let fixture = fresh_test_world(key);
    for chunk_x in -chunk_radius..=chunk_radius {
        for chunk_z in -chunk_radius..=chunk_radius {
            insert_ready_full_chunk(&fixture.world, ChunkPos::new(chunk_x, chunk_z));
        }
    }
    fixture
}

/// Floors chunk `chunk` with stone at [`FLOOR_Y`].
fn floor_chunk(world: &Arc<World>, chunk: ChunkPos) {
    for x in 0..16 {
        for z in 0..16 {
            set(
                world,
                BlockPos::new(chunk.0.x * 16 + x, FLOOR_Y, chunk.0.y * 16 + z),
                vanilla_blocks::STONE.default_state(),
            );
        }
    }
}

fn set(world: &Arc<World>, pos: BlockPos, state: BlockStateId) {
    assert!(world.set_block(pos, state, UpdateFlags::UPDATE_NONE));
}

/// Packets sent to a test player.
type Packets = Arc<SyncMutex<Vec<EncodedPacket>>>;

struct RecordingConnection {
    packets: Packets,
}

impl NetworkConnection for RecordingConnection {
    fn compression(&self) -> Option<CompressionInfo> {
        None
    }

    fn send_encoded(&self, packet: EncodedPacket) {
        self.packets.lock().push(packet);
    }

    fn send_encoded_bundle(&self, packets: Vec<EncodedPacket>) {
        self.packets.lock().extend(packets);
    }

    fn disconnect_with_reason(&self, _reason: TextComponent) {}

    fn tick(&self) {}

    fn latency(&self) -> i32 {
        0
    }

    fn close(&self) {}

    fn closed(&self) -> bool {
        false
    }
}

/// A player standing at `position` in `world`, recording the packets it is sent.
fn player_at(world: &Arc<World>, name: &str, position: DVec3) -> (Arc<Player>, Packets) {
    let packets = Packets::default();
    let connection = Arc::new(PlayerConnection::Other(Box::new(RecordingConnection {
        packets: Arc::clone(&packets),
    })));
    let player = TestPlayerBuilder::new(Arc::clone(world), name, next_entity_id())
        .connection(connection)
        .build();
    player
        .try_set_position(position)
        .expect("the test player moves into a loaded chunk");
    assert!(world.add_player(Arc::clone(&player), ResetReason::InitialJoin));
    packets.lock().clear();
    (player, packets)
}

/// A filled map of a new scale-`scale` map of `world` around (`x`, `z`).
fn new_map(world: &World, x: i32, z: i32, scale: u8) -> (MapId, SharedMapData, ItemStack) {
    let stack =
        MapItem::create(world, x, z, scale, true, false).expect("the world has map storage");
    let id = *stack.get(MAP_ID).expect("a created map has an id");
    let data = world.get_map_data(id).expect("a created map is stored");
    (id, data, stack)
}

/// Puts `stack` in menu slot `slot` with a click, as a player would.
fn place(menu: &mut Menu, player: &Player, slot: usize, stack: ItemStack) {
    *menu.behavior_mut().carried_mut() = stack;
    menu.clicked(
        Click::Pickup {
            slot,
            button: MouseButton::Left,
        },
        player,
    );
    assert!(menu.behavior().carried().is_empty(), "slot {slot} took it");
}

/// Swaps `stack` into occupied slot `slot` with a click and discards what it held.
fn replace(menu: &mut Menu, player: &Player, slot: usize, stack: ItemStack) {
    *menu.behavior_mut().carried_mut() = stack;
    menu.clicked(
        Click::Pickup {
            slot,
            button: MouseButton::Left,
        },
        player,
    );
    *menu.behavior_mut().carried_mut() = ItemStack::empty();
}

/// Replaces what menu slot `slot` holds without telling the menu, like vanilla
/// code that changes a stack in place.
fn set_silently(menu: &Menu, slot: usize, stack: ItemStack) {
    let mut guard = menu
        .behavior()
        .lock_all_containers()
        .expect("menu containers lock");
    *menu.behavior().slots()[slot].get_item_mut(&mut guard) = stack;
}

fn slot_item(menu: &Menu, slot: usize) -> ItemStack {
    let guard = menu
        .behavior()
        .lock_all_containers()
        .expect("menu containers lock");
    menu.behavior().slots()[slot].get_item(&guard).clone()
}

/// The sound event ids of the sound packets in `packets`.
fn sound_ids(packets: &Packets) -> Vec<i32> {
    packets
        .lock()
        .iter()
        .filter_map(|packet| {
            let mut cursor = Cursor::new(packet.encoded_data.as_slice());
            VarInt::read(&mut cursor).ok()?;
            if VarInt::read(&mut cursor).ok()?.0 != C_SOUND {
                return None;
            }
            // Registry sound holders are written as their id plus one.
            Some(VarInt::read(&mut cursor).ok()?.0 - 1)
        })
        .collect()
}

/// The parts of a map update packet the tests look at.
#[derive(Debug, PartialEq, Eq)]
struct MapUpdate {
    map_id: i32,
    scale: i8,
    locked: bool,
    decoration_count: Option<i32>,
    /// Start x, start y, width and height of the color patch.
    patch: Option<(u8, u8, u8, u8)>,
}

/// Decodes the map updates among `packets`; decorations must be unnamed.
fn map_updates(packets: &Packets) -> Vec<MapUpdate> {
    packets
        .lock()
        .iter()
        .filter_map(|packet| {
            let mut cursor = Cursor::new(packet.encoded_data.as_slice());
            VarInt::read(&mut cursor).ok()?;
            if VarInt::read(&mut cursor).ok()?.0 != C_MAP_ITEM_DATA {
                return None;
            }
            let map_id = VarInt::read(&mut cursor).ok()?.0;
            let scale = i8::read(&mut cursor).ok()?;
            let locked = bool::read(&mut cursor).ok()?;
            let decoration_count = if bool::read(&mut cursor).ok()? {
                let count = VarInt::read(&mut cursor).ok()?.0;
                for _ in 0..count {
                    VarInt::read(&mut cursor).ok()?;
                    let _ = [
                        i8::read(&mut cursor).ok()?,
                        i8::read(&mut cursor).ok()?,
                        i8::read(&mut cursor).ok()?,
                    ];
                    assert!(!bool::read(&mut cursor).ok()?, "names are not decoded");
                }
                Some(count)
            } else {
                None
            };
            let width = u8::read(&mut cursor).ok()?;
            let patch = (width > 0).then(|| {
                let height = u8::read(&mut cursor).ok()?;
                let start_x = u8::read(&mut cursor).ok()?;
                let start_y = u8::read(&mut cursor).ok()?;
                Some((start_x, start_y, width, height))
            });
            Some(MapUpdate {
                map_id,
                scale,
                locked,
                decoration_count,
                patch: patch.flatten(),
            })
        })
        .collect()
}
