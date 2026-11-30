use std::sync::Arc;

use glam::DVec3;
use rustc_hash::FxHashSet;
use simdnbt::owned::{NbtCompound, NbtTag};
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::{
    BlockStateProperties, BoolProperty, CreakingHeartState, EnumProperty,
};
use steel_registry::item_stack::ItemStack;
use steel_registry::vanilla_block_tags::BlockTag;
use steel_registry::{
    vanilla_block_entity_types, vanilla_blocks, vanilla_damage_types, vanilla_entities,
    vanilla_items, vanilla_world_clocks,
};
use steel_utils::axis::Axis;
use steel_utils::types::{InteractionHand, UpdateFlags};
use steel_utils::{
    BlockPos, BlockStateId, ChunkPos, Direction, Downcast as _, SectionPos, UuidExt as _, WorldAabb,
};
use uuid::Uuid;

use super::CreakingHeartBlockEntity;
use crate::behavior::blocks::multiface_face_property;
use crate::behavior::{
    BLOCK_BEHAVIORS, BlockHitResult, BlockPlaceContext, PlacementOrientation, PlacementSource,
};
use crate::block_entity::{BLOCK_ENTITIES, BlockEntity as _};
use crate::bootstrap::init_globals;
use crate::entity::damage::DamageSource;
use crate::entity::entities::{CreakingEntity, ExperienceOrbEntity};
use crate::entity::next_entity_id;
use crate::entity::{Entity as _, LivingEntity as _, Mob as _, RemovalReason, SharedEntity};
use crate::player::{Player, ResetReason};
use crate::test_support::{
    TestPlayerBuilder, TestWorld, advance_test_game_time_to, fresh_test_world,
    insert_ready_full_chunk,
};
use crate::world::explosion::{ExplosionInteraction, ExplosionOptions};
use crate::world::{LevelReader as _, World};

const HEART_POS: BlockPos = BlockPos::new(8, 65, 8);
const FLOOR_Y: i32 = 63;
/// Overworld clock ticks inside vanilla's `creaking_active` window (12600 to 23401).
const MIDNIGHT_TICKS: i64 = 18_000;
const NOON_TICKS: i64 = 6_000;
/// Long enough for several 20-to-24-tick heart updates.
const UPDATE_WINDOW_TICKS: usize = 100;
const STATE: &EnumProperty<CreakingHeartState> = &BlockStateProperties::CREAKING_HEART_STATE;
const NATURAL: &BoolProperty = &BlockStateProperties::NATURAL;

/// A world whose heart chunk has a stone floor below the heart's lower log.
fn heart_world(key: &'static str, clock_ticks: i64) -> TestWorld {
    init_globals();
    let fixture = fresh_test_world(key);
    let world = &fixture.world;
    let chunk = ChunkPos::from_block_pos(HEART_POS);
    insert_ready_full_chunk(world, chunk);
    place_floor(world, chunk);
    world.set_clock_total_ticks(&vanilla_world_clocks::OVERWORLD, clock_ticks);
    fixture
}

fn place_floor(world: &Arc<World>, chunk: ChunkPos) {
    let xs = SectionPos::section_to_block_coord(chunk.0.x, 0)
        ..SectionPos::section_to_block_coord(chunk.0.x + 1, 0);
    let zs = SectionPos::section_to_block_coord(chunk.0.y, 0)
        ..SectionPos::section_to_block_coord(chunk.0.y + 1, 0);
    for x in xs {
        for z in zs.clone() {
            assert!(world.set_block(
                BlockPos::new(x, FLOOR_Y, z),
                vanilla_blocks::STONE.default_state(),
                UpdateFlags::UPDATE_ALL,
            ));
        }
    }
}

fn pale_oak_log(axis: Axis) -> BlockStateId {
    vanilla_blocks::PALE_OAK_LOG
        .default_state()
        .set_value(&BlockStateProperties::AXIS, axis)
}

