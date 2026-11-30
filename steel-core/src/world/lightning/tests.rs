//! Natural strike chance, lightning-rod targeting and trap bolts.

use std::convert::Infallible;
use std::sync::Arc;

use glam::DVec3;
use rand::TryRng;
use steel_registry::biome::BiomeRef;
use steel_registry::blocks::BlockRef;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::{BlockStateProperties, Direction};
use steel_registry::{init_vanilla_registry, vanilla_biomes, vanilla_blocks, vanilla_entities};
use steel_utils::types::UpdateFlags;
use steel_utils::{BlockPos, ChunkPos, Downcast as _, WorldAabb};

use crate::behavior::init_behaviors;
use crate::block_entity::init_block_entities;
use crate::entity::entities::{CowEntity, LightningBoltEntity, MarkerEntity, SkeletonHorseEntity};
use crate::entity::{Entity, SharedEntity, init_entities, next_entity_id};
use crate::test_support::{TestWorld, fresh_test_world, insert_ready_full_chunk_with_biome};
use crate::world::World;

/// The floor's top layer.
const FLOOR_Y: i32 = 63;
/// The loaded floor spans this many chunks out from chunk (0, 0).
const CHUNK_RADIUS: i32 = 1;
const FIELD_MIN: i32 = -16 * CHUNK_RADIUS;
const FIELD_MAX: i32 = 16 * (CHUNK_RADIUS + 1) - 1;
/// The column every target search in these tests starts from.
const SEARCH_FROM: BlockPos = BlockPos::new(0, 0, 0);
/// Where the search starts once raised to the floor's motion-blocking height.
const SEARCH_CENTER: BlockPos = BlockPos::new(0, FLOOR_Y + 1, 0);
/// Vanilla's lightning-rod search radius, in blocks.
const ROD_SEARCH_RADIUS: i32 = 128;
/// The chunk holding the rods placed at the edge of the search radius.
const FAR_CHUNK: ChunkPos = ChunkPos::new(8, 0);

/// Rolls the smallest value of every range, so every vanilla chance succeeds.
struct ZeroRng;

impl TryRng for ZeroRng {
    type Error = Infallible;

    fn try_next_u32(&mut self) -> Result<u32, Self::Error> {
        Ok(0)
    }

    fn try_next_u64(&mut self) -> Result<u64, Self::Error> {
        Ok(0)
    }

    fn try_fill_bytes(&mut self, dst: &mut [u8]) -> Result<(), Self::Error> {
        dst.fill(0);
        Ok(())
    }
}

/// A loaded plains stone field whose top is at [`FLOOR_Y`].
fn field(key: &'static str) -> TestWorld {
    field_in(key, &vanilla_biomes::PLAINS)
}

/// A loaded stone field in `biome` whose top is at [`FLOOR_Y`].
fn field_in(key: &'static str, biome: BiomeRef) -> TestWorld {
    init_vanilla_registry();
    init_behaviors();
    init_block_entities();
    init_entities();
    let fixture = fresh_test_world(key);
    let world = &fixture.world;
    for chunk_x in -CHUNK_RADIUS..=CHUNK_RADIUS {
        for chunk_z in -CHUNK_RADIUS..=CHUNK_RADIUS {
            insert_ready_full_chunk_with_biome(world, ChunkPos::new(chunk_x, chunk_z), biome);
        }
    }
    for x in FIELD_MIN..=FIELD_MAX {
        for z in FIELD_MIN..=FIELD_MAX {
            assert!(world.set_block(
                BlockPos::new(x, FLOOR_Y, z),
                vanilla_blocks::STONE.default_state(),
                UpdateFlags::UPDATE_CLIENTS
            ));
        }
    }
    settle_light(world);
    fixture
}

/// Drains the queued light updates, as the world tick loop does.
fn settle_light(world: &Arc<World>) {
    world.chunk_map.broadcast_changed_chunks();
}

fn thunderstorm(world: &World) {
    let mut weather = world.weather.lock();
    weather.rain_level = 1.0;
    weather.thunder_level = 1.0;
}

fn set(world: &Arc<World>, pos: BlockPos, block: BlockRef) {
    assert!(world.set_block(pos, block.default_state(), UpdateFlags::UPDATE_ALL));
}

