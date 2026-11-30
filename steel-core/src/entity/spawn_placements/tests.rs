use std::sync::Arc;

use glam::DVec3;
use steel_registry::entity_type::{EntityTypeRef, SpawnPlacementType};
use steel_registry::{
    init_vanilla_registry, vanilla_blocks, vanilla_dimension_types, vanilla_entities,
};
use steel_utils::types::{Difficulty, GameType, UpdateFlags};
use steel_utils::{BlockPos, BlockStateId, ChunkPos};

use super::SpawnPlacements;
use crate::behavior::init_behaviors;
use crate::chunk::heightmap::HeightmapType;
use crate::entity::{ENTITIES, Entity as _, EntitySpawnReason, init_entities, next_entity_id};
use crate::player::{Player, ResetReason};
use crate::test_support::{
    TestPlayerBuilder, TestWorld, fresh_test_world, fresh_test_world_in_domain,
    fresh_test_world_with_dimension_type, insert_ready_full_chunk, legacy_random,
};
use crate::world::{LevelReader, World};

const SPAWN_POS: BlockPos = BlockPos::new(8, 65, 8);
/// A spawn position in the same chunk with air below it.
const FLOATING_SPAWN_POS: BlockPos = BlockPos::new(12, 65, 8);
/// Silverfish and endermite natural spawns avoid non-creative players within this radius.
const SPAWN_BLOCKING_PLAYER_RANGE: f64 = 5.0;

fn init() {
    init_vanilla_registry();
    init_behaviors();
    init_entities();
}

/// Loads the spawn chunk and puts a stone floor under [`SPAWN_POS`].
fn with_stone_floor(fixture: TestWorld) -> TestWorld {
    insert_ready_full_chunk(&fixture.world, ChunkPos::from_block_pos(SPAWN_POS));
    assert!(fixture.world.set_block(
        SPAWN_POS.below(),
        vanilla_blocks::STONE.default_state(),
        UpdateFlags::UPDATE_ALL,
    ));
    fixture
}

fn check(
    entity_type: EntityTypeRef,
    world: &Arc<World>,
    spawn_reason: EntitySpawnReason,
    pos: BlockPos,
) -> bool {
    // Any roll must do, so the random is runtime-seeded like the natural spawner's.
    let mut random = legacy_random(rand::random());
    SpawnPlacements::check_spawn_rules(entity_type, world, spawn_reason, pos, &mut random)
}

fn player_at(world: &Arc<World>, name: &str, position: DVec3, game_type: GameType) {
    let player: Arc<Player> =
        TestPlayerBuilder::new(Arc::clone(world), name, next_entity_id()).build();
    player.restore_game_modes(game_type, None);
    assert!(player.try_set_position(position).is_ok());
    assert!(world.add_player(player, ResetReason::InitialJoin));
}

#[test]
fn creaking_uses_the_vanilla_monster_spawn_rule() {
    init();
    let overworld_fixture = with_stone_floor(fresh_test_world("spawn_placements_creaking_day"));
    let overworld = &overworld_fixture.world;
    let nether_fixture = with_stone_floor(fresh_test_world_with_dimension_type(
        "spawn_placements",
        "creaking_nether",
        &vanilla_dimension_types::THE_NETHER,
    ));
    let nether = &nether_fixture.world;
    let creaking = &vanilla_entities::CREAKING;

    // Daylight fails the darkness test, which regular spawners do not skip.
    assert!(!check(
        creaking,
        overworld,
        EntitySpawnReason::Natural,
        SPAWN_POS
    ));
    assert!(!check(
        creaking,
        overworld,
        EntitySpawnReason::Spawner,
        SPAWN_POS
    ));
    // Trial spawners skip both the light and the surface checks.
    assert!(check(
        creaking,
        overworld,
        EntitySpawnReason::TrialSpawner,
        FLOATING_SPAWN_POS
    ));

    // The dark nether passes the light test but still needs a valid surface.
    assert!(check(
        creaking,
        nether,
        EntitySpawnReason::Natural,
        SPAWN_POS
    ));
    assert!(!check(
        creaking,
        nether,
        EntitySpawnReason::Natural,
        FLOATING_SPAWN_POS
    ));
}

