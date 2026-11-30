//! Wolves: taming, sitting, collars, armor, breeding, saving, spawning and their AI.

mod ai;
mod armor;
mod core;

use std::io::Cursor;
use std::ops::RangeInclusive;
use std::sync::Arc;

use glam::DVec3;
use simdnbt::borrow::read_compound;
use simdnbt::owned::NbtCompound;
use steel_protocol::packet_traits::{CompressionInfo, EncodedPacket};
use steel_registry::biome::BiomeRef;
use steel_registry::blocks::BlockRef;
use steel_registry::item_stack::ItemStack;
use steel_registry::items::ItemRef;
use steel_registry::{init_vanilla_registry, vanilla_blocks, vanilla_entities};
use steel_utils::codec::VarInt;
use steel_utils::locks::SyncMutex;
use steel_utils::serial::ReadFrom as _;
use steel_utils::types::{InteractionHand, UpdateFlags};
use steel_utils::{BlockPos, ChunkPos};
use text_components::TextComponent;

use super::WolfEntity;
use crate::behavior::init_behaviors;
use crate::entity::{
    Entity, SharedEntity, TamableAnimal, init_entities, next_entity_id,
    snapshot_old_pos_and_rot_for_tick,
};
use crate::player::connection::NetworkConnection;
use crate::player::{Player, PlayerConnection, ResetReason};
use crate::test_support::{
    TestPlayerBuilder, TestWorld, advance_test_game_time_to, fresh_test_world,
    insert_ready_full_chunk_with_biome,
};
use crate::world::World;

/// The top of the meadow's floor; wolves stand one block above it.
const FLOOR_Y: i32 = 63;
/// The meadow spans these chunks on both axes...
const MEADOW_CHUNKS: RangeInclusive<i32> = -2..=2;
/// ...walled in by stone this tall at its edges, out of reach of unloaded chunks.
const WALL_HEIGHT: i32 = 3;

fn init() {
    init_vanilla_registry();
    init_behaviors();
    init_entities();
}

fn set(world: &Arc<World>, pos: BlockPos, block: BlockRef) {
    assert!(world.set_block(pos, block.default_state(), UpdateFlags::UPDATE_ALL));
}

/// A walled grass meadow of `biome` across [`MEADOW_CHUNKS`].
fn meadow(key: &'static str, biome: BiomeRef) -> TestWorld {
    init();
    let fixture = fresh_test_world(key);
    let world = &fixture.world;
    for chunk_x in MEADOW_CHUNKS {
        for chunk_z in MEADOW_CHUNKS {
            insert_ready_full_chunk_with_biome(world, ChunkPos::new(chunk_x, chunk_z), biome);
        }
    }
    let min = MEADOW_CHUNKS.start() * 16;
    let max = (MEADOW_CHUNKS.end() + 1) * 16 - 1;
    for x in min..=max {
        for z in min..=max {
            set(
                world,
                BlockPos::new(x, FLOOR_Y, z),
                &vanilla_blocks::GRASS_BLOCK,
            );
            if x == min || x == max || z == min || z == max {
                for y in 1..=WALL_HEIGHT {
                    set(
                        world,
                        BlockPos::new(x, FLOOR_Y + y, z),
                        &vanilla_blocks::STONE,
                    );
                }
            }
        }
    }
    fixture
}

/// Standing on the meadow at block column `x`, `z`.
fn on_floor(x: i32, z: i32) -> DVec3 {
    DVec3::new(
        f64::from(x) + 0.5,
        f64::from(FLOOR_Y + 1),
        f64::from(z) + 0.5,
    )
}

/// Adds a fresh adult wolf at `position`.
fn wolf(world: &Arc<World>, position: DVec3) -> Arc<WolfEntity> {
    let wolf = Arc::new(WolfEntity::new(
        &vanilla_entities::WOLF,
        next_entity_id(),
        position,
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<WolfEntity>::clone(&wolf))
        .expect("the wolf attaches to the loaded chunk");
    wolf
}

/// Adds a wolf at `position` tamed by `owner`, standing.
fn tamed_wolf(world: &Arc<World>, position: DVec3, owner: &Player) -> Arc<WolfEntity> {
    let wolf = wolf(world, position);
    wolf.tame(owner);
    wolf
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

/// A survival player named `name` at `position`, recording the packets it is sent.
fn recorded_player(world: &Arc<World>, name: &str, position: DVec3) -> (Arc<Player>, Packets) {
    let packets = Packets::default();
    let connection = Arc::new(PlayerConnection::Other(Box::new(RecordingConnection {
        packets: Arc::clone(&packets),
    })));
    let player = TestPlayerBuilder::new(Arc::clone(world), name, next_entity_id())
        .connection(connection)
        .build();
    player.set_client_loaded(true);
    assert!(player.try_set_position(position).is_ok());
    assert!(world.add_player(Arc::clone(&player), ResetReason::InitialJoin));
    packets.lock().clear();
    (player, packets)
}

fn spawn_player(world: &Arc<World>, name: &str, position: DVec3) -> Arc<Player> {
    recorded_player(world, name, position).0
}

/// How many packets of id `id` were sent.
fn count_packets(packets: &Packets, id: i32) -> usize {
    packets
        .lock()
        .iter()
        .filter(|packet| {
            let mut cursor = Cursor::new(packet.encoded_data.as_slice());
            VarInt::read(&mut cursor).is_ok()
                && VarInt::read(&mut cursor).is_ok_and(|packet_id| packet_id.0 == id)
        })
        .count()
}

fn hold(player: &Player, item: ItemRef, count: i32) {
    player.inventory.lock().set_item_in_hand(
        InteractionHand::MainHand,
        ItemStack::with_count(item, count),
    );
}

fn held(player: &Player) -> ItemStack {
    let inventory = player.inventory.lock();
    let item = inventory.get_item_in_hand(InteractionHand::MainHand);
    item.copy_with_count(item.count())
}

/// Advances the clock and ticks `entities` once, as the world's entity tick does: a
/// despawn check (which also resets the idle time near players), then the tick.
fn tick(world: &World, entities: &[SharedEntity]) {
    advance_test_game_time_to(world, world.game_time() + 1);
    for entity in entities {
        if entity.is_removed() {
            continue;
        }
        entity.check_despawn();
        snapshot_old_pos_and_rot_for_tick(entity.as_ref());
        entity.advance_tick_count();
        Arc::clone(entity).tick();
    }
}

/// Ticks `entities` until `done` holds, returning whether it did within `max_ticks`.
fn tick_until(
    world: &World,
    entities: &[SharedEntity],
    max_ticks: usize,
    mut done: impl FnMut() -> bool,
) -> bool {
    (0..max_ticks).any(|_| {
        tick(world, entities);
        done()
    })
}

fn shared<E: Entity + 'static>(entity: &Arc<E>) -> SharedEntity {
    Arc::<E>::clone(entity)
}

/// Saves `entity` and loads the saved NBT into `into`, returning the NBT.
fn save_and_load(entity: &dyn Entity, into: &dyn Entity) -> NbtCompound {
    let mut nbt = NbtCompound::new();
    entity.save_additional(&mut nbt);
    load(into, &nbt);
    nbt
}

fn load(into: &dyn Entity, nbt: &NbtCompound) {
    let mut bytes = Vec::new();
    nbt.write(&mut bytes);
    let borrowed = read_compound(&mut Cursor::new(&bytes))
        .unwrap_or_else(|error| panic!("saved NBT reborrows: {error}"));
    into.load_additional((&borrowed).into());
}
