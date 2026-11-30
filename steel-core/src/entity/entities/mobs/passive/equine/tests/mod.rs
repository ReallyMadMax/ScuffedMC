//! The horse family: taming, equipment, the mount menu, riding, feeding, breeding,
//! saving and spawning.

mod attributes;
mod breeding;
mod equipment;
mod feeding;
mod llama;
mod menu;
mod riding;
mod saving;
mod taming;
mod undead;

use std::io::Cursor;
use std::sync::{Arc, Weak};

use glam::DVec3;
use simdnbt::borrow::read_compound;
use simdnbt::owned::NbtCompound;
use steel_protocol::packet_traits::{CompressionInfo, EncodedPacket};
use steel_registry::entity_type::EntityTypeRef;
use steel_registry::item_stack::ItemStack;
use steel_registry::{init_vanilla_registry, vanilla_blocks};
use steel_utils::codec::VarInt;
use steel_utils::locks::SyncMutex;
use steel_utils::serial::ReadFrom as _;
use steel_utils::types::{InteractionHand, UpdateFlags};
use steel_utils::{BlockPos, ChunkPos};
use text_components::TextComponent;

use crate::behavior::{InteractionResult, init_behaviors};
use crate::block_entity::init_block_entities;
use crate::entity::{
    AbstractHorse, Entity, LivingEntity, SharedEntity, init_entities, next_entity_id,
};
use crate::player::connection::NetworkConnection;
use crate::player::{Player, PlayerConnection, ResetReason};
use crate::test_support::{
    TestPlayerBuilder, TestWorld, advance_test_game_time_to, fresh_test_world,
    insert_ready_full_chunk,
};
use crate::world::World;

/// The grass floor's top layer; mounts stand one block above it.
const FLOOR_Y: i32 = 63;
/// The loaded chunks span this many chunks out from chunk (0, 0).
const CHUNK_RADIUS: i32 = 1;
const FIELD_MIN: i32 = -16 * CHUNK_RADIUS;
const FIELD_MAX: i32 = 16 * (CHUNK_RADIUS + 1) - 1;
/// Glass walls this tall fence the field in.
const WALL_HEIGHT: i32 = 3;

fn init() {
    init_vanilla_registry();
    init_behaviors();
    init_block_entities();
    init_entities();
}

/// A loaded, glass-walled grass field whose top is at [`FLOOR_Y`].
fn field(key: &'static str) -> TestWorld {
    init();
    let fixture = fresh_test_world(key);
    let world = &fixture.world;
    for chunk_x in -CHUNK_RADIUS..=CHUNK_RADIUS {
        for chunk_z in -CHUNK_RADIUS..=CHUNK_RADIUS {
            insert_ready_full_chunk(world, ChunkPos::new(chunk_x, chunk_z));
        }
    }
    for x in FIELD_MIN..=FIELD_MAX {
        for z in FIELD_MIN..=FIELD_MAX {
            assert!(world.set_block(
                BlockPos::new(x, FLOOR_Y, z),
                vanilla_blocks::GRASS_BLOCK.default_state(),
                UpdateFlags::UPDATE_CLIENTS
            ));
            if x == FIELD_MIN || x == FIELD_MAX || z == FIELD_MIN || z == FIELD_MAX {
                for y in FLOOR_Y + 1..=FLOOR_Y + WALL_HEIGHT {
                    assert!(world.set_block(
                        BlockPos::new(x, y, z),
                        vanilla_blocks::GLASS.default_state(),
                        UpdateFlags::UPDATE_CLIENTS
                    ));
                }
            }
        }
    }
    fixture
}

/// Standing on the floor at block column `x`, `z`.
fn on_floor(x: i32, z: i32) -> DVec3 {
    DVec3::new(
        f64::from(x) + 0.5,
        f64::from(FLOOR_Y + 1),
        f64::from(z) + 0.5,
    )
}

/// A concrete mob constructor, like `HorseEntity::new`.
type Constructor<T> = fn(EntityTypeRef, i32, DVec3, Weak<World>) -> T;

