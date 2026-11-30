use std::io::Cursor;

use glam::DVec3;
use steel_protocol::packet_traits::EncodedPacket;
use steel_registry::packets::play::C_LEVEL_PARTICLES;
use steel_registry::particle_type::{DustParticleOptions, ParticleData};
use steel_registry::vanilla_particle_types;
use steel_utils::RgbColor;
use steel_utils::codec::VarInt;
use steel_utils::serial::ReadFrom;

use super::super::create_dispatcher;
use crate::bootstrap::init_globals;
use crate::command::brigadier::{ArgumentType, CommandDispatcher, NodeId};
use crate::command::execution::{
    CommandSource, SteelArgumentType, SteelCommandContext, SteelCommandRuntime, argument, literal,
};
use crate::entity::Entity as _;
use crate::player::Player;
use crate::test_support::command::{packet_id, with_command_fixture};

type Dispatcher = CommandDispatcher<CommandSource, SteelCommandRuntime>;

/// Where the fixture players stand and the particles appear.
const ORIGIN: DVec3 = DVec3::new(8.5, 64.0, 8.5);
/// Farther than vanilla's 32-block normal particle range but inside the 512-block forced range.
const FAR_AWAY: DVec3 = DVec3::new(108.5, 64.0, 8.5);

/// The fields of a received `CLevelParticles` packet the command controls.
#[derive(Debug, PartialEq)]
struct ReceivedParticles {
    particle: ParticleData,
    override_limiter: bool,
    always_show: bool,
    position: DVec3,
    spread: [f32; 3],
    speed: f32,
    count: i32,
}

fn read<T: ReadFrom>(cursor: &mut Cursor<&[u8]>) -> T {
    match T::read(cursor) {
        Ok(value) => value,
        Err(error) => panic!("particle packet field should decode: {error}"),
    }
}

fn received_particles(packets: &[EncodedPacket]) -> Vec<ReceivedParticles> {
    packets
        .iter()
        .filter(|packet| packet_id(packet) == C_LEVEL_PARTICLES)
        .map(|packet| {
            let mut cursor = Cursor::new(packet.encoded_data.as_slice());
            read::<VarInt>(&mut cursor);
            read::<VarInt>(&mut cursor);
            let particle = read::<ParticleData>(&mut cursor);
            let override_limiter = read::<u8>(&mut cursor) != 0;
            let always_show = read::<u8>(&mut cursor) != 0;
            let position = DVec3::new(read(&mut cursor), read(&mut cursor), read(&mut cursor));
            let spread = [read(&mut cursor), read(&mut cursor), read(&mut cursor)];
            let speed = read::<f32>(&mut cursor);
            let _: [f32; 2] = [read(&mut cursor), read(&mut cursor)];
            let count = read::<VarInt>(&mut cursor).0;
            ReceivedParticles {
                particle,
                override_limiter,
                always_show,
                position,
                spread,
                speed,
                count,
            }
        })
        .collect()
}

fn move_to(player: &Player, position: DVec3) {
    assert!(
        player.teleport_to(position).is_ok(),
        "{position} should be reachable"
    );
}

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
        .and_then(|node| node.argument_type())
        .cloned()
}

fn is_executable(dispatcher: &Dispatcher, id: NodeId) -> bool {
    matches!(dispatcher.node(id), Some(node) if node.is_executable())
}

#[test]
fn particle_graph_matches_vanilla_shape() {
    init_globals();
    let Ok(dispatcher) = create_dispatcher() else {
        panic!("built-in commands should register");
    };
    let particle = child(&dispatcher, dispatcher.root(), "particle");
    assert!(matches!(dispatcher.node(particle), Some(node) if node.is_restricted()));
    assert!(!is_executable(&dispatcher, particle));

    let name = child(&dispatcher, particle, "name");
    assert_eq!(
        argument_type(&dispatcher, name),
        Some(SteelArgumentType::particle())
    );
    assert!(is_executable(&dispatcher, name));
    let pos = child(&dispatcher, name, "pos");
    assert_eq!(
        argument_type(&dispatcher, pos),
        Some(SteelArgumentType::vec3(true))
    );
    assert!(is_executable(&dispatcher, pos));
    let delta = child(&dispatcher, pos, "delta");
    assert_eq!(
        argument_type(&dispatcher, delta),
        Some(SteelArgumentType::vec3(false))
    );
    assert!(!is_executable(&dispatcher, delta));
    let speed = child(&dispatcher, delta, "speed");
    assert_eq!(
        argument_type(&dispatcher, speed),
        Some(SteelArgumentType::from(ArgumentType::float(0.0, f32::MAX)))
    );
    assert!(!is_executable(&dispatcher, speed));
    let count = child(&dispatcher, speed, "count");
    assert_eq!(
        argument_type(&dispatcher, count),
        Some(SteelArgumentType::from(ArgumentType::integer(0, i32::MAX)))
    );
    assert!(is_executable(&dispatcher, count));
    for mode in ["force", "normal"] {
        let mode = child(&dispatcher, count, mode);
        assert!(is_executable(&dispatcher, mode));
        let viewers = child(&dispatcher, mode, "viewers");
        assert_eq!(
            argument_type(&dispatcher, viewers),
            Some(SteelArgumentType::players())
        );
        assert!(is_executable(&dispatcher, viewers));
    }
}

