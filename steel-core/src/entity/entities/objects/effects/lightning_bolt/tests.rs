//! Strike effects of a ticking bolt: fire, rods, copper, struck entities and its lifetime.

use std::sync::Arc;

use glam::DVec3;
use rand::SeedableRng as _;
use rand::rngs::StdRng;
use steel_registry::blocks::BlockRef;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::{BlockStateProperties, Direction};
use steel_registry::entity_variant::MooshroomVariant;
use steel_registry::vanilla_game_rules::FIRE_SPREAD_RADIUS_AROUND_PLAYER;
use steel_registry::{
    init_vanilla_registry, vanilla_blocks, vanilla_dimension_types, vanilla_entities,
};
use steel_utils::types::{Difficulty, UpdateFlags};
use steel_utils::{BlockPos, ChunkPos, Identifier};

use super::LightningBoltEntity;
use crate::behavior::blocks::WeatherState;
use crate::behavior::init_behaviors;
use crate::behavior::weathering::get_weather_state;
use crate::block_entity::init_block_entities;
use crate::entity::entities::{
    CowEntity, ItemFrameEntity, LeashFenceKnotEntity, MushroomCowEntity,
};
use crate::entity::{Entity, LivingEntity, SharedEntity, init_entities, next_entity_id};
use crate::level_data::GameTimeSource;
use crate::player::{Player, ResetReason};
use crate::test_support::{
    TestPlayerBuilder, TestWorld, create_test_world_with_time_source, fresh_test_world,
    insert_ready_full_chunk,
};
use crate::world::World;

/// The floor's top layer; bolts strike it from the block above.
const FLOOR_Y: i32 = 63;
/// The loaded chunks span this many chunks out from chunk (0, 0).
const CHUNK_RADIUS: i32 = 1;
const FIELD_MIN: i32 = -16 * CHUNK_RADIUS;
const FIELD_MAX: i32 = 16 * (CHUNK_RADIUS + 1) - 1;
/// The block the bolts in these tests strike.
const STRUCK: BlockPos = BlockPos::new(4, FLOOR_Y, 4);
/// Fire-spread rule value that lets fire spread with no player nearby.
const FIRE_SPREADS_ANYWHERE: i32 = -1;
/// A bolt is lit for its first two ticks.
const FIRST_FLASH_TICKS: u32 = 2;
/// A bolt is discarded on its fifth tick at the earliest: two lit ticks, one dark tick,
/// then at least one more flash that stays lit for two.
const MIN_LIFETIME_TICKS: u32 = 5;
/// Vanilla bolts live at most this many ticks: three flashes that each wait the longest.
const MAX_LIFETIME_TICKS: u32 = 36;
/// Vanilla `Entity.thunderHit` lightning damage.
const THUNDER_HIT_DAMAGE: f32 = 5.0;
/// Fixed seeds that make the copper-cleaning walks reproducible.
const CLEANING_SEEDS: [u64; 4] = [1, 7, 42, 1337];

