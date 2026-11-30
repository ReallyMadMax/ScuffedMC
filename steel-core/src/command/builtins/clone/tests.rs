use std::slice;
use std::sync::Arc;

use steel_registry::data_components::vanilla_components::CUSTOM_NAME;
use steel_registry::{
    blocks::block_state_ext::BlockStateExt as _, vanilla_blocks,
    vanilla_game_rules::MAX_BLOCK_MODIFICATIONS,
};
use steel_utils::{BlockPos, BlockStateId, types::UpdateFlags};
use text_components::TextComponent;
use tokio::runtime::Builder;

use super::super::create_dispatcher;
use crate::bootstrap::init_globals;
use crate::command::{
    brigadier::{CommandDispatcher, NodeId},
    execution::{CommandSource, SteelArgumentType, SteelCommandRuntime},
    sender::CommandSender,
};
use crate::config::ResolvedDomainConfig;
use crate::entity::init_entities;
use crate::permission::PermissionSubjectIndex;
use crate::server::test_server_with_worlds_and_config;
use crate::test_support::command::{
    CommandFixture, CommandOutcome, run_command_for_result, with_command_fixture,
};
use crate::test_support::{
    fresh_test_derived_world, fresh_test_world_in_domain, insert_ready_full_chunk,
    test_runtime_config,
};
use crate::world::World;
use steel_utils::ChunkPos;

type Dispatcher = CommandDispatcher<CommandSource, SteelCommandRuntime>;

const ROW_Y: i32 = 64;

fn child(dispatcher: &Dispatcher, parent: NodeId, name: &str) -> NodeId {
    let Some(children) = dispatcher.children(parent) else {
        panic!("parent node should exist");
    };
    let Some(child) = children.iter().copied().find(|child| {
        dispatcher
            .node(*child)
            .is_some_and(|node| node.name() == name)
    }) else {
        panic!("child {name} should exist");
    };
    child
}

fn is_executable(dispatcher: &Dispatcher, id: NodeId) -> bool {
    matches!(dispatcher.node(id), Some(node) if node.is_executable())
}

fn set(world: &Arc<World>, x: i32, state: BlockStateId) {
    assert!(world.set_block(BlockPos::new(x, ROW_Y, 1), state, UpdateFlags::UPDATE_NONE));
}

fn block_at(world: &World, x: i32) -> BlockStateId {
    world.get_block_state(BlockPos::new(x, ROW_Y, 1))
}

/// Stone, dirt, air along x = 1..=3.
fn stone_dirt_air_row(world: &Arc<World>) {
    set(world, 1, vanilla_blocks::STONE.default_state());
    set(world, 2, vanilla_blocks::DIRT.default_state());
}

fn clone_row(fixture: &CommandFixture, suffix: &str) -> CommandOutcome {
    fixture.run(&format!(
        "clone 1 {ROW_Y} 1 3 {ROW_Y} 1 11 {ROW_Y} 1 {suffix}"
    ))
}

#[test]
fn clone_graph_matches_vanilla_shape() {
    init_globals();
    let Ok(dispatcher) = create_dispatcher() else {
        panic!("built-in commands should register");
    };
    let clone = child(&dispatcher, dispatcher.root(), "clone");
    let block_pos = Some(SteelArgumentType::block_pos());
    let world = Some(SteelArgumentType::world());

    let from = child(&dispatcher, clone, "from");
    let source_dimension = child(&dispatcher, from, "sourceDimension");
    assert_eq!(
        dispatcher
            .node(source_dimension)
            .and_then(|node| node.argument_type().cloned()),
        world
    );
    let begin = child(&dispatcher, source_dimension, "begin");
    assert_eq!(
        dispatcher
            .node(begin)
            .and_then(|node| node.argument_type().cloned()),
        block_pos
    );

    let begin = child(&dispatcher, clone, "begin");
    let end = child(&dispatcher, begin, "end");
    let destination = child(&dispatcher, end, "destination");
    assert!(is_executable(&dispatcher, destination));
    let to = child(&dispatcher, end, "to");
    let target_dimension = child(&dispatcher, to, "targetDimension");
    let to_destination = child(&dispatcher, target_dimension, "destination");
    assert!(is_executable(&dispatcher, to_destination));

    for destination in [destination, to_destination] {
        let strict = child(&dispatcher, destination, "strict");
        assert!(is_executable(&dispatcher, strict));
        for base in [destination, strict] {
            for mode in ["replace", "masked"] {
                let mode = child(&dispatcher, base, mode);
                assert!(is_executable(&dispatcher, mode));
                for force in ["force", "move", "normal"] {
                    let force = child(&dispatcher, mode, force);
                    assert!(is_executable(&dispatcher, force));
                }
            }
            let filtered = child(&dispatcher, base, "filtered");
            let filter = child(&dispatcher, filtered, "filter");
            assert!(is_executable(&dispatcher, filter));
            let move_mode = child(&dispatcher, filter, "move");
            assert!(is_executable(&dispatcher, move_mode));
        }
    }
}

