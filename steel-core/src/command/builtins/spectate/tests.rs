use glam::DVec3;
use steel_registry::packets::play::C_SET_CAMERA;
use steel_utils::types::GameType;

use super::super::create_dispatcher;
use crate::bootstrap::init_globals;
use crate::command::{
    brigadier::{CommandDispatcher, NodeId},
    execution::{CommandSource, SteelArgumentType, SteelCommandRuntime},
};
use crate::entity::{Entity as _, RemovalReason};
use crate::test_support::command::{CommandFixture, with_command_fixture};

type Dispatcher = CommandDispatcher<CommandSource, SteelCommandRuntime>;

const PIGS: &str = "@e[type=minecraft:pig,limit=1]";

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

fn spectating_operator(fixture: &CommandFixture) {
    assert!(fixture.operator.set_game_mode(GameType::Spectator));
}

#[test]
fn spectate_graph_matches_vanilla_shape() {
    init_globals();
    let Ok(dispatcher) = create_dispatcher() else {
        panic!("built-in commands should register");
    };
    let spectate = child(&dispatcher, dispatcher.root(), "spectate");
    assert!(is_executable(&dispatcher, spectate));
    let target = child(&dispatcher, spectate, "target");
    assert_eq!(
        dispatcher
            .node(target)
            .and_then(|node| node.argument_type())
            .cloned(),
        Some(SteelArgumentType::entity())
    );
    assert!(is_executable(&dispatcher, target));
    let player = child(&dispatcher, target, "player");
    assert_eq!(
        dispatcher
            .node(player)
            .and_then(|node| node.argument_type())
            .cloned(),
        Some(SteelArgumentType::player())
    );
    assert!(is_executable(&dispatcher, player));
}

#[test]
fn spectating_a_target_sets_the_camera_and_stopping_clears_it() {
    with_command_fixture("spectate-start-stop", |fixture| {
        let pig = fixture.summon("minecraft:pig", DVec3::new(8.5, 64.0, 8.0));
        spectating_operator(fixture);

        let started = fixture.run(&format!("spectate {PIGS}"));
        assert_eq!((started.success, started.result), (true, 1));
        assert_eq!(started.messages, ["Now spectating Pig"]);
        assert!(started.other_packet_ids.contains(&C_SET_CAMERA));
        assert_eq!(
            fixture.operator.camera().map(|camera| camera.id()),
            Some(pig.id())
        );
        assert_eq!(fixture.operator.position(), pig.position());

        let stopped = fixture.run("spectate");
        assert_eq!((stopped.success, stopped.result), (true, 1));
        assert_eq!(stopped.messages, ["No longer spectating an entity"]);
        assert!(stopped.other_packet_ids.contains(&C_SET_CAMERA));
        assert!(fixture.operator.camera().is_none());
    });
}

#[test]
fn spectate_rejects_self_non_spectators_and_untracked_entities() {
    with_command_fixture("spectate-errors", |fixture| {
        fixture.summon("minecraft:pig", DVec3::new(8.5, 64.0, 8.0));
        assert!(fixture.run("summon minecraft:marker 9.5 64 8").success);

        let not_spectator = fixture.run(&format!("spectate {PIGS}"));
        assert_eq!((not_spectator.success, not_spectator.result), (false, 0));
        assert_eq!(
            not_spectator.messages,
            ["Operator is not in spectator mode"]
        );

        spectating_operator(fixture);
        let myself = fixture.run("spectate @s");
        assert_eq!(myself.messages, ["Cannot spectate yourself"]);
        let marker = fixture.run("spectate @e[type=minecraft:marker,limit=1]");
        assert_eq!(marker.messages, ["Marker cannot be spectated"]);
        assert!(fixture.operator.camera().is_none());
    });
}

#[test]
fn spectate_can_move_another_player_into_a_camera() {
    with_command_fixture("spectate-other-player", |fixture| {
        let pig = fixture.summon("minecraft:pig", DVec3::new(8.5, 64.0, 8.0));
        let other = fixture.join_player("Other");
        assert!(other.player.set_game_mode(GameType::Spectator));

        let outcome = fixture.run(&format!("spectate {PIGS} Other"));

        assert_eq!((outcome.success, outcome.result), (true, 1));
        assert_eq!(
            other.player.camera().map(|camera| camera.id()),
            Some(pig.id())
        );
        assert!(fixture.operator.camera().is_none());
    });
}

#[test]
fn camera_follows_the_target_each_tick() {
    with_command_fixture("spectate-follow", |fixture| {
        let pig = fixture.summon("minecraft:pig", DVec3::new(8.5, 64.0, 8.0));
        spectating_operator(fixture);
        fixture.run(&format!("spectate {PIGS}"));

        let moved = DVec3::new(10.5, 64.0, 9.0);
        assert!(pig.try_set_position(moved).is_ok());
        fixture.operator.tick_camera();

        assert_eq!(fixture.operator.position(), moved);
        assert_eq!(
            fixture.operator.camera().map(|camera| camera.id()),
            Some(pig.id())
        );
    });
}

#[test]
fn camera_resets_when_the_target_is_removed() {
    with_command_fixture("spectate-target-removed", |fixture| {
        let pig = fixture.summon("minecraft:pig", DVec3::new(8.5, 64.0, 8.0));
        spectating_operator(fixture);
        fixture.run(&format!("spectate {PIGS}"));

        pig.set_removed(RemovalReason::Discarded);
        fixture.operator.tick_camera();

        assert!(fixture.operator.camera().is_none());
    });
}

#[test]
fn camera_resets_when_the_spectator_sneaks() {
    with_command_fixture("spectate-sneak", |fixture| {
        fixture.summon("minecraft:pig", DVec3::new(8.5, 64.0, 8.0));
        spectating_operator(fixture);
        fixture.run(&format!("spectate {PIGS}"));

        fixture.operator.set_crouching(true);
        fixture.operator.tick_camera();

        assert!(fixture.operator.camera().is_none());
    });
}

#[test]
fn camera_resets_when_leaving_spectator_mode() {
    with_command_fixture("spectate-leave-mode", |fixture| {
        fixture.summon("minecraft:pig", DVec3::new(8.5, 64.0, 8.0));
        spectating_operator(fixture);
        fixture.run(&format!("spectate {PIGS}"));

        assert!(fixture.operator.set_game_mode(GameType::Survival));

        assert!(fixture.operator.camera().is_none());
    });
}
