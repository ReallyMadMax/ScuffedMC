use glam::DVec3;
use steel_registry::vanilla_blocks;
use steel_utils::{BlockPos, types::UpdateFlags};

use super::super::create_dispatcher;
use crate::bootstrap::init_globals;
use crate::command::{
    brigadier::{ArgumentType, CommandDispatcher, NodeId},
    execution::{CommandSource, SteelArgumentType, SteelCommandRuntime},
};
use crate::entity::{Entity as _, SharedEntity};
use crate::scoreboard::ScoreHolder;
use crate::test_support::command::{CommandFixture, with_command_fixture};

type Dispatcher = CommandDispatcher<CommandSource, SteelCommandRuntime>;

const PIGS: &str = "@e[type=minecraft:pig]";
/// Top of the stone floor laid by [`lay_floor`]; entities stand one block above it.
const FLOOR_Y: i32 = 63;
const CHUNK_EDGE: i32 = 16;
const CENTER: f64 = 8.5;
/// Block-center snapping can move an entity this far (per axis) from its spread position.
const SNAP_SLACK: f64 = 1.5;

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

fn argument_type(dispatcher: &Dispatcher, id: NodeId) -> Option<SteelArgumentType> {
    dispatcher
        .node(id)
        .and_then(|node| node.argument_type().cloned())
}

fn is_executable(dispatcher: &Dispatcher, id: NodeId) -> bool {
    matches!(dispatcher.node(id), Some(node) if node.is_executable())
}

fn lay_floor(fixture: &CommandFixture, y: i32) {
    for x in 0..CHUNK_EDGE {
        for z in 0..CHUNK_EDGE {
            assert!(fixture.world.set_block(
                BlockPos::new(x, y, z),
                vanilla_blocks::STONE.default_state(),
                UpdateFlags::UPDATE_NONE,
            ));
        }
    }
}

fn pigs(fixture: &CommandFixture, count: usize) -> Vec<SharedEntity> {
    (0..count)
        .map(|index| {
            fixture.summon(
                "minecraft:pig",
                DVec3::new(3.5 + 4.0 * index as f64, 64.0, 3.5),
            )
        })
        .collect()
}

fn horizontal_distance(first: DVec3, second: DVec3) -> f64 {
    (first.x - second.x).hypot(first.z - second.z)
}

#[test]
fn spreadplayers_graph_matches_vanilla_shape() {
    init_globals();
    let Ok(dispatcher) = create_dispatcher() else {
        panic!("built-in commands should register");
    };
    let root = child(&dispatcher, dispatcher.root(), "spreadplayers");
    let center = child(&dispatcher, root, "center");
    assert_eq!(
        argument_type(&dispatcher, center),
        Some(SteelArgumentType::vec2(true))
    );
    let spread = child(&dispatcher, center, "spreadDistance");
    assert_eq!(
        argument_type(&dispatcher, spread),
        Some(ArgumentType::float(0.0, f32::MAX).into())
    );
    let range = child(&dispatcher, spread, "maxRange");
    assert_eq!(
        argument_type(&dispatcher, range),
        Some(ArgumentType::float(1.0, f32::MAX).into())
    );

    let respect_teams = child(&dispatcher, range, "respectTeams");
    assert_eq!(
        argument_type(&dispatcher, respect_teams),
        Some(ArgumentType::bool().into())
    );
    let targets = child(&dispatcher, respect_teams, "targets");
    assert!(is_executable(&dispatcher, targets));

    let under = child(&dispatcher, range, "under");
    let max_height = child(&dispatcher, under, "maxHeight");
    assert_eq!(
        argument_type(&dispatcher, max_height),
        Some(ArgumentType::integer(i32::MIN, i32::MAX).into())
    );
    let under_teams = child(&dispatcher, max_height, "respectTeams");
    let under_targets = child(&dispatcher, under_teams, "targets");
    assert!(is_executable(&dispatcher, under_targets));
}

#[test]
fn entities_spread_apart_within_range_and_land_on_the_ground() {
    with_command_fixture("spreadplayers-entities", |fixture| {
        lay_floor(fixture, FLOOR_Y);
        let pigs = pigs(fixture, 3);
        let spread = 4.0;
        let range = 7.0;

        let outcome = fixture.run(&format!("spreadplayers 8 8 {spread} {range} false {PIGS}"));

        assert_eq!(
            (outcome.success, outcome.result),
            (true, 3),
            "{:?}",
            outcome.messages
        );
        let [message] = outcome.messages.as_slice() else {
            panic!("expected one message, got {:?}", outcome.messages);
        };
        assert!(
            message.starts_with(
                "Spread 3 entity/entities around 8.5, 8.5 with an average distance of "
            ),
            "{message}"
        );
        let positions: Vec<DVec3> = pigs.iter().map(|pig| pig.position()).collect();
        for position in &positions {
            assert!(
                (position.x - CENTER).abs() <= range + SNAP_SLACK,
                "{position}"
            );
            assert!(
                (position.z - CENTER).abs() <= range + SNAP_SLACK,
                "{position}"
            );
            assert_eq!(position.y, f64::from(FLOOR_Y + 1));
            assert_eq!(position.x.fract().abs(), 0.5, "teleports to block centers");
        }
        for (index, first) in positions.iter().enumerate() {
            for second in &positions[index + 1..] {
                assert!(
                    horizontal_distance(*first, *second) >= spread - SNAP_SLACK * 2.0_f64.sqrt(),
                    "{first} and {second} were not spread apart"
                );
            }
        }
    });
}