#[test]
fn replace_copies_every_block_including_air() {
    with_command_fixture("clone-replace", |fixture| {
        stone_dirt_air_row(&fixture.world);
        set(&fixture.world, 11, vanilla_blocks::GLASS.default_state());
        set(&fixture.world, 13, vanilla_blocks::GLASS.default_state());

        let outcome = clone_row(fixture, "replace");

        assert_eq!(
            (outcome.success, outcome.result),
            (true, 3),
            "{:?}",
            outcome.messages
        );
        assert_eq!(outcome.messages, ["Successfully cloned 3 block(s)"]);
        assert_eq!(
            block_at(&fixture.world, 11),
            vanilla_blocks::STONE.default_state()
        );
        assert_eq!(
            block_at(&fixture.world, 12),
            vanilla_blocks::DIRT.default_state()
        );
        assert!(block_at(&fixture.world, 13).is_air());
        assert_eq!(
            block_at(&fixture.world, 1),
            vanilla_blocks::STONE.default_state()
        );
    });
}

#[test]
fn masked_keeps_destination_blocks_under_source_air() {
    with_command_fixture("clone-masked", |fixture| {
        stone_dirt_air_row(&fixture.world);
        set(&fixture.world, 13, vanilla_blocks::GLASS.default_state());

        let outcome = clone_row(fixture, "masked");

        assert_eq!((outcome.success, outcome.result), (true, 2));
        assert_eq!(
            block_at(&fixture.world, 11),
            vanilla_blocks::STONE.default_state()
        );
        assert_eq!(
            block_at(&fixture.world, 13),
            vanilla_blocks::GLASS.default_state()
        );
    });
}

#[test]
fn filtered_copies_only_matching_blocks() {
    with_command_fixture("clone-filtered", |fixture| {
        stone_dirt_air_row(&fixture.world);

        let outcome = clone_row(fixture, "filtered minecraft:dirt");

        assert_eq!((outcome.success, outcome.result), (true, 1));
        assert!(block_at(&fixture.world, 11).is_air());
        assert_eq!(
            block_at(&fixture.world, 12),
            vanilla_blocks::DIRT.default_state()
        );
    });
}

#[test]
fn move_clears_the_source_after_copying() {
    with_command_fixture("clone-move", |fixture| {
        stone_dirt_air_row(&fixture.world);

        let outcome = clone_row(fixture, "replace move");

        assert_eq!((outcome.success, outcome.result), (true, 3));
        assert_eq!(
            block_at(&fixture.world, 11),
            vanilla_blocks::STONE.default_state()
        );
        assert!(block_at(&fixture.world, 1).is_air());
        assert!(block_at(&fixture.world, 2).is_air());
    });
}

#[test]
fn overlapping_areas_fail_unless_forced() {
    with_command_fixture("clone-overlap", |fixture| {
        stone_dirt_air_row(&fixture.world);
        let command = format!("clone 1 {ROW_Y} 1 3 {ROW_Y} 1 2 {ROW_Y} 1");

        let refused = fixture.run(&command);
        assert!(!refused.success);
        assert_eq!(
            refused.messages,
            ["The source and destination areas cannot overlap"]
        );
        assert!(block_at(&fixture.world, 3).is_air());

        let forced = fixture.run(&format!("{command} replace force"));
        assert_eq!((forced.success, forced.result), (true, 3));
        assert_eq!(
            block_at(&fixture.world, 1),
            vanilla_blocks::STONE.default_state()
        );
        assert_eq!(
            block_at(&fixture.world, 2),
            vanilla_blocks::STONE.default_state()
        );
        assert_eq!(
            block_at(&fixture.world, 3),
            vanilla_blocks::DIRT.default_state()
        );
    });
}

#[test]
fn block_limit_and_unloaded_destination_fail_before_mutation() {
    with_command_fixture("clone-preflight", |fixture| {
        stone_dirt_air_row(&fixture.world);
        assert!(fixture.world.set_game_rule(&MAX_BLOCK_MODIFICATIONS, 2));

        let too_big = clone_row(fixture, "replace");
        assert!(!too_big.success);
        assert_eq!(
            too_big.messages,
            ["Too many blocks in the specified area (maximum 2, but specified 3)"]
        );
        assert!(block_at(&fixture.world, 11).is_air());

        assert!(
            fixture
                .world
                .set_game_rule(&MAX_BLOCK_MODIFICATIONS, 32_768)
        );
        let unloaded = fixture.run(&format!("clone 1 {ROW_Y} 1 3 {ROW_Y} 1 100 {ROW_Y} 100"));
        assert!(!unloaded.success);
        assert_eq!(unloaded.messages, ["That position is not loaded"]);
    });
}