/// A loaded stone field whose top is at [`FLOOR_Y`].
fn field(world: &Arc<World>) {
    init_behaviors();
    init_block_entities();
    init_entities();
    for chunk_x in -CHUNK_RADIUS..=CHUNK_RADIUS {
        for chunk_z in -CHUNK_RADIUS..=CHUNK_RADIUS {
            insert_ready_full_chunk(world, ChunkPos::new(chunk_x, chunk_z));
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
}

fn stone_field(key: &'static str) -> TestWorld {
    init_vanilla_registry();
    let fixture = fresh_test_world(key);
    field(&fixture.world);
    fixture
}

fn stone_field_with_difficulty(key: &'static str, difficulty: Difficulty) -> TestWorld {
    init_vanilla_registry();
    let fixture = create_test_world_with_time_source(
        Identifier::vanilla_static(key),
        difficulty,
        &vanilla_dimension_types::OVERWORLD,
        GameTimeSource::Primary,
    );
    field(&fixture.world);
    fixture
}

/// Places `block` at `pos`, which may already hold it.
fn set(world: &Arc<World>, pos: BlockPos, block: BlockRef) {
    world.set_block(pos, block.default_state(), UpdateFlags::UPDATE_ALL);
    assert_eq!(world.get_block_state(pos), block.default_state());
}

/// Adds a bolt standing on top of `struck`, as natural lightning places it.
fn spawn_bolt(world: &Arc<World>, struck: BlockPos) -> Arc<LightningBoltEntity> {
    let bolt = Arc::new(LightningBoltEntity::new(
        &vanilla_entities::LIGHTNING_BOLT,
        next_entity_id(),
        struck.above().get_bottom_center(),
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<LightningBoltEntity>::clone(&bolt))
        .expect("the bolt attaches to the loaded chunk");
    bolt
}

fn tick(bolt: &Arc<LightningBoltEntity>) {
    bolt.advance_tick_count();
    Arc::clone(bolt).tick();
}

/// Ticks `bolt` until it discards itself, failing instead of hanging if it outlives every
/// flash, and returns how many ticks that took.
fn tick_until_removed(bolt: &Arc<LightningBoltEntity>) -> u32 {
    let mut ticks = 0;
    while !bolt.is_removed() {
        assert!(ticks < MAX_LIFETIME_TICKS, "the bolt outlived every flash");
        tick(bolt);
        ticks += 1;
    }
    ticks
}

fn spawn_player(world: &Arc<World>, position: DVec3) -> Arc<Player> {
    let player =
        TestPlayerBuilder::new(Arc::clone(world), "Stormwatcher", next_entity_id()).build();
    player.set_client_loaded(true);
    assert!(player.try_set_position(position).is_ok());
    assert!(world.add_player(Arc::clone(&player), ResetReason::InitialJoin));
    player
}

fn is_fire(world: &World, pos: BlockPos) -> bool {
    world.get_block_state(pos).get_block() == &vanilla_blocks::FIRE
}

/// Fire blocks in the 3x3x3 cube around `center`, where vanilla's extra sources can land.
fn fires_around(world: &World, center: BlockPos) -> i32 {
    let mut fires = 0;
    for dx in -1..=1 {
        for dy in -1..=1 {
            for dz in -1..=1 {
                if is_fire(world, center.offset(dx, dy, dz)) {
                    fires += 1;
                }
            }
        }
    }
    fires
}

#[test]
fn a_bolt_sets_fire_when_the_rule_lets_fire_spread_anywhere() {
    let fixture = stone_field("lightning_fire_anywhere");
    let world = &fixture.world;
    assert!(world.set_game_rule(&FIRE_SPREAD_RADIUS_AROUND_PLAYER, FIRE_SPREADS_ANYWHERE));
    let bolt = spawn_bolt(world, STRUCK);

    tick(&bolt);

    assert!(is_fire(world, STRUCK.above()));
    assert_eq!(
        bolt.blocks_set_on_fire(),
        fires_around(world, STRUCK.above())
    );
}

#[test]
fn a_bolt_sets_no_fire_without_a_player_in_fire_spread_range() {
    let fixture = stone_field("lightning_fire_no_player");
    let world = &fixture.world;
    let bolt = spawn_bolt(world, STRUCK);

    tick(&bolt);

    assert_eq!(fires_around(world, STRUCK.above()), 0);
    assert_eq!(bolt.blocks_set_on_fire(), 0);
}

#[test]
fn a_bolt_sets_fire_near_a_player() {
    let fixture = stone_field("lightning_fire_near_player");
    let world = &fixture.world;
    spawn_player(
        world,
        STRUCK.above().get_bottom_center() + DVec3::new(8.0, 0.0, 0.0),
    );
    let bolt = spawn_bolt(world, STRUCK);

    tick(&bolt);

    assert!(is_fire(world, STRUCK.above()));
}

#[test]
fn a_bolt_sets_no_strike_fire_on_easy() {
    let fixture = stone_field_with_difficulty("lightning_fire_easy", Difficulty::Easy);
    let world = &fixture.world;
    assert!(world.set_game_rule(&FIRE_SPREAD_RADIUS_AROUND_PLAYER, FIRE_SPREADS_ANYWHERE));
    let bolt = spawn_bolt(world, STRUCK);

    tick(&bolt);

    assert_eq!(fires_around(world, STRUCK.above()), 0);
}

fn rod(world: &Arc<World>, pos: BlockPos, block: BlockRef) {
    assert!(
        world.set_block(
            pos,
            block
                .default_state()
                .set_value(&BlockStateProperties::FACING, Direction::Up),
            UpdateFlags::UPDATE_ALL
        )
    );
}

#[test]
fn a_struck_rod_is_powered_and_scraped_to_bare_copper() {
    let fixture = stone_field("lightning_rod_struck");
    let world = &fixture.world;
    rod(world, STRUCK, &vanilla_blocks::WEATHERED_LIGHTNING_ROD);
    let bolt = spawn_bolt(world, STRUCK);

    tick(&bolt);

    let state = world.get_block_state(STRUCK);
    assert_eq!(state.get_block(), &vanilla_blocks::LIGHTNING_ROD);
    assert!(state.get_value(&BlockStateProperties::POWERED));
    assert_eq!(
        state.get_value(&BlockStateProperties::FACING),
        Direction::Up
    );
    assert!(world.has_scheduled_block_tick(STRUCK, &vanilla_blocks::LIGHTNING_ROD));
}

#[test]
fn a_struck_waxed_rod_is_powered_and_stays_waxed() {
    let fixture = stone_field("lightning_waxed_rod_struck");
    let world = &fixture.world;
    rod(world, STRUCK, &vanilla_blocks::WAXED_EXPOSED_LIGHTNING_ROD);
    let bolt = spawn_bolt(world, STRUCK);

    tick(&bolt);

    let state = world.get_block_state(STRUCK);
    assert_eq!(
        state.get_block(),
        &vanilla_blocks::WAXED_EXPOSED_LIGHTNING_ROD
    );
    assert!(state.get_value(&BlockStateProperties::POWERED));
}

/// Fills the 5x5x5 cube around `center` with `block`.
fn fill_cube(world: &Arc<World>, center: BlockPos, block: BlockRef) {
    for dx in -2..=2 {
        for dy in -2..=2 {
            for dz in -2..=2 {
                set(world, center.offset(dx, dy, dz), block);
            }
        }
    }
}

/// Blocks in the 5x5x5 cube around `center` that lost oxidation, at least
/// `min_distance` blocks off `center` along some axis.
fn cleaned_around(world: &World, center: BlockPos, min_distance: i32) -> usize {
    let mut cleaned = 0;
    for dx in -2_i32..=2 {
        for dy in -2_i32..=2 {
            for dz in -2_i32..=2 {
                if dx.abs().max(dy.abs()).max(dz.abs()) < min_distance {
                    continue;
                }
                let block = world.get_block_state(center.offset(dx, dy, dz)).get_block();
                if get_weather_state(block).is_some_and(|age| age < WeatherState::Oxidized) {
                    cleaned += 1;
                }
            }
        }
    }
    cleaned
}

/// Copper next to the strike: reachable by a walk's first step.
const NEXT_TO_STRIKE: i32 = 1;
/// Copper two blocks off the strike: reachable only by a walk that keeps going.
const TWO_STEPS_FROM_STRIKE: i32 = 2;

/// The copper cube sits in the air above the floor so the walks only meet copper.
const COPPER_CENTER: BlockPos = BlockPos::new(4, FLOOR_Y + 8, 4);

#[test]
fn lightning_scrapes_struck_copper_bare_and_cleans_copper_around_it() {
    let fixture = stone_field("lightning_copper_cleaning");
    let world = &fixture.world;
    for seed in CLEANING_SEEDS {
        fill_cube(world, COPPER_CENTER, &vanilla_blocks::OXIDIZED_COPPER);

        LightningBoltEntity::clear_copper_on_lightning_strike(
            world,
            COPPER_CENTER,
            &mut StdRng::seed_from_u64(seed),
        );

        assert_eq!(
            world.get_block_state(COPPER_CENTER).get_block(),
            &vanilla_blocks::COPPER_BLOCK
        );
        assert!(
            cleaned_around(world, COPPER_CENTER, NEXT_TO_STRIKE) > 0,
            "seed {seed}"
        );
        assert!(
            cleaned_around(world, COPPER_CENTER, TWO_STEPS_FROM_STRIKE) > 0,
            "seed {seed}: the walks must travel"
        );
    }
}

#[test]
fn lightning_on_waxed_copper_keeps_it_waxed_but_still_cleans_around_it() {
    let fixture = stone_field("lightning_waxed_copper_cleaning");
    let world = &fixture.world;
    for seed in CLEANING_SEEDS {
        fill_cube(world, COPPER_CENTER, &vanilla_blocks::OXIDIZED_COPPER);
        set(world, COPPER_CENTER, &vanilla_blocks::WAXED_OXIDIZED_COPPER);

        LightningBoltEntity::clear_copper_on_lightning_strike(
            world,
            COPPER_CENTER,
            &mut StdRng::seed_from_u64(seed),
        );

        assert_eq!(
            world.get_block_state(COPPER_CENTER).get_block(),
            &vanilla_blocks::WAXED_OXIDIZED_COPPER
        );
        assert!(
            cleaned_around(world, COPPER_CENTER, NEXT_TO_STRIKE) > 0,
            "seed {seed}"
        );
    }
}

#[test]
fn lightning_leaves_waxed_copper_around_the_strike_waxed() {
    let fixture = stone_field("lightning_waxed_neighbours");
    let world = &fixture.world;
    for seed in CLEANING_SEEDS {
        fill_cube(world, COPPER_CENTER, &vanilla_blocks::WAXED_OXIDIZED_COPPER);
        set(world, COPPER_CENTER, &vanilla_blocks::OXIDIZED_COPPER);

        LightningBoltEntity::clear_copper_on_lightning_strike(
            world,
            COPPER_CENTER,
            &mut StdRng::seed_from_u64(seed),
        );

        assert_eq!(
            world.get_block_state(COPPER_CENTER).get_block(),
            &vanilla_blocks::COPPER_BLOCK
        );
        for dx in -2..=2 {
            for dy in -2..=2 {
                for dz in -2..=2 {
                    if (dx, dy, dz) != (0, 0, 0) {
                        assert_eq!(
                            world
                                .get_block_state(COPPER_CENTER.offset(dx, dy, dz))
                                .get_block(),
                            &vanilla_blocks::WAXED_OXIDIZED_COPPER
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn lightning_on_other_blocks_leaves_nearby_copper_alone() {
    let fixture = stone_field("lightning_non_copper");
    let world = &fixture.world;
    fill_cube(world, COPPER_CENTER, &vanilla_blocks::OXIDIZED_COPPER);
    set(world, COPPER_CENTER, &vanilla_blocks::STONE);

    LightningBoltEntity::clear_copper_on_lightning_strike(
        world,
        COPPER_CENTER,
        &mut StdRng::seed_from_u64(CLEANING_SEEDS[0]),
    );

    assert_eq!(cleaned_around(world, COPPER_CENTER, NEXT_TO_STRIKE), 0);
}

fn spawn_mooshroom(world: &Arc<World>, position: DVec3) -> Arc<MushroomCowEntity> {
    let mooshroom = Arc::new(MushroomCowEntity::new(
        &vanilla_entities::MOOSHROOM,
        next_entity_id(),
        position,
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<MushroomCowEntity>::clone(&mooshroom))
        .expect("the mooshroom attaches to the loaded chunk");
    mooshroom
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

fn was_hit(bolt: &LightningBoltEntity, entity: &dyn Entity) -> bool {
    bolt.hit_entities()
        .iter()
        .any(|hit: &SharedEntity| hit.id() == entity.id())
}

#[test]
fn a_bolt_swaps_a_mooshroom_once_without_hurting_it() {
    let fixture = stone_field("lightning_mooshroom");
    let world = &fixture.world;
    let mooshroom = spawn_mooshroom(world, STRUCK.above().get_bottom_center());
    let health = mooshroom.get_health();
    let bolt = spawn_bolt(world, STRUCK);

    tick(&bolt);
    assert_eq!(mooshroom.variant(), MooshroomVariant::Brown);
    // The bolt stays lit for a second tick, but one bolt swaps a mooshroom only once.
    tick(&bolt);

    assert_eq!(mooshroom.variant(), MooshroomVariant::Brown);
    assert_eq!(mooshroom.get_health().to_bits(), health.to_bits());
    assert_eq!(mooshroom.remaining_fire_ticks(), 0);
    assert!(was_hit(&bolt, mooshroom.as_ref()));
}

#[test]
fn a_bolt_burns_and_hurts_other_entities() {
    let fixture = stone_field("lightning_cow");
    let world = &fixture.world;
    let cow = spawn_cow(world, STRUCK.above().get_bottom_center());
    let health = cow.get_health();
    let bolt = spawn_bolt(world, STRUCK);

    tick(&bolt);

    assert_eq!(
        cow.get_health().to_bits(),
        (health - THUNDER_HIT_DAMAGE).to_bits()
    );
    assert_eq!(cow.remaining_fire_ticks(), 1);
    assert!(was_hit(&bolt, cow.as_ref()));
}

#[test]
fn a_bolt_strikes_on_every_lit_tick_and_relights_for_each_flash() {
    let fixture = stone_field("lightning_lit_ticks");
    let world = &fixture.world;
    // Each strike adds one fire tick; invulnerability keeps the cow alive to count them.
    let cow = spawn_cow(world, STRUCK.above().get_bottom_center());
    cow.set_invulnerable(true);
    let bolt = spawn_bolt(world, STRUCK);

    for _ in 0..FIRST_FLASH_TICKS {
        tick(&bolt);
    }
    assert_eq!(cow.remaining_fire_ticks(), FIRST_FLASH_TICKS as i32);

    tick_until_removed(&bolt);
    // One to three more flashes, each lit for two ticks.
    let flash_ticks = cow.remaining_fire_ticks() - FIRST_FLASH_TICKS as i32;
    assert!(
        [2, 4, 6].contains(&flash_ticks),
        "{flash_ticks} lit ticks after the strike"
    );
}

#[test]
fn a_bolt_ignites_an_entity_whose_fire_just_ran_out() {
    let fixture = stone_field("lightning_ignite");
    let world = &fixture.world;
    let cow = spawn_cow(world, STRUCK.above().get_bottom_center());
    cow.set_remaining_fire_ticks(-1);
    let bolt = spawn_bolt(world, STRUCK);

    tick(&bolt);

    // Vanilla `igniteForSeconds(8.0F)`.
    assert_eq!(cow.remaining_fire_ticks(), 160);
}

#[test]
fn a_bolt_misses_entities_outside_its_reach() {
    let fixture = stone_field("lightning_cow_far");
    let world = &fixture.world;
    let cow = spawn_cow(
        world,
        STRUCK.above().get_bottom_center() + DVec3::new(5.0, 0.0, 0.0),
    );
    let health = cow.get_health();
    let bolt = spawn_bolt(world, STRUCK);

    tick(&bolt);

    assert_eq!(cow.get_health().to_bits(), health.to_bits());
    assert!(!was_hit(&bolt, cow.as_ref()));
}

#[test]
fn a_bolt_leaves_block_attached_entities_alone() {
    let fixture = stone_field("lightning_block_attached");
    let world = &fixture.world;
    let item_frame = Arc::new(ItemFrameEntity::new_attached(
        &vanilla_entities::ITEM_FRAME,
        next_entity_id(),
        STRUCK.above(),
        Direction::West,
        Arc::downgrade(world),
    ));
    let leash_knot = Arc::new(LeashFenceKnotEntity::new_attached(
        &vanilla_entities::LEASH_KNOT,
        next_entity_id(),
        STRUCK.above_n(2),
        Arc::downgrade(world),
    ));
    let attached: [SharedEntity; 2] = [item_frame, leash_knot];
    for entity in &attached {
        world
            .try_add_entity(Arc::clone(entity))
            .expect("the entity attaches to the loaded chunk");
    }
    let bolt = spawn_bolt(world, STRUCK);

    tick(&bolt);

    for entity in &attached {
        assert!(was_hit(&bolt, entity.as_ref()));
        assert!(entity.is_alive());
        assert_eq!(entity.remaining_fire_ticks(), 0);
    }
}

#[test]
fn a_visual_only_bolt_sets_no_fire_and_strikes_nothing_but_still_powers_rods() {
    let fixture = stone_field("lightning_visual_only");
    let world = &fixture.world;
    assert!(world.set_game_rule(&FIRE_SPREAD_RADIUS_AROUND_PLAYER, FIRE_SPREADS_ANYWHERE));
    rod(world, STRUCK, &vanilla_blocks::LIGHTNING_ROD);
    let cow = spawn_cow(
        world,
        STRUCK.above().get_bottom_center() + DVec3::new(1.0, 0.0, 0.0),
    );
    let health = cow.get_health();
    let bolt = spawn_bolt(world, STRUCK);
    bolt.set_visual_only(true);

    for _ in 0..FIRST_FLASH_TICKS {
        tick(&bolt);
    }

    assert_eq!(fires_around(world, STRUCK.above()), 0);
    assert_eq!(bolt.blocks_set_on_fire(), 0);
    assert_eq!(cow.get_health().to_bits(), health.to_bits());
    assert!(bolt.hit_entities().is_empty());
    assert!(
        world
            .get_block_state(STRUCK)
            .get_value(&BlockStateProperties::POWERED)
    );
}

#[test]
fn a_bolt_discards_itself_once_its_flashes_run_out() {
    let fixture = stone_field("lightning_lifetime");
    let world = &fixture.world;
    let bolt = spawn_bolt(world, STRUCK);

    let ticks = tick_until_removed(&bolt);

    assert!(
        ticks >= MIN_LIFETIME_TICKS,
        "the bolt vanished after {ticks} ticks"
    );
}
