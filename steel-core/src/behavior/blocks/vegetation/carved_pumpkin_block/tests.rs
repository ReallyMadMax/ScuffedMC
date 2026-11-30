use std::sync::Arc;

use glam::DVec3;
use steel_registry::blocks::BlockRef;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::{BlockStateProperties, ChestType};
use steel_registry::entity_type::EntityTypeRef;
use steel_registry::{init_vanilla_registry, vanilla_blocks, vanilla_entities};
use steel_utils::types::UpdateFlags;
use steel_utils::{BlockPos, BlockStateId, ChunkPos, Direction, Downcast as _, WorldAabb};

use super::CarvedPumpkinBlock;
use crate::behavior::blocks::WeatherState;
use crate::behavior::init_behaviors;
use crate::block_entity::init_block_entities;
use crate::entity::entities::{CopperGolemEntity, IronGolemEntity};
use crate::entity::{SharedEntity, init_entities};
use crate::test_support::{TestWorld, fresh_test_world, insert_ready_full_chunk};
use crate::world::World;

/// Where the pumpkin goes; the body block is right below it.
const HEAD: BlockPos = BlockPos::new(8, 65, 8);

fn fixture(name: &'static str) -> TestWorld {
    init_vanilla_registry();
    init_behaviors();
    init_block_entities();
    init_entities();
    let fixture = fresh_test_world(name);
    insert_ready_full_chunk(&fixture.world, ChunkPos::new(0, 0));
    fixture
}

fn set(world: &Arc<World>, pos: BlockPos, block: BlockRef) {
    assert!(world.set_block(pos, block.default_state(), UpdateFlags::UPDATE_ALL));
}

fn place_pumpkin(world: &Arc<World>, block: BlockRef, facing: Direction) {
    assert!(
        world.set_block(
            HEAD,
            block
                .default_state()
                .set_value(&BlockStateProperties::HORIZONTAL_FACING, facing),
            UpdateFlags::UPDATE_ALL
        )
    );
}

fn golems(world: &World) -> Vec<SharedEntity> {
    world.get_entities_in_aabb_matching(
        &WorldAabb::of_size(HEAD.get_center(), 6.0, 6.0, 6.0),
        |entity| entity.entity_type() == &vanilla_entities::COPPER_GOLEM,
    )
}

fn only_golem(world: &World) -> SharedEntity {
    let golems = golems(world);
    assert_eq!(golems.len(), 1, "exactly one copper golem");
    Arc::clone(&golems[0])
}

fn chest(block: BlockRef, facing: Direction, kind: ChestType) -> BlockStateId {
    block
        .default_state()
        .set_value(&BlockStateProperties::HORIZONTAL_FACING, facing)
        .set_value(&BlockStateProperties::CHEST_TYPE, kind)
}

#[test]
fn a_pumpkin_on_copper_builds_a_copper_golem_on_a_copper_chest() {
    let fixture = fixture("pumpkin_copper_golem");
    let world = &fixture.world;
    set(world, HEAD.below(), &vanilla_blocks::WEATHERED_COPPER);

    place_pumpkin(world, &vanilla_blocks::CARVED_PUMPKIN, Direction::East);

    assert!(
        world.get_block_state(HEAD).is_air(),
        "the pumpkin is used up"
    );
    assert_eq!(
        world.get_block_state(HEAD.below()),
        chest(
            &vanilla_blocks::WEATHERED_COPPER_CHEST,
            Direction::East,
            ChestType::Single
        ),
        "the copper block becomes a chest of the same copper, facing like the pumpkin"
    );
    let golem = only_golem(world);
    assert_eq!(golem.position(), DVec3::new(8.5, 65.05, 8.5));
    let golem = golem.downcast_ref::<CopperGolemEntity>().expect("a golem");
    assert_eq!(golem.weather_state(), WeatherState::Weathered);
}

#[test]
fn a_waxed_body_makes_a_waxed_chest_and_a_golem_of_its_unwaxed_age() {
    let fixture = fixture("pumpkin_waxed_copper_golem");
    let world = &fixture.world;
    set(world, HEAD.below(), &vanilla_blocks::WAXED_EXPOSED_COPPER);

    place_pumpkin(world, &vanilla_blocks::JACK_O_LANTERN, Direction::North);

    assert_eq!(
        world.get_block_state(HEAD.below()).get_block(),
        &vanilla_blocks::WAXED_EXPOSED_COPPER_CHEST as BlockRef
    );
    let golem = only_golem(world);
    let golem = golem.downcast_ref::<CopperGolemEntity>().expect("a golem");
    assert_eq!(golem.weather_state(), WeatherState::Exposed);
}