#[test]
fn a_filter_matching_nothing_reports_failure() {
    with_command_fixture("clone-nothing", |fixture| {
        stone_dirt_air_row(&fixture.world);

        let outcome = clone_row(fixture, "filtered minecraft:glass");

        assert!(!outcome.success);
        assert_eq!(outcome.messages, ["No blocks were cloned"]);
    });
}

#[test]
fn block_entity_data_and_components_are_copied() {
    with_command_fixture("clone-block-entity", |fixture| {
        let setup = fixture.run(&format!(
            "setblock 1 {ROW_Y} 1 minecraft:chest{{CustomName:'\"Loot\"'}}"
        ));
        assert!(setup.success, "{:?}", setup.messages);
        let source = BlockPos::new(1, ROW_Y, 1);
        let Some(source_entity) = fixture.world.get_block_entity(source) else {
            panic!("chest should have a block entity");
        };
        let mut components = source_entity.base().stored_components();
        components.set(CUSTOM_NAME, Some(TextComponent::plain("Vault")));
        source_entity.base().set_components(components);

        let outcome = clone_row(fixture, "replace");

        assert!(outcome.success, "{:?}", outcome.messages);
        let Some(copy) = fixture.world.get_block_entity(BlockPos::new(11, ROW_Y, 1)) else {
            panic!("clone should create the destination block entity");
        };
        assert_eq!(
            copy.save_without_metadata(),
            source_entity.save_without_metadata()
        );
        assert!(
            copy.base().stored_components().has(CUSTOM_NAME),
            "the stored components should have been copied"
        );
    });
}

#[test]
fn scheduled_block_ticks_follow_the_cloned_blocks() {
    with_command_fixture("clone-ticks", |fixture| {
        stone_dirt_air_row(&fixture.world);
        fixture.world.schedule_block_tick_default(
            BlockPos::new(1, ROW_Y, 1),
            &vanilla_blocks::STONE,
            5,
        );
        fixture.world.schedule_block_tick_default(
            BlockPos::new(20, ROW_Y, 1),
            &vanilla_blocks::STONE,
            5,
        );

        let outcome = clone_row(fixture, "replace");

        assert!(outcome.success, "{:?}", outcome.messages);
        assert!(
            fixture
                .world
                .has_scheduled_block_tick(BlockPos::new(11, ROW_Y, 1), &vanilla_blocks::STONE)
        );
        assert!(
            !fixture
                .world
                .has_scheduled_block_tick(BlockPos::new(30, ROW_Y, 1), &vanilla_blocks::STONE)
        );
    });
}

#[test]
fn clone_copies_between_dimensions() {
    init_globals();
    init_entities();
    let primary = fresh_test_world_in_domain("clone_dimensions", "source");
    let secondary = fresh_test_derived_world(&primary.world, "target");
    let (source, target) = (&primary.world, &secondary.world);
    insert_ready_full_chunk(source, ChunkPos::new(0, 0));
    insert_ready_full_chunk(target, ChunkPos::new(0, 0));
    let domain = ResolvedDomainConfig {
        name: source.domain().to_owned(),
        default_world: source.key.clone(),
        worlds: vec![source.key.clone(), target.key.clone()],
    };
    let runtime = Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("test runtime should initialize");
    let server = runtime
        .block_on(test_server_with_worlds_and_config(
            domain.name.clone(),
            slice::from_ref(&domain),
            &[Arc::clone(source), Arc::clone(target)],
            PermissionSubjectIndex::new(),
            test_runtime_config(1),
        ))
        .expect("test server should initialize");
    stone_dirt_air_row(source);
    set(target, 11, vanilla_blocks::GLASS.default_state());
    let console = CommandSource::new(CommandSender::Console, Arc::clone(&server));

    let (success, result) = run_command_for_result(
        &server,
        console,
        &format!("clone 1 {ROW_Y} 1 3 {ROW_Y} 1 to target 11 {ROW_Y} 1"),
    );

    assert_eq!((success, result), (true, 3));
    assert_eq!(block_at(target, 11), vanilla_blocks::STONE.default_state());
    assert_eq!(block_at(target, 12), vanilla_blocks::DIRT.default_state());
    assert!(block_at(source, 11).is_air());
}