/// Places pale oak logs on both sides of the heart along `side_axis`, oriented along `log_axis`.
fn place_logs(world: &Arc<World>, side_axis: Axis, log_axis: Axis) {
    let positive = Direction::positive_for_axis(side_axis);
    for direction in [positive, positive.opposite()] {
        assert!(world.set_block(
            HEART_POS.relative(direction),
            pale_oak_log(log_axis),
            UpdateFlags::UPDATE_ALL,
        ));
    }
}

fn heart(state: CreakingHeartState, natural: bool) -> BlockStateId {
    vanilla_blocks::CREAKING_HEART
        .default_state()
        .set_value(STATE, state)
        .set_value(NATURAL, natural)
}

fn place_heart(world: &Arc<World>, state: CreakingHeartState, natural: bool) {
    assert!(world.set_block(HEART_POS, heart(state, natural), UpdateFlags::UPDATE_ALL));
}

/// An awake natural heart between upright logs, as pale oak trees grow them.
fn awake_heart(key: &'static str) -> TestWorld {
    let fixture = heart_world(key, MIDNIGHT_TICKS);
    place_logs(&fixture.world, Axis::Y, Axis::Y);
    place_heart(&fixture.world, CreakingHeartState::Awake, true);
    fixture
}

fn with_heart<R>(world: &World, f: impl FnOnce(&CreakingHeartBlockEntity) -> R) -> R {
    let Some(block_entity) = world.get_block_entity(HEART_POS) else {
        panic!("the heart has no block entity");
    };
    let Some(heart) = block_entity.downcast_ref::<CreakingHeartBlockEntity>() else {
        panic!("the block entity is not a creaking heart");
    };
    f(heart)
}

fn heart_state(world: &World) -> CreakingHeartState {
    world.get_block_state(HEART_POS).get_value(STATE)
}

fn tick_heart(world: &Arc<World>, ticks: usize) {
    for _ in 0..ticks {
        advance_test_game_time_to(world, world.game_time() + 1);
        with_heart(world, |heart| heart.tick(world));
    }
}