#[test]
fn blaze_uses_the_vanilla_any_light_monster_spawn_rule() {
    init();
    let fixture = with_stone_floor(fresh_test_world("spawn_placements_blaze_day"));
    let world = &fixture.world;
    let blaze = &vanilla_entities::BLAZE;

    // Daylight does not matter, the surface still does.
    assert!(check(blaze, world, EntitySpawnReason::Natural, SPAWN_POS));
    assert!(!check(
        blaze,
        world,
        EntitySpawnReason::Natural,
        FLOATING_SPAWN_POS
    ));
}

#[test]
fn peaceful_refuses_only_types_not_allowed_in_peaceful() {
    init();
    let fixture = with_stone_floor(fresh_test_world_with_dimension_type(
        "spawn_placements",
        "peaceful_gate",
        &vanilla_dimension_types::THE_NETHER,
    ));
    let world = &fixture.world;
    let reason = EntitySpawnReason::TrialSpawner;

    assert!(check(&vanilla_entities::CREAKING, world, reason, SPAWN_POS));
    world.set_difficulty(Difficulty::Peaceful);
    assert!(!check(
        &vanilla_entities::CREAKING,
        world,
        reason,
        SPAWN_POS
    ));
    // Sniffers are allowed in peaceful and have no placement predicate.
    assert!(check(&vanilla_entities::SNIFFER, world, reason, SPAWN_POS));
}

#[test]
fn silverfish_and_endermite_natural_spawns_avoid_nearby_survival_players() {
    init();
    for (entity_type, key) in [
        (&vanilla_entities::SILVERFISH, "silverfish_nearby_players"),
        (&vanilla_entities::ENDERMITE, "endermite_nearby_players"),
    ] {
        let fixture = with_stone_floor(fresh_test_world_in_domain("spawn_placements", key));
        let world = &fixture.world;
        let natural = EntitySpawnReason::Natural;
        let center = SPAWN_POS.get_center();
        let name = &entity_type.key;

        assert!(
            check(entity_type, world, natural, SPAWN_POS),
            "{name}: the surface rule alone decides without players"
        );
        assert!(
            !check(entity_type, world, natural, FLOATING_SPAWN_POS),
            "{name}: natural spawns keep the surface rule"
        );

        let far = DVec3::new(SPAWN_BLOCKING_PLAYER_RANGE + 1.0, 0.0, 0.0);
        player_at(world, "FarSurvival", center - far, GameType::Survival);
        let near = DVec3::new(0.0, 0.0, SPAWN_BLOCKING_PLAYER_RANGE - 1.0);
        player_at(world, "NearCreative", center + near, GameType::Creative);
        player_at(world, "NearSpectator", center - near, GameType::Spectator);
        assert!(
            check(entity_type, world, natural, SPAWN_POS),
            "{name}: far survival, creative and spectator players do not block spawns"
        );

        player_at(world, "NearSurvival", center + near, GameType::Survival);
        assert!(
            !check(entity_type, world, natural, SPAWN_POS),
            "{name}: a survival player within range blocks natural spawns"
        );
        assert!(
            check(entity_type, world, EntitySpawnReason::Spawner, SPAWN_POS),
            "{name}: spawners ignore nearby players"
        );
    }
}

fn place(world: &Arc<World>, pos: BlockPos, state: BlockStateId) {
    assert!(world.set_block(pos, state, UpdateFlags::UPDATE_CLIENTS));
}

