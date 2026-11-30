use std::sync::Arc;

use glam::DVec3;
use steel_registry::vanilla_entities;

use super::super::create_dispatcher;
use super::validate_mount;
use crate::bootstrap::init_globals;
use crate::command::{
    brigadier::{CommandDispatcher, NodeId},
    execution::{CommandSource, SteelArgumentType, SteelCommandRuntime},
};
use crate::entity::{ENTITIES, Entity as _, SharedEntity, init_entities};
use crate::test_support::command::{CommandFixture, with_command_fixture};
use crate::test_support::fresh_test_world;
use crate::world::World;

type Dispatcher = CommandDispatcher<CommandSource, SteelCommandRuntime>;

const PIGS: &str = "@e[type=minecraft:pig,limit=1]";
/// A boarding cooldown that makes vanilla `canRide` refuse the boarding.
const BOARDING_COOLDOWN_TICKS: i32 = 10;
const MINECART: &str = "@e[type=minecraft:minecart,limit=1]";

fn is_executable(dispatcher: &Dispatcher, id: NodeId) -> bool {
    matches!(dispatcher.node(id), Some(node) if node.is_executable())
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

fn pig_and_minecart(fixture: &CommandFixture) -> (SharedEntity, SharedEntity) {
    (
        fixture.summon("minecraft:pig", DVec3::new(8.5, 64.0, 8.0)),
        fixture.summon("minecraft:minecart", DVec3::new(12.5, 64.0, 8.0)),
    )
}

#[test]
fn ride_graph_matches_vanilla_shape() {
    init_globals();
    let Ok(dispatcher) = create_dispatcher() else {
        panic!("built-in commands should register");
    };
    let ride = child(&dispatcher, dispatcher.root(), "ride");
    let target = child(&dispatcher, ride, "target");
    assert_eq!(
        dispatcher
            .node(target)
            .and_then(|node| node.argument_type())
            .cloned(),
        Some(SteelArgumentType::entity())
    );
    let mount = child(&dispatcher, target, "mount");
    let vehicle = child(&dispatcher, mount, "vehicle");
    assert!(is_executable(&dispatcher, vehicle));
    let dismount = child(&dispatcher, target, "dismount");
    assert!(is_executable(&dispatcher, dismount));
}

#[test]
fn mount_and_dismount_move_the_target_on_and_off_the_vehicle() {
    with_command_fixture("ride-mount-dismount", |fixture| {
        let (pig, minecart) = pig_and_minecart(fixture);

        let mounted = fixture.run(&format!("ride {PIGS} mount {MINECART}"));
        assert_eq!((mounted.success, mounted.result), (true, 1));
        assert_eq!(mounted.messages, ["Pig started riding Minecart"]);
        assert_eq!(
            pig.vehicle().map(|vehicle| vehicle.id()),
            Some(minecart.id())
        );

        let dismounted = fixture.run(&format!("ride {PIGS} dismount"));
        assert_eq!((dismounted.success, dismounted.result), (true, 1));
        assert_eq!(dismounted.messages, ["Pig stopped riding Minecart"]);
        assert!(pig.vehicle().is_none());

        let not_riding = fixture.run(&format!("ride {PIGS} dismount"));
        assert!(!not_riding.success);
        assert_eq!(not_riding.messages, ["Pig is not riding any vehicle"]);
    });
}

#[test]
fn mount_forces_the_boarding_past_the_boarding_cooldown() {
    with_command_fixture("ride-force", |fixture| {
        let vehicle = fixture.summon("minecraft:pig", DVec3::new(8.5, 64.0, 8.0));
        let passenger = fixture.summon("minecraft:pig", DVec3::new(10.5, 64.0, 8.0));
        passenger
            .base()
            .set_boarding_cooldown(BOARDING_COOLDOWN_TICKS);
        assert!(!passenger.can_ride(vehicle.as_ref()));

        let forced = fixture.run(
            "ride @e[type=minecraft:pig,x=10.5,y=64,z=8,distance=..1,limit=1] mount @e[type=minecraft:pig,x=8.5,y=64,z=8,distance=..1,limit=1]",
        );

        assert!(forced.success, "{:?}", forced.messages);
        assert_eq!(
            passenger.vehicle().map(|vehicle| vehicle.id()),
            Some(vehicle.id())
        );
    });
}

#[test]
fn mount_rejects_a_target_that_is_already_riding() {
    with_command_fixture("ride-already-riding", |fixture| {
        pig_and_minecart(fixture);
        fixture.run(&format!("ride {PIGS} mount {MINECART}"));

        let again = fixture.run(&format!("ride {PIGS} mount {MINECART}"));

        assert!(!again.success);
        assert_eq!(again.messages, ["Pig is already riding Minecart"]);
    });
}

#[test]
fn mount_rejects_players_as_vehicles() {
    with_command_fixture("ride-player-vehicle", |fixture| {
        pig_and_minecart(fixture);

        let outcome = fixture.run(&format!("ride {PIGS} mount Operator"));

        assert!(!outcome.success);
        assert_eq!(outcome.messages, ["Players can't be ridden"]);
    });
}

#[test]
fn mount_rejects_loops_through_the_target_and_its_passengers() {
    with_command_fixture("ride-loop", |fixture| {
        pig_and_minecart(fixture);
        let itself = fixture.run(&format!("ride {PIGS} mount {PIGS}"));
        assert!(!itself.success);
        assert_eq!(
            itself.messages,
            ["Can't mount entity on itself or any of its passengers"]
        );

        fixture.run(&format!("ride {PIGS} mount {MINECART}"));
        let cycle = fixture.run(&format!("ride {MINECART} mount {PIGS}"));
        assert!(!cycle.success);
        assert_eq!(cycle.messages, itself.messages);
    });
}

#[test]
fn mount_reports_a_generic_failure_when_the_vehicle_cannot_carry_passengers() {
    with_command_fixture("ride-generic-failure", |fixture| {
        let (pig, _) = pig_and_minecart(fixture);
        fixture.run("summon minecraft:marker 3 64 8");

        let outcome = fixture.run(&format!(
            "ride {PIGS} mount @e[type=minecraft:marker,limit=1]"
        ));

        assert!(!outcome.success);
        assert_eq!(outcome.messages, ["Pig couldn't start riding Marker"]);
        assert!(pig.vehicle().is_none());
    });
}

#[test]
fn players_can_be_mounted_and_dismounted() {
    with_command_fixture("ride-player", |fixture| {
        let (_, minecart) = pig_and_minecart(fixture);

        let mounted = fixture.run(&format!("ride Operator mount {MINECART}"));
        assert!(mounted.success, "{:?}", mounted.messages);
        assert_eq!(
            fixture.operator.vehicle().map(|vehicle| vehicle.id()),
            Some(minecart.id())
        );

        let dismounted = fixture.run("ride Operator dismount");
        assert_eq!(dismounted.messages, ["Operator stopped riding Minecart"]);
        assert!(fixture.operator.vehicle().is_none());
    });
}

#[test]
fn mount_rejects_a_vehicle_in_another_world() {
    init_globals();
    init_entities();
    let first = fresh_test_world("ride-first-world");
    let second = fresh_test_world("ride-second-world");
    let create = |entity_type, world: &Arc<World>| -> SharedEntity {
        let Some(registry) = ENTITIES.get() else {
            panic!("entity registry should be initialized");
        };
        let Some(entity) = registry.create(entity_type, DVec3::ZERO, Arc::downgrade(world)) else {
            panic!("entity should be creatable");
        };
        entity
    };
    let pig = create(&vanilla_entities::PIG, &first.world);
    let minecart = create(&vanilla_entities::MINECART, &second.world);

    let Err(error) = validate_mount(&pig, &minecart) else {
        panic!("mounting across worlds should be rejected");
    };

    assert!(
        error
            .to_string()
            .contains("commands.ride.mount.failure.wrong_dimension"),
        "{error}"
    );
}