/// Places an upright lightning rod on the floor at column `(x, z)`.
fn rod_at(world: &Arc<World>, x: i32, z: i32) -> BlockPos {
    let pos = BlockPos::new(x, FLOOR_Y + 1, z);
    assert!(
        world.set_block(
            pos,
            vanilla_blocks::LIGHTNING_ROD
                .default_state()
                .set_value(&BlockStateProperties::FACING, Direction::Up),
            UpdateFlags::UPDATE_ALL
        )
    );
    pos
}

fn spawn_cow(world: &Arc<World>, position: DVec3) -> Arc<CowEntity> {
    let cow = Arc::new(CowEntity::new(
        &vanilla_entities::COW,
        next_entity_id(),
        position,
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<CowEntity>::clone(&cow))
        .expect("the cow attaches to the loaded chunk");
    cow
}

/// Every lightning bolt in the loaded field.
fn bolts(world: &World) -> Vec<SharedEntity> {
    let field = WorldAabb::new(
        f64::from(FIELD_MIN),
        f64::from(world.get_min_y()),
        f64::from(FIELD_MIN),
        f64::from(FIELD_MAX + 1),
        f64::from(world.get_max_y() + 1),
        f64::from(FIELD_MAX + 1),
    );
    world.get_entities_in_aabb_matching(&field, |entity| {
        entity.entity_type() == &vanilla_entities::LIGHTNING_BOLT
    })
}

#[test]
fn natural_lightning_targets_the_closest_rod_on_the_surface() {
    let fixture = field("lightning_closest_rod");
    let world = &fixture.world;
    rod_at(world, 20, 0);
    let closest = rod_at(world, 10, 0);

    assert_eq!(
        world.find_lightning_target_around(SEARCH_FROM, &mut ZeroRng),
        closest.above()
    );
}

#[test]
fn natural_lightning_ignores_a_covered_rod() {
    let fixture = field("lightning_covered_rod");
    let world = &fixture.world;
    let open = rod_at(world, 20, 0);
    let covered = rod_at(world, 10, 0);
    set(world, covered.above(), &vanilla_blocks::STONE);

    assert_eq!(
        world.find_lightning_target_around(SEARCH_FROM, &mut ZeroRng),
        open.above()
    );
}

#[test]
fn natural_lightning_reaches_rods_exactly_at_its_search_radius() {
    let fixture = field("lightning_rod_radius");
    let world = &fixture.world;
    insert_ready_full_chunk_with_biome(world, FAR_CHUNK, &vanilla_biomes::PLAINS);
    rod_at(world, ROD_SEARCH_RADIUS + 1, 0);

    assert_eq!(
        world.find_lightning_target_around(SEARCH_FROM, &mut ZeroRng),
        SEARCH_CENTER
    );

    let edge = rod_at(world, ROD_SEARCH_RADIUS, 0);
    assert_eq!(
        world.find_lightning_target_around(SEARCH_FROM, &mut ZeroRng),
        edge.above()
    );
}

#[test]
fn natural_lightning_without_a_rod_strikes_a_living_entity_under_open_sky() {
    let fixture = field("lightning_living_target");
    let world = &fixture.world;
    let cow = spawn_cow(world, DVec3::new(3.5, f64::from(FLOOR_Y + 1), 3.5));

    assert_eq!(
        world.find_lightning_target_around(SEARCH_FROM, &mut ZeroRng),
        cow.block_position()
    );
}

#[test]
fn natural_lightning_skips_a_sheltered_entity() {
    let fixture = field("lightning_sheltered_target");
    let world = &fixture.world;
    let cow = spawn_cow(world, DVec3::new(3.5, f64::from(FLOOR_Y + 1), 3.5));
    set(
        world,
        cow.block_position().above_n(3),
        &vanilla_blocks::STONE,
    );
    settle_light(world);

    assert_eq!(
        world.find_lightning_target_around(SEARCH_FROM, &mut ZeroRng),
        SEARCH_CENTER
    );
}

#[test]
fn natural_lightning_ignores_non_living_entities() {
    let fixture = field("lightning_non_living_target");
    let world = &fixture.world;
    let marker: SharedEntity = Arc::new(MarkerEntity::new(
        &vanilla_entities::MARKER,
        next_entity_id(),
        DVec3::new(3.5, f64::from(FLOOR_Y + 1), 3.5),
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(marker)
        .expect("the marker attaches to the loaded chunk");

    assert_eq!(
        world.find_lightning_target_around(SEARCH_FROM, &mut ZeroRng),
        SEARCH_CENTER
    );
}

#[test]
fn a_thunderstorm_strikes_the_rod_in_range() {
    let fixture = field("lightning_storm_rod");
    let world = &fixture.world;
    thunderstorm(world);
    let rod = rod_at(world, 10, 0);
    settle_light(world);

    world.tick_thunder(ChunkPos::new(0, 0), &mut ZeroRng);

    let bolts = bolts(world);
    assert_eq!(bolts.len(), 1);
    let bolt = &bolts[0];
    assert_eq!(bolt.position(), rod.above().get_bottom_center());
    let Some(bolt) = bolt.as_ref().downcast_ref::<LightningBoltEntity>() else {
        panic!("a natural strike spawns a lightning bolt");
    };
    // A rod below the strike rules out the skeleton trap.
    assert!(!bolt.is_visual_only());
}

#[test]
fn a_skeleton_trap_strike_is_visual_only() {
    let fixture = field("lightning_storm_trap");
    let world = &fixture.world;
    thunderstorm(world);

    world.tick_thunder(ChunkPos::new(0, 0), &mut ZeroRng);

    let bolts = bolts(world);
    assert_eq!(bolts.len(), 1);
    let Some(bolt) = bolts[0].as_ref().downcast_ref::<LightningBoltEntity>() else {
        panic!("a natural strike spawns a lightning bolt");
    };
    assert!(bolt.is_visual_only());
}

#[test]
fn a_skeleton_trap_strike_leaves_a_trap_horse_at_the_strike() {
    let fixture = field("lightning_storm_trap_horse");
    let world = &fixture.world;
    thunderstorm(world);

    world.tick_thunder(ChunkPos::new(0, 0), &mut ZeroRng);

    let bolt_pos = bolts(world)[0].position();
    let horses = world.get_entities_in_aabb_matching(
        &WorldAabb::new(
            f64::from(FIELD_MIN),
            f64::from(world.get_min_y()),
            f64::from(FIELD_MIN),
            f64::from(FIELD_MAX + 1),
            f64::from(world.get_max_y() + 1),
            f64::from(FIELD_MAX + 1),
        ),
        |entity| entity.entity_type() == &vanilla_entities::SKELETON_HORSE,
    );
    assert_eq!(horses.len(), 1, "a trap strike brings a skeleton horse");
    let Some(horse) = horses[0].as_ref().downcast_ref::<SkeletonHorseEntity>() else {
        panic!("the trap horse is a skeleton horse");
    };
    assert!(horse.is_trap());
    assert_eq!(
        horse.block_position(),
        BlockPos::containing(bolt_pos.x, bolt_pos.y, bolt_pos.z),
        "it stands at the block corner of the struck block"
    );
}

#[test]
fn clear_skies_never_strike() {
    let fixture = field("lightning_clear_skies");
    let world = &fixture.world;
    rod_at(world, 10, 0);

    world.tick_thunder(ChunkPos::new(0, 0), &mut ZeroRng);

    assert!(bolts(world).is_empty());
}

#[test]
fn rain_without_thunder_never_strikes() {
    let fixture = field("lightning_rain_only");
    let world = &fixture.world;
    world.weather.lock().rain_level = 1.0;
    rod_at(world, 10, 0);

    world.tick_thunder(ChunkPos::new(0, 0), &mut ZeroRng);

    assert!(bolts(world).is_empty());
}

#[test]
fn a_thunderstorm_never_strikes_where_it_does_not_rain() {
    let fixture = field_in("lightning_desert", &vanilla_biomes::DESERT);
    let world = &fixture.world;
    thunderstorm(world);
    rod_at(world, 10, 0);
    settle_light(world);

    world.tick_thunder(ChunkPos::new(0, 0), &mut ZeroRng);

    assert!(bolts(world).is_empty());
}