#[test]
fn the_new_chest_pairs_with_a_neighboring_copper_chest() {
    let fixture = fixture("pumpkin_copper_golem_pairs");
    let world = &fixture.world;
    // Facing north, a chest's left partner is to its east.
    assert!(world.set_block(
        HEAD.below().east(),
        chest(
            &vanilla_blocks::COPPER_CHEST,
            Direction::North,
            ChestType::Single
        ),
        UpdateFlags::UPDATE_ALL
    ));
    set(world, HEAD.below(), &vanilla_blocks::OXIDIZED_COPPER);

    place_pumpkin(world, &vanilla_blocks::CARVED_PUMPKIN, Direction::North);

    assert_eq!(
        world.get_block_state(HEAD.below()),
        chest(
            &vanilla_blocks::COPPER_CHEST,
            Direction::North,
            ChestType::Left
        ),
        "the pair takes the least oxidized copper"
    );
    let golem = only_golem(world);
    let golem = golem.downcast_ref::<CopperGolemEntity>().expect("a golem");
    assert_eq!(golem.weather_state(), WeatherState::Oxidized);
}

#[test]
fn a_pumpkin_beside_copper_builds_a_golem_lying_down() {
    let fixture = fixture("pumpkin_copper_golem_sideways");
    let world = &fixture.world;
    set(world, HEAD.south(), &vanilla_blocks::COPPER_BLOCK);

    place_pumpkin(world, &vanilla_blocks::CARVED_PUMPKIN, Direction::West);

    assert_eq!(
        world.get_block_state(HEAD.south()).get_block(),
        &vanilla_blocks::COPPER_CHEST as BlockRef,
        "golem patterns match in every orientation"
    );
    assert_eq!(golems(world).len(), 1);
}

#[test]
fn a_pumpkin_on_anything_else_stays_a_pumpkin() {
    let fixture = fixture("pumpkin_no_golem");
    let world = &fixture.world;
    set(world, HEAD.below(), &vanilla_blocks::CUT_COPPER);

    place_pumpkin(world, &vanilla_blocks::CARVED_PUMPKIN, Direction::North);

    assert_eq!(
        world.get_block_state(HEAD).get_block(),
        &vanilla_blocks::CARVED_PUMPKIN as BlockRef
    );
    assert!(golems(world).is_empty());
}

fn golems_of(world: &World, entity_type: EntityTypeRef) -> Vec<SharedEntity> {
    world.get_entities_in_aabb_matching(
        &WorldAabb::of_size(HEAD.get_center(), 8.0, 8.0, 8.0),
        |entity| entity.entity_type() == entity_type,
    )
}

/// Snow blocks for a snow golem's body under the head.
fn build_snow_body(world: &Arc<World>) {
    set(world, HEAD.below(), &vanilla_blocks::SNOW_BLOCK);
    set(world, HEAD.below().below(), &vanilla_blocks::SNOW_BLOCK);
}

/// Iron blocks for an upright iron golem's body under the head, arms east and west.
fn iron_body() -> [BlockPos; 4] {
    let chest = HEAD.below();
    [chest, chest.east(), chest.west(), chest.below()]
}

fn build_iron_body(world: &Arc<World>) {
    for pos in iron_body() {
        set(world, pos, &vanilla_blocks::IRON_BLOCK);
    }
}

#[test]
fn a_pumpkin_on_two_snow_blocks_builds_a_snow_golem() {
    let fixture = fixture("pumpkin_snow_golem");
    let world = &fixture.world;
    build_snow_body(world);

    place_pumpkin(world, &vanilla_blocks::CARVED_PUMPKIN, Direction::North);

    for pos in [HEAD, HEAD.below(), HEAD.below().below()] {
        assert!(world.get_block_state(pos).is_air(), "{pos:?} is used up");
    }
    let golems = golems_of(world, &vanilla_entities::SNOW_GOLEM);
    assert_eq!(golems.len(), 1);
    assert_eq!(
        golems[0].position(),
        DVec3::new(8.5, 63.05, 8.5),
        "the golem stands where its lowest block was"
    );
}

#[test]
fn a_pumpkin_on_an_iron_t_builds_a_player_made_iron_golem() {
    let fixture = fixture("pumpkin_iron_golem");
    let world = &fixture.world;
    build_iron_body(world);

    place_pumpkin(world, &vanilla_blocks::JACK_O_LANTERN, Direction::South);

    assert!(world.get_block_state(HEAD).is_air());
    for pos in iron_body() {
        assert!(world.get_block_state(pos).is_air(), "{pos:?} is used up");
    }
    let golems = golems_of(world, &vanilla_entities::IRON_GOLEM);
    assert_eq!(golems.len(), 1);
    assert_eq!(golems[0].position(), DVec3::new(8.5, 63.05, 8.5));
    let golem = golems[0]
        .downcast_ref::<IronGolemEntity>()
        .expect("an iron golem");
    assert!(
        golem.is_player_created(),
        "players never anger a golem they built"
    );
}