/// Adds a fresh `entity_type` mob built by `new` at `position`.
fn spawn<T: Entity + 'static>(
    world: &Arc<World>,
    new: Constructor<T>,
    entity_type: EntityTypeRef,
    position: DVec3,
) -> Arc<T> {
    let mob = Arc::new(new(
        entity_type,
        next_entity_id(),
        position,
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<T>::clone(&mob))
        .expect("the mob attaches to the loaded chunk");
    mob
}

/// Advances the clock once and ticks every mob, as the world's entity tick does.
fn tick(world: &World, mobs: &[SharedEntity]) {
    advance_test_game_time_to(world, world.game_time() + 1);
    for mob in mobs {
        mob.advance_tick_count();
        Arc::clone(mob).tick();
    }
}

/// Ticks `mobs` until `done` holds, returning whether it did within `max_ticks`.
fn tick_until(
    world: &World,
    mobs: &[SharedEntity],
    max_ticks: usize,
    mut done: impl FnMut() -> bool,
) -> bool {
    (0..max_ticks).any(|_| {
        tick(world, mobs);
        done()
    })
}

fn shared<E: Entity + 'static>(entity: &Arc<E>) -> SharedEntity {
    Arc::<E>::clone(entity)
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
fn spawn_player(world: &Arc<World>, name: &str, position: DVec3) -> (Arc<Player>, Packets) {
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

/// The bodies (after the id) of the packets with `id` among `packets`.
fn packet_bodies(packets: &Packets, id: i32) -> Vec<Vec<u8>> {
    packets
        .lock()
        .iter()
        .filter_map(|packet| {
            let mut cursor = Cursor::new(packet.encoded_data.as_slice());
            VarInt::read(&mut cursor).ok()?;
            if VarInt::read(&mut cursor).ok()?.0 != id {
                return None;
            }
            let start = cursor.position() as usize;
            Some(packet.encoded_data.as_slice()[start..].to_vec())
        })
        .collect()
}

fn hold(player: &Player, item: ItemStack) {
    player
        .inventory
        .lock()
        .set_item_in_hand(InteractionHand::MainHand, item);
}

fn held(player: &Player) -> ItemStack {
    player
        .inventory
        .lock()
        .get_item_in_hand(InteractionHand::MainHand)
        .clone()
}

fn interact(player: &Player, mob: &dyn Entity) -> InteractionResult {
    player.interact_on(mob, InteractionHand::MainHand, DVec3::ZERO)
}

/// Mounts `player` on `mount` directly.
fn ride(player: &Player, mount: &SharedEntity) {
    assert!(player.start_riding(mount), "the player mounts");
}

/// Saves `mob` the way the chunk saver does.
fn save(mob: &dyn LivingEntity) -> NbtCompound {
    let mut nbt = NbtCompound::new();
    mob.save_persistent_living_data(&mut nbt);
    mob.save_additional(&mut nbt);
    nbt
}

/// Loads `nbt` into a fresh `entity_type` mob built by `new`, outside any world.
fn reload<T: LivingEntity + 'static>(
    world: &Arc<World>,
    new: Constructor<T>,
    entity_type: EntityTypeRef,
    nbt: &NbtCompound,
) -> T {
    let mut bytes = Vec::new();
    nbt.write(&mut bytes);
    let borrowed = read_compound(&mut Cursor::new(&bytes))
        .unwrap_or_else(|error| panic!("saved NBT reborrows: {error}"));
    let loaded = new(
        entity_type,
        next_entity_id(),
        DVec3::ZERO,
        Arc::downgrade(world),
    );
    LivingEntity::load_persistent_living_data(&loaded, (&borrowed).into());
    loaded.load_additional((&borrowed).into());
    loaded
}

/// Makes `horse` a tamed adult at full health, ready to ride and breed.
fn tame(horse: &dyn AbstractHorse) {
    horse.set_tamed(true);
    horse.set_age(0);
    horse.set_health(horse.get_max_health());
}