#[test]
fn on_ground_needs_a_valid_floor_and_two_safe_empty_blocks() {
    init();
    let fixture = with_stone_floor(fresh_test_world("spawn_placements_on_ground"));
    let world = &fixture.world;
    let cow = &vanilla_entities::COW;

    assert_eq!(
        SpawnPlacements::placement_type(cow),
        SpawnPlacementType::OnGround
    );
    assert!(SpawnPlacements::is_spawn_position_ok(cow, world, SPAWN_POS));
    assert!(
        !SpawnPlacements::is_spawn_position_ok(cow, world, FLOATING_SPAWN_POS),
        "air is not a valid floor"
    );

    for (blocker, reason) in [
        (
            vanilla_blocks::STONE.default_state(),
            "a full collision block",
        ),
        (vanilla_blocks::CACTUS.default_state(), "a dangerous block"),
        (
            vanilla_blocks::RAIL.default_state(),
            "a block preventing spawns inside",
        ),
        (vanilla_blocks::LEVER.default_state(), "a signal source"),
        (vanilla_blocks::WATER.default_state(), "a fluid"),
    ] {
        for pos in [SPAWN_POS, SPAWN_POS.above()] {
            place(world, pos, blocker);
            assert!(
                !SpawnPlacements::is_spawn_position_ok(cow, world, SPAWN_POS),
                "{reason} at {pos:?} blocks the spawn"
            );
            place(world, pos, vanilla_blocks::AIR.default_state());
        }
    }
    assert!(SpawnPlacements::is_spawn_position_ok(cow, world, SPAWN_POS));
}

#[test]
fn on_ground_stays_inside_the_world_border() {
    init();
    let fixture = with_stone_floor(fresh_test_world("spawn_placements_border"));
    let world = &fixture.world;
    assert!(world.set_world_border_size(10.0).is_ok());

    assert!(!SpawnPlacements::is_spawn_position_ok(
        &vanilla_entities::COW,
        world,
        SPAWN_POS
    ));
    // Types vanilla never registers have no placement restriction at all.
    assert!(SpawnPlacements::is_spawn_position_ok(
        &vanilla_entities::SNIFFER,
        world,
        SPAWN_POS
    ));
}

#[test]
fn water_and_lava_placements_need_their_fluid() {
    init();
    let fixture = with_stone_floor(fresh_test_world("spawn_placements_fluids"));
    let world = &fixture.world;
    let squid = &vanilla_entities::SQUID;
    let strider = &vanilla_entities::STRIDER;

    assert!(!SpawnPlacements::is_spawn_position_ok(
        squid, world, SPAWN_POS
    ));
    place(world, SPAWN_POS, vanilla_blocks::WATER.default_state());
    assert!(SpawnPlacements::is_spawn_position_ok(
        squid, world, SPAWN_POS
    ));
    place(
        world,
        SPAWN_POS.above(),
        vanilla_blocks::STONE.default_state(),
    );
    assert!(
        !SpawnPlacements::is_spawn_position_ok(squid, world, SPAWN_POS),
        "a redstone conductor above water blocks water spawns"
    );

    assert!(!SpawnPlacements::is_spawn_position_ok(
        strider, world, SPAWN_POS
    ));
    place(world, SPAWN_POS, vanilla_blocks::LAVA.default_state());
    assert!(SpawnPlacements::is_spawn_position_ok(
        strider, world, SPAWN_POS
    ));
}

#[test]
fn dangerous_blocks_respect_fire_immunity_and_immune_tags() {
    init();
    let cow = &vanilla_entities::COW;
    let berry_bush = vanilla_blocks::SWEET_BERRY_BUSH.default_state();
    let fire = vanilla_blocks::FIRE.default_state();

    assert!(SpawnPlacements::is_block_dangerous(cow, berry_bush));
    assert!(!SpawnPlacements::is_block_dangerous(
        &vanilla_entities::FOX,
        berry_bush
    ));
    assert!(SpawnPlacements::is_block_dangerous(cow, fire));
    assert!(!SpawnPlacements::is_block_dangerous(
        &vanilla_entities::BLAZE,
        fire
    ));
    assert!(SpawnPlacements::is_block_dangerous(
        &vanilla_entities::BLAZE,
        vanilla_blocks::WITHER_ROSE.default_state()
    ));
    assert!(!SpawnPlacements::is_block_dangerous(
        cow,
        vanilla_blocks::SHORT_GRASS.default_state()
    ));
}