fn spawn_creaking(world: &Arc<World>, position: DVec3) -> Arc<CreakingEntity> {
    let creaking = Arc::new(CreakingEntity::new(
        &vanilla_entities::CREAKING,
        next_entity_id(),
        position,
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<CreakingEntity>::clone(&creaking))
        .expect("creaking should attach to the loaded chunk");
    creaking.set_transient(HEART_POS);
    creaking
}

/// Spawns a creaking bound to the heart and links the heart to it.
fn linked_creaking(world: &Arc<World>, position: DVec3) -> Arc<CreakingEntity> {
    let creaking = spawn_creaking(world, position);
    let shared: SharedEntity = Arc::<CreakingEntity>::clone(&creaking);
    with_heart(world, |heart| heart.set_creaking_info(&shared));
    creaking
}

fn tick_creaking(world: &World, creaking: &Arc<CreakingEntity>) {
    advance_test_game_time_to(world, world.game_time() + 1);
    Arc::<CreakingEntity>::clone(creaking).tick();
}

fn spawn_player(world: &Arc<World>, position: DVec3) -> Arc<Player> {
    let player = TestPlayerBuilder::new(Arc::clone(world), "Woodcutter", next_entity_id()).build();
    player.set_client_loaded(true);
    assert!(player.try_set_position(position).is_ok());
    assert!(world.add_player(Arc::clone(&player), ResetReason::InitialJoin));
    player
}

fn player_attack(player: &Arc<Player>) -> DamageSource {
    let attacker: SharedEntity = Arc::<Player>::clone(player);
    DamageSource::direct(&vanilla_damage_types::PLAYER_ATTACK, attacker)
}

fn analog_output(world: &World) -> i32 {
    let state = world.get_block_state(HEART_POS);
    BLOCK_BEHAVIORS
        .get_behavior(state.get_block())
        .get_analog_output_signal(state, world, HEART_POS, Direction::North)
}

fn experience_around_heart(world: &World) -> i32 {
    let center = HEART_POS.get_center();
    world
        .get_entities_in_aabb(&WorldAabb::of_size(center, 4.0, 4.0, 4.0))
        .iter()
        .filter_map(|entity| entity.as_ref().downcast_ref::<ExperienceOrbEntity>())
        .map(|orb| orb.value() * orb.count())
        .sum()
}

/// Every resin clump face around the heart, as its clump and the face's 3D data value.
fn resin_faces(world: &World) -> FxHashSet<(BlockPos, i32)> {
    let mut faces = FxHashSet::default();
    for x in -3..=3 {
        for y in -3..=3 {
            for z in -3..=3 {
                let pos = HEART_POS.offset(x, y, z);
                let state = world.get_block_state(pos);
                if state.get_block() != &vanilla_blocks::RESIN_CLUMP {
                    continue;
                }
                for face in Direction::ALL {
                    if state.get_value(multiface_face_property(face)) {
                        faces.insert((pos, face.get_3d_data_value()));
                    }
                }
            }
        }
    }
    faces
}

fn scheduled_tick(world: &Arc<World>) {
    let state = world.get_block_state(HEART_POS);
    BLOCK_BEHAVIORS
        .get_behavior(state.get_block())
        .tick(state, world, HEART_POS);
}

#[test]
fn an_uprooted_heart_between_aligned_logs_wakes_by_night_and_sleeps_by_day() {
    for (key, clock_ticks, expected) in [
        (
            "creaking_heart_tick_night",
            MIDNIGHT_TICKS,
            CreakingHeartState::Awake,
        ),
        (
            "creaking_heart_tick_day",
            NOON_TICKS,
            CreakingHeartState::Dormant,
        ),
    ] {
        let fixture = heart_world(key, clock_ticks);
        let world = &fixture.world;
        place_logs(world, Axis::Y, Axis::Y);
        place_heart(world, CreakingHeartState::Uprooted, false);

        scheduled_tick(world);

        assert_eq!(heart_state(world), expected, "{key}");
    }
}

#[test]
fn a_heart_without_two_aligned_logs_stays_uprooted() {
    let fixture = heart_world("creaking_heart_missing_logs", MIDNIGHT_TICKS);
    let world = &fixture.world;
    place_heart(world, CreakingHeartState::Uprooted, false);
    scheduled_tick(world);
    assert_eq!(heart_state(world), CreakingHeartState::Uprooted, "no logs");

    place_logs(world, Axis::Y, Axis::X);
    scheduled_tick(world);
    assert_eq!(
        heart_state(world),
        CreakingHeartState::Uprooted,
        "logs must run along the heart's axis"
    );

    place_logs(world, Axis::Y, Axis::Y);
    assert!(world.set_block(
        HEART_POS.above(),
        vanilla_blocks::OAK_LOG.default_state(),
        UpdateFlags::UPDATE_ALL,
    ));
    scheduled_tick(world);
    assert_eq!(
        heart_state(world),
        CreakingHeartState::Uprooted,
        "both logs must be pale oak"
    );
}

#[test]
fn placement_takes_the_clicked_axis_and_wakes_between_its_logs() {
    let fixture = heart_world("creaking_heart_placement", MIDNIGHT_TICKS);
    let world = &fixture.world;
    place_logs(world, Axis::X, Axis::X);
    let mut stack = ItemStack::new(&vanilla_items::CREAKING_HEART);
    let source = PlacementSource::direct(
        None,
        InteractionHand::MainHand,
        &mut stack,
        PlacementOrientation::Directional {
            direction: Direction::North,
        },
        false,
    );
    let clicked = HEART_POS.relative(Direction::West);
    let context = BlockPlaceContext::new(
        world,
        source,
        &BlockHitResult {
            location: clicked.get_center(),
            direction: Direction::East,
            block_pos: clicked,
            miss: false,
            inside: false,
            world_border_hit: false,
        },
    );

    let placed = BLOCK_BEHAVIORS
        .get_behavior(&vanilla_blocks::CREAKING_HEART)
        .get_state_for_placement(&context)
        .expect("a creaking heart is always placeable");

    assert_eq!(placed.get_value(&BlockStateProperties::AXIS), Axis::X);
    assert_eq!(placed.get_value(STATE), CreakingHeartState::Awake);
    assert!(
        !placed.get_value(NATURAL),
        "only worldgen hearts are natural"
    );
}

#[test]
fn an_unlinked_heart_whose_logs_are_gone_uproots() {
    let fixture = heart_world("creaking_heart_uproots", MIDNIGHT_TICKS);
    let world = &fixture.world;
    place_heart(world, CreakingHeartState::Awake, true);

    tick_heart(world, UPDATE_WINDOW_TICKS);

    assert_eq!(heart_state(world), CreakingHeartState::Uprooted);
}

#[test]
fn a_heart_between_its_logs_follows_the_creaking_active_window() {
    let fixture = heart_world("creaking_heart_follows_night", MIDNIGHT_TICKS);
    let world = &fixture.world;
    place_logs(world, Axis::Y, Axis::Y);
    place_heart(world, CreakingHeartState::Dormant, true);
    tick_heart(world, UPDATE_WINDOW_TICKS);
    assert_eq!(heart_state(world), CreakingHeartState::Awake);

    world.set_clock_total_ticks(&vanilla_world_clocks::OVERWORLD, NOON_TICKS);
    tick_heart(world, UPDATE_WINDOW_TICKS);
    assert_eq!(heart_state(world), CreakingHeartState::Dormant);
}

fn creakings_near_heart(world: &World) -> Vec<SharedEntity> {
    let center = HEART_POS.get_center();
    world
        .get_entities_in_aabb(&WorldAabb::of_size(center, 40.0, 40.0, 40.0))
        .into_iter()
        .filter(|entity| entity.entity_type() == &vanilla_entities::CREAKING)
        .collect()
}

/// Loads and floors every chunk within the heart's spawn range.
fn floored_spawn_area(key: &'static str, clock_ticks: i64) -> TestWorld {
    let fixture = heart_world(key, clock_ticks);
    let world = &fixture.world;
    for chunk in ChunkPos::from_block_pos(HEART_POS).neighbors() {
        insert_ready_full_chunk(world, chunk);
        place_floor(world, chunk);
    }
    place_logs(world, Axis::Y, Axis::Y);
    fixture
}

#[test]
fn an_awake_heart_spawns_and_links_a_creaking_near_a_player() {
    let fixture = floored_spawn_area("creaking_heart_spawns", MIDNIGHT_TICKS);
    let world = &fixture.world;
    place_heart(world, CreakingHeartState::Awake, true);
    let _player = spawn_player(world, DVec3::new(12.5, 64.0, 8.5));

    tick_heart(world, UPDATE_WINDOW_TICKS);

    let creakings = creakings_near_heart(world);
    let [creaking] = creakings.as_slice() else {
        panic!("expected one creaking, found {}", creakings.len());
    };
    let creaking = creaking
        .downcast_ref::<CreakingEntity>()
        .expect("the spawned entity is a creaking");
    assert_eq!(creaking.home_pos(), Some(HEART_POS));
    assert!(with_heart(world, |heart| heart.is_protector(creaking)));
    let below = BlockPos::from(creaking.position()).below();
    assert!(
        !world.get_block_state(below).is_air(),
        "it spawns standing on a collider"
    );
}

#[test]
fn a_heart_spawns_nothing_by_day_or_without_a_nearby_player() {
    let day_fixture = floored_spawn_area("creaking_heart_no_spawn_day", NOON_TICKS);
    let day = &day_fixture.world;
    place_heart(day, CreakingHeartState::Dormant, true);
    let _player = spawn_player(day, DVec3::new(12.5, 64.0, 8.5));
    tick_heart(day, UPDATE_WINDOW_TICKS);
    assert!(
        creakings_near_heart(day).is_empty(),
        "dormant hearts spawn nothing"
    );

    let alone_fixture = floored_spawn_area("creaking_heart_no_spawn_alone", MIDNIGHT_TICKS);
    let alone = &alone_fixture.world;
    place_heart(alone, CreakingHeartState::Awake, true);
    let _far_player = spawn_player(alone, DVec3::new(8.5, 64.0, 8.5 + 33.0));
    tick_heart(alone, UPDATE_WINDOW_TICKS);
    assert!(
        creakings_near_heart(alone).is_empty(),
        "a player 33 blocks away is out of detection range"
    );
}

#[test]
fn a_linked_creaking_is_invulnerable_while_its_heart_stands() {
    let fixture = awake_heart("creaking_heart_protects");
    let world = &fixture.world;
    let creaking = linked_creaking(world, DVec3::new(8.5, 64.0, 12.5));
    let player = spawn_player(world, DVec3::new(10.5, 64.0, 12.5));
    let health = creaking.get_health();

    assert!(creaking.hurt_server(world, &player_attack(&player), 1.0));
    assert_eq!(creaking.get_health(), health);
    for _ in 0..UPDATE_WINDOW_TICKS {
        tick_creaking(world, &creaking);
    }

    assert!(
        !creaking.is_dead_or_dying(),
        "its heart keeps protecting it"
    );
}

#[test]
fn a_heart_bound_creaking_its_heart_does_not_protect_dies() {
    let fixture = awake_heart("creaking_heart_unprotected");
    let world = &fixture.world;
    let protector = linked_creaking(world, DVec3::new(8.5, 64.0, 12.5));
    let stray = spawn_creaking(world, DVec3::new(12.5, 64.0, 8.5));

    tick_creaking(world, &stray);
    tick_creaking(world, &protector);

    assert!(
        stray.is_dead_or_dying(),
        "the heart protects another creaking"
    );
    assert!(!protector.is_dead_or_dying());

    assert!(world.set_block(
        HEART_POS,
        vanilla_blocks::AIR.default_state(),
        UpdateFlags::UPDATE_NONE,
    ));
    tick_creaking(world, &protector);
    assert!(protector.is_dead_or_dying(), "its heart is gone");
}

#[test]
fn removing_the_heart_tears_its_creaking_down() {
    let fixture = awake_heart("creaking_heart_removed");
    let world = &fixture.world;
    let creaking = linked_creaking(world, DVec3::new(8.5, 64.0, 12.5));

    assert!(world.set_block(
        HEART_POS,
        vanilla_blocks::AIR.default_state(),
        UpdateFlags::UPDATE_ALL,
    ));

    assert_eq!(creaking.removal_reason(), Some(RemovalReason::Discarded));
}

#[test]
fn a_player_breaking_a_natural_heart_kills_its_creaking_and_drops_experience() {
    let fixture = awake_heart("creaking_heart_player_break");
    let world = &fixture.world;
    let creaking = linked_creaking(world, DVec3::new(8.5, 64.0, 12.5));
    let player = spawn_player(world, DVec3::new(10.5, 64.0, 8.5));
    let state = world.get_block_state(HEART_POS);

    let _ = BLOCK_BEHAVIORS
        .get_behavior(state.get_block())
        .player_will_destroy(state, world, HEART_POS, &player);

    assert!(creaking.is_tearing_down());
    assert!(creaking.is_dead_or_dying());
    assert!(!with_heart(world, |heart| heart.is_protector(&creaking)));
    let experience = experience_around_heart(world);
    assert!((20..=24).contains(&experience), "experience={experience}");
}

#[test]
fn a_placed_heart_drops_no_experience() {
    let fixture = heart_world("creaking_heart_placed_break", MIDNIGHT_TICKS);
    let world = &fixture.world;
    place_logs(world, Axis::Y, Axis::Y);
    place_heart(world, CreakingHeartState::Awake, false);
    let player = spawn_player(world, DVec3::new(10.5, 64.0, 8.5));
    let state = world.get_block_state(HEART_POS);

    let _ = BLOCK_BEHAVIORS
        .get_behavior(state.get_block())
        .player_will_destroy(state, world, HEART_POS, &player);

    assert_eq!(experience_around_heart(world), 0);
}

#[test]
fn an_explosion_kills_the_creaking_and_credits_its_player_source() {
    let fixture = awake_heart("creaking_heart_explosion");
    let world = &fixture.world;
    let creaking = linked_creaking(world, DVec3::new(8.5, 64.0, 12.5));
    let player = spawn_player(world, DVec3::new(8.5, 64.0, 4.5));
    let mut options = ExplosionOptions::new(HEART_POS.get_center(), 4.0, ExplosionInteraction::Tnt);
    options.source = Some(Arc::<Player>::clone(&player) as SharedEntity);

    world.explode(options);

    assert!(world.get_block_state(HEART_POS).is_air());
    assert!(creaking.is_tearing_down());
    assert!(creaking.is_dead_or_dying());
    let experience = experience_around_heart(world);
    assert!((20..=24).contains(&experience), "experience={experience}");
}

#[test]
fn hurting_a_protected_creaking_grows_resin_on_the_heart_logs() {
    let fixture = awake_heart("creaking_heart_resin");
    let world = &fixture.world;
    let creaking = linked_creaking(world, DVec3::new(8.5, 64.0, 12.5));
    let player = spawn_player(world, DVec3::new(10.5, 64.0, 12.5));

    assert!(creaking.hurt_server(world, &player_attack(&player), 1.0));

    let faces = resin_faces(world);
    assert!((2..=3).contains(&faces.len()), "faces={faces:?}");
    for (pos, face) in &faces {
        let support = world.get_block_state(pos.relative(Direction::from_3d_data_value(*face)));
        assert!(
            support.get_block().has_tag(&BlockTag::PALE_OAK_LOGS),
            "resin clings to the heart's logs"
        );
    }

    with_heart(world, CreakingHeartBlockEntity::creaking_hurt);
    assert_eq!(
        resin_faces(world),
        faces,
        "the heart grows no resin while its trail is still emitting"
    );
}

#[test]
fn a_dormant_heart_grows_no_resin() {
    let fixture = heart_world("creaking_heart_dormant_resin", NOON_TICKS);
    let world = &fixture.world;
    place_logs(world, Axis::Y, Axis::Y);
    place_heart(world, CreakingHeartState::Dormant, true);
    let creaking = linked_creaking(world, DVec3::new(8.5, 64.0, 12.5));
    let player = spawn_player(world, DVec3::new(10.5, 64.0, 12.5));

    assert!(creaking.hurt_server(world, &player_attack(&player), 1.0));

    assert!(resin_faces(world).is_empty());
}

#[test]
fn the_comparator_output_falls_with_the_creaking_distance() {
    let fixture = awake_heart("creaking_heart_comparator");
    let world = &fixture.world;
    assert_eq!(analog_output(world), 0, "no creaking, no signal");

    let bottom_center = HEART_POS.get_bottom_center();
    for (distance, expected) in [(0.0, 15), (8.0, 12), (16.0, 8), (31.0, 1), (32.0, 0)] {
        let _creaking = linked_creaking(world, bottom_center + DVec3::new(0.0, distance, 0.0));
        tick_heart(world, 1);
        assert_eq!(analog_output(world), expected, "distance={distance}");
    }

    let _creaking = linked_creaking(world, bottom_center);
    tick_heart(world, 1);
    assert_eq!(analog_output(world), 15);
    assert!(world.set_block(
        HEART_POS,
        heart(CreakingHeartState::Uprooted, true),
        UpdateFlags::UPDATE_NONE,
    ));
    assert_eq!(analog_output(world), 0, "an uprooted heart reads as empty");
}

#[test]
fn a_creaking_too_far_from_its_heart_is_torn_down() {
    let fixture = awake_heart("creaking_heart_too_far");
    let world = &fixture.world;
    let bottom_center = HEART_POS.get_bottom_center();
    let near = linked_creaking(world, bottom_center + DVec3::new(0.0, 34.0, 0.0));
    tick_heart(world, UPDATE_WINDOW_TICKS);
    assert!(!near.is_removed(), "34 blocks is still close enough");

    let far = linked_creaking(world, bottom_center + DVec3::new(0.0, 34.5, 0.0));
    tick_heart(world, UPDATE_WINDOW_TICKS);
    assert_eq!(far.removal_reason(), Some(RemovalReason::Discarded));
    assert!(!with_heart(world, |heart| heart.is_protector(&far)));
}

#[test]
fn daybreak_tears_down_a_creaking_unless_it_must_persist() {
    let fixture = awake_heart("creaking_heart_daybreak");
    let world = &fixture.world;
    let persistent = linked_creaking(world, DVec3::new(8.5, 64.0, 12.5));
    persistent.set_persistence_required();
    world.set_clock_total_ticks(&vanilla_world_clocks::OVERWORLD, NOON_TICKS);
    tick_heart(world, UPDATE_WINDOW_TICKS);
    assert!(
        !persistent.is_removed(),
        "persistent creakings outlive the night"
    );

    let transient = linked_creaking(world, DVec3::new(8.5, 64.0, 12.5));
    tick_heart(world, UPDATE_WINDOW_TICKS);
    assert_eq!(transient.removal_reason(), Some(RemovalReason::Discarded));
}

fn saved_creaking_uuid(heart: &CreakingHeartBlockEntity) -> Option<Uuid> {
    let mut nbt = NbtCompound::new();
    heart.save_additional(&mut nbt);
    match nbt.get("creaking") {
        Some(NbtTag::IntArray(ints)) => Uuid::from_int_array(ints),
        Some(other) => panic!("creaking is saved as an int array, not {other:?}"),
        None => None,
    }
}

#[test]
fn the_link_round_trips_through_nbt_and_resolves_by_uuid() {
    let fixture = awake_heart("creaking_heart_nbt");
    let world = &fixture.world;
    let creaking = linked_creaking(world, DVec3::new(8.5, 64.0, 12.5));
    let saved = with_heart(world, |heart| {
        let mut nbt = NbtCompound::new();
        heart.save_additional(&mut nbt);
        nbt
    });
    assert_eq!(
        with_heart(world, saved_creaking_uuid),
        Some(creaking.uuid())
    );

    let loaded = BLOCK_ENTITIES
        .create(
            &vanilla_block_entity_types::CREAKING_HEART,
            Arc::downgrade(world),
            HEART_POS,
            world.get_block_state(HEART_POS),
        )
        .expect("the creaking heart block entity is registered");
    loaded
        .load_with_owned_components(&saved)
        .expect("saved heart NBT reloads");
    let loaded = loaded
        .downcast_ref::<CreakingHeartBlockEntity>()
        .expect("the registry builds creaking hearts");

    assert!(
        loaded.is_protector(&creaking),
        "the UUID resolves to the creaking"
    );
    assert_eq!(saved_creaking_uuid(loaded), Some(creaking.uuid()));
}

#[test]
fn an_unresolved_link_expires_after_the_grace_period() {
    let fixture = awake_heart("creaking_heart_grace");
    let world = &fixture.world;
    let missing = Uuid::from_u128(0x0123_4567_89ab_cdef_0123_4567_89ab_cdef);
    let mut nbt = NbtCompound::new();
    nbt.insert(
        "creaking",
        NbtTag::IntArray(missing.to_int_array().to_vec()),
    );
    with_heart(world, |heart| {
        heart
            .load_with_owned_components(&nbt)
            .expect("heart NBT loads");
    });

    tick_heart(world, super::TICKS_GRACE_PERIOD as usize - 1);
    assert_eq!(with_heart(world, saved_creaking_uuid), Some(missing));

    tick_heart(world, 1);
    assert_eq!(with_heart(world, saved_creaking_uuid), None);
}