#[test]
fn under_limits_the_spawn_height_search() {
    with_command_fixture("spreadplayers-under", |fixture| {
        lay_floor(fixture, FLOOR_Y);
        let ceiling_y = 100;
        lay_floor(fixture, ceiling_y);
        let pig = pigs(fixture, 1).remove(0);

        let outcome = fixture.run(&format!("spreadplayers 8 8 1 7 under 80 false {PIGS}"));
        assert!(outcome.success, "{:?}", outcome.messages);
        assert_eq!(pig.position().y, f64::from(FLOOR_Y + 1));

        let outcome = fixture.run(&format!("spreadplayers 8 8 1 7 false {PIGS}"));
        assert!(outcome.success, "{:?}", outcome.messages);
        assert_eq!(pig.position().y, f64::from(ceiling_y + 1));
    });
}

#[test]
fn impossible_spreads_fail_without_moving_anyone() {
    with_command_fixture("spreadplayers-impossible", |fixture| {
        lay_floor(fixture, FLOOR_Y);
        let pigs = pigs(fixture, 3);
        let before: Vec<DVec3> = pigs.iter().map(|pig| pig.position()).collect();

        let outcome = fixture.run(&format!("spreadplayers 8 8 100 3 false {PIGS}"));

        assert!(!outcome.success);
        let [message] = outcome.messages.as_slice() else {
            panic!("expected one message, got {:?}", outcome.messages);
        };
        assert!(
            message.starts_with(
                "Could not spread 3 entity/entities around 8.5, 8.5 (too many entities for space - try using spread of at most "
            ),
            "{message}"
        );
        let after: Vec<DVec3> = pigs.iter().map(|pig| pig.position()).collect();
        assert_eq!(before, after);
    });
}

#[test]
fn non_players_all_belong_to_the_null_team() {
    with_command_fixture("spreadplayers-null-team", |fixture| {
        lay_floor(fixture, FLOOR_Y);
        let pigs = pigs(fixture, 3);

        let outcome = fixture.run(&format!("spreadplayers 8 8 100 3 true {PIGS}"));

        assert_eq!(
            (outcome.success, outcome.result),
            (true, 1),
            "{:?}",
            outcome.messages
        );
        assert_eq!(
            outcome.messages,
            [
                "Spread 1 team(s) around 8.5, 8.5 with an average distance of Infinity block(s) apart"
            ]
        );
        let first = pigs[0].position();
        assert!(pigs.iter().all(|pig| pig.position() == first));
    });
}

#[test]
fn a_height_below_the_world_floor_is_rejected() {
    with_command_fixture("spreadplayers-invalid-height", |fixture| {
        let min_y = fixture.world.get_min_y();
        let pig = pigs(fixture, 1).remove(0);
        let before = pig.position();

        let outcome = fixture.run(&format!(
            "spreadplayers 8 8 1 7 under {} false {PIGS}",
            min_y - 1
        ));

        assert!(!outcome.success);
        assert_eq!(
            outcome.messages,
            [format!(
                "Invalid maxHeight {}; expected higher than world minimum {min_y}",
                min_y - 1
            )]
        );
        assert_eq!(pig.position(), before);
    });
}

#[test]
fn respecting_teams_gives_each_team_one_shared_position() {
    with_command_fixture("spreadplayers-teams", |fixture| {
        lay_floor(fixture, FLOOR_Y);
        let alpha = fixture.join_player("Alpha");
        let beta = fixture.join_player("Beta");
        let Some(scoreboard) = fixture.server.scoreboards.get(fixture.world.domain()) else {
            panic!("the fixture domain should have a scoreboard");
        };
        let Ok(red) = scoreboard.add_team("red") else {
            panic!("team should be created");
        };
        for name in ["Alpha", "Beta"] {
            assert!(
                scoreboard
                    .add_holder_to_team(&ScoreHolder::new(name), &red)
                    .is_ok()
            );
        }
        let spread = 6.0;

        let outcome = fixture.run(&format!("spreadplayers 8 8 {spread} 7 true @a"));

        assert_eq!(
            (outcome.success, outcome.result),
            (true, 2),
            "{:?}",
            outcome.messages
        );
        assert!(
            outcome.messages[0]
                .starts_with("Spread 2 team(s) around 8.5, 8.5 with an average distance of "),
            "{:?}",
            outcome.messages
        );
        let operator = fixture.operator.position();
        let (alpha, beta) = (alpha.player.position(), beta.player.position());
        assert_eq!((alpha.x, alpha.z), (beta.x, beta.z));
        assert!(
            horizontal_distance(operator, alpha) >= spread - SNAP_SLACK * 2.0_f64.sqrt(),
            "the teamless operator and the red team were not spread apart"
        );
    });
}