#[test]
fn heightmaps_and_ground_adjustment_follow_the_registration() {
    init();
    let fixture = with_stone_floor(fresh_test_world("spawn_placements_adjust"));
    let world = &fixture.world;

    assert_eq!(
        SpawnPlacements::heightmap_type(&vanilla_entities::OCELOT),
        HeightmapType::MotionBlocking
    );
    assert_eq!(
        SpawnPlacements::heightmap_type(&vanilla_entities::COW),
        HeightmapType::MotionBlockingNoLeaves
    );
    assert_eq!(
        SpawnPlacements::heightmap_type(&vanilla_entities::SNIFFER),
        HeightmapType::MotionBlockingNoLeaves
    );

    // Stone is not walkable, so the candidate above it stays.
    assert_eq!(
        SpawnPlacements::adjust_spawn_position(SpawnPlacementType::OnGround, world, SPAWN_POS),
        SPAWN_POS
    );
    place(world, SPAWN_POS, vanilla_blocks::SNOW.default_state());
    assert_eq!(
        SpawnPlacements::adjust_spawn_position(
            SpawnPlacementType::OnGround,
            world,
            SPAWN_POS.above()
        ),
        SPAWN_POS
    );
    assert_eq!(
        SpawnPlacements::adjust_spawn_position(
            SpawnPlacementType::InWater,
            world,
            SPAWN_POS.above()
        ),
        SPAWN_POS.above()
    );
}

#[test]
fn implemented_types_have_a_spawn_rule_exactly_when_vanilla_registers_one() {
    init();
    for (_, entity_type) in steel_registry::REGISTRY.entity_types.iter() {
        if !ENTITIES.has_factory(entity_type) {
            continue;
        }
        assert_eq!(
            ENTITIES.spawn_rule(entity_type).is_some(),
            entity_type.spawn_placement.is_some(),
            "{} needs `spawn_rule` exactly when vanilla registers a spawn placement",
            entity_type.key
        );
    }
}

#[test]
fn squids_spawn_in_surface_water_and_water_does_not_obstruct_them() {
    init();
    let fixture = with_stone_floor(fresh_test_world("spawn_placements_squid"));
    let world = &fixture.world;
    let sea_level = LevelReader::sea_level(world);
    let column = |y: i32| BlockPos::new(SPAWN_POS.x(), y, SPAWN_POS.z());
    for y in sea_level - 15..=sea_level + 1 {
        place(world, column(y), vanilla_blocks::WATER.default_state());
    }
    let squid = &vanilla_entities::SQUID;
    let natural = EntitySpawnReason::Natural;

    assert!(check(squid, world, natural, column(sea_level)));
    assert!(check(squid, world, natural, column(sea_level - 13)));
    assert!(!check(squid, world, natural, column(sea_level - 14)));
    assert!(!check(squid, world, natural, column(sea_level + 1)));
    place(
        world,
        column(sea_level - 4),
        vanilla_blocks::AIR.default_state(),
    );
    assert!(
        !check(squid, world, natural, column(sea_level - 5)),
        "water must fill the block above"
    );
    assert!(
        !check(squid, world, natural, column(sea_level - 3)),
        "water must fill the block below"
    );

    let Some(entity) = ENTITIES.create(
        squid,
        column(sea_level - 8).get_bottom_center(),
        Arc::downgrade(world),
    ) else {
        panic!("squids are implemented");
    };
    let Some(mob) = entity.as_mob() else {
        panic!("a squid is a mob");
    };
    assert!(mob.check_spawn_obstruction(world));
}

#[test]
fn players_obstruct_spawns_but_spectators_do_not() {
    init();
    let fixture = with_stone_floor(fresh_test_world("spawn_placements_obstruction"));
    let world = &fixture.world;
    let Some(cow) = ENTITIES.create(
        &vanilla_entities::COW,
        SPAWN_POS.get_bottom_center(),
        Arc::downgrade(world),
    ) else {
        panic!("cows are implemented");
    };
    let Some(mob) = cow.as_mob() else {
        panic!("a cow is a mob");
    };
    assert!(mob.check_spawn_obstruction(world));

    player_at(
        world,
        "Spectator",
        SPAWN_POS.get_bottom_center(),
        GameType::Spectator,
    );
    assert!(mob.check_spawn_obstruction(world));
    player_at(
        world,
        "Survival",
        SPAWN_POS.get_bottom_center(),
        GameType::Survival,
    );
    assert!(!mob.check_spawn_obstruction(world));
}