#[test]
fn particle_defaults_to_one_still_particle_for_every_player_in_range() {
    with_command_fixture("particle-defaults", |fixture| {
        move_to(&fixture.operator, ORIGIN);
        let viewer = fixture.join_player("Viewer");
        move_to(&viewer.player, ORIGIN);
        let distant = fixture.join_player("Distant");
        move_to(&distant.player, FAR_AWAY);

        let outcome = fixture.run("particle minecraft:flame 8.5 65 8.5");
        assert_eq!((outcome.success, outcome.result), (true, 2));
        assert_eq!(outcome.messages, ["Displaying particle minecraft:flame"]);
        assert_eq!(
            received_particles(&viewer.take_packets()),
            [ReceivedParticles {
                particle: ParticleData::simple(&vanilla_particle_types::FLAME),
                override_limiter: false,
                always_show: false,
                position: DVec3::new(8.5, 65.0, 8.5),
                spread: [0.0; 3],
                speed: 0.0,
                count: 0,
            }]
        );
        assert!(received_particles(&distant.take_packets()).is_empty());

        let at_source = fixture.run("particle minecraft:flame");
        assert_eq!((at_source.success, at_source.result), (true, 2));
        let received = received_particles(&viewer.take_packets());
        assert_eq!(
            received
                .iter()
                .map(|particles| particles.position)
                .collect::<Vec<_>>(),
            [fixture.operator.position()]
        );
    });
}

#[test]
fn force_reaches_distant_viewers_with_the_override_limiter_flag() {
    with_command_fixture("particle-force", |fixture| {
        move_to(&fixture.operator, ORIGIN);
        let distant = fixture.join_player("Distant");
        move_to(&distant.player, FAR_AWAY);

        let outcome = fixture.run(
            "particle minecraft:dust{color:16711680,scale:2.0f} 8.5 64 8.5 1 2 3 0.25 7 force Distant",
        );
        assert_eq!((outcome.success, outcome.result), (true, 1));
        assert_eq!(outcome.messages, ["Displaying particle minecraft:dust"]);
        assert_eq!(
            received_particles(&distant.take_packets()),
            [ReceivedParticles {
                particle: ParticleData::new(
                    &vanilla_particle_types::DUST,
                    DustParticleOptions::new(RgbColor::new(0xFF_0000), 2.0)
                ),
                override_limiter: true,
                always_show: false,
                position: ORIGIN,
                spread: [1.0, 2.0, 3.0],
                speed: 0.25,
                count: 7,
            }]
        );
    });
}

#[test]
fn particle_fails_when_no_viewer_receives_it() {
    with_command_fixture("particle-unseen", |fixture| {
        move_to(&fixture.operator, ORIGIN);
        let distant = fixture.join_player("Distant");
        move_to(&distant.player, FAR_AWAY);

        for command in [
            "particle minecraft:flame 8.5 64 8.5 0 0 0 0 1 normal Distant",
            "particle minecraft:flame 1000 64 1000 0 0 0 0 1",
        ] {
            let outcome = fixture.run(command);
            assert_eq!((outcome.success, outcome.result), (false, 0), "{command}");
            assert_eq!(
                outcome.messages,
                ["The particle was not visible for anybody"],
                "{command}"
            );
        }
        assert!(received_particles(&distant.take_packets()).is_empty());
    });
}

#[test]
fn optional_arguments_are_absent_or_propagate_real_lookup_errors() {
    with_command_fixture("particle-optional-argument", |fixture| {
        let probe = literal("optional_probe").then(
            argument(
                "value",
                SteelArgumentType::from(ArgumentType::integer(0, 9)),
            )
            .executes(
                // The argument is an integer, so reading it as coordinates is a real error.
                |context| {
                    super::optional_argument(context, "value", SteelCommandContext::coordinates)
                        .map(|_| 1)
                },
            ),
        );
        let absent = literal("optional_absent").executes(|context| {
            super::optional_argument(context, "value", SteelCommandContext::coordinates)
                .map(|value| i32::from(value.is_none()))
        });
        {
            let mut dispatcher = fixture.server.command_dispatcher_for_tests().write();
            assert!(dispatcher.register(probe).is_ok());
            assert!(dispatcher.register(absent).is_ok());
        }

        assert_eq!(fixture.run("optional_absent").result, 1);
        let outcome = fixture.run("optional_probe 5");
        assert!(
            !outcome.success,
            "a mistyped argument must not read as absent"
        );
    });
}