#[test]
fn an_iron_t_needs_empty_corners() {
    let fixture = fixture("pumpkin_iron_golem_blocked");
    let world = &fixture.world;
    build_iron_body(world);
    set(world, HEAD.below().below().east(), &vanilla_blocks::DIRT);

    place_pumpkin(world, &vanilla_blocks::CARVED_PUMPKIN, Direction::North);

    assert_eq!(
        world.get_block_state(HEAD).get_block(),
        &vanilla_blocks::CARVED_PUMPKIN as BlockRef
    );
    assert!(golems_of(world, &vanilla_entities::IRON_GOLEM).is_empty());
    for pos in iron_body() {
        assert_eq!(
            world.get_block_state(pos).get_block(),
            &vanilla_blocks::IRON_BLOCK as BlockRef
        );
    }
}

#[test]
fn a_snow_golem_comes_before_an_iron_golem() {
    let fixture = fixture("pumpkin_snow_before_iron");
    let world = &fixture.world;
    build_snow_body(world);
    // An iron golem lying north of the head, arms east and west.
    let chest = HEAD.north();
    let lying_iron_body = [chest, chest.east(), chest.west(), chest.north()];
    for pos in lying_iron_body {
        set(world, pos, &vanilla_blocks::IRON_BLOCK);
    }

    place_pumpkin(world, &vanilla_blocks::CARVED_PUMPKIN, Direction::North);

    assert_eq!(golems_of(world, &vanilla_entities::SNOW_GOLEM).len(), 1);
    assert!(golems_of(world, &vanilla_entities::IRON_GOLEM).is_empty());
    for pos in lying_iron_body {
        assert_eq!(
            world.get_block_state(pos).get_block(),
            &vanilla_blocks::IRON_BLOCK as BlockRef,
            "the iron golem's blocks stay"
        );
    }
}

#[test]
fn an_iron_golem_comes_before_a_copper_golem() {
    let fixture = fixture("pumpkin_iron_before_copper");
    let world = &fixture.world;
    build_iron_body(world);
    set(world, HEAD.north(), &vanilla_blocks::COPPER_BLOCK);

    place_pumpkin(world, &vanilla_blocks::CARVED_PUMPKIN, Direction::North);

    assert_eq!(golems_of(world, &vanilla_entities::IRON_GOLEM).len(), 1);
    assert!(golems(world).is_empty(), "no copper golem");
    assert_eq!(
        world.get_block_state(HEAD.north()).get_block(),
        &vanilla_blocks::COPPER_BLOCK as BlockRef
    );
}

#[test]
fn a_snow_golem_comes_before_a_copper_golem() {
    let fixture = fixture("pumpkin_snow_before_copper");
    let world = &fixture.world;
    build_snow_body(world);
    set(world, HEAD.north(), &vanilla_blocks::COPPER_BLOCK);

    place_pumpkin(world, &vanilla_blocks::CARVED_PUMPKIN, Direction::North);

    assert_eq!(golems_of(world, &vanilla_entities::SNOW_GOLEM).len(), 1);
    assert!(golems(world).is_empty(), "no copper golem");
    assert_eq!(
        world.get_block_state(HEAD.north()).get_block(),
        &vanilla_blocks::COPPER_BLOCK as BlockRef
    );
}

#[test]
fn golems_can_be_built_wherever_a_body_waits_for_its_head() {
    let fixture = fixture("pumpkin_can_spawn_golem");
    let world = &fixture.world;
    let can_spawn = || CarvedPumpkinBlock::can_spawn_golem(world.as_ref(), HEAD);
    let clear = |positions: &[BlockPos]| {
        for &pos in positions {
            set(world, pos, &vanilla_blocks::AIR);
        }
    };
    assert!(!can_spawn());

    build_snow_body(world);
    assert!(can_spawn(), "a snow golem body");
    clear(&[HEAD.below(), HEAD.below().below()]);

    build_iron_body(world);
    assert!(can_spawn(), "an iron golem body");
    set(world, HEAD.east(), &vanilla_blocks::DIRT);
    assert!(!can_spawn(), "an iron golem needs room beside its head");
    clear(&[HEAD.east()]);
    clear(&iron_body());

    set(world, HEAD.below(), &vanilla_blocks::EXPOSED_COPPER);
    assert!(can_spawn(), "a copper golem body");
}
