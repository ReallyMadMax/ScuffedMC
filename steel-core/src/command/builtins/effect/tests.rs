use glam::DVec3;
use steel_registry::{vanilla_attributes, vanilla_mob_effects};

use super::super::create_dispatcher;
use crate::bootstrap::init_globals;
use crate::command::{
    brigadier::{ArgumentType, CommandDispatcher, NodeId},
    execution::{CommandSource, SteelCommandRuntime},
};
use crate::entity::{LivingEntity, SharedEntity};
use crate::test_support::command::{CommandFixture, with_command_fixture};

type Dispatcher = CommandDispatcher<CommandSource, SteelCommandRuntime>;

const PIG: &str = "minecraft:pig";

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

fn living(entity: &SharedEntity) -> &dyn LivingEntity {
    let Some(living) = entity.as_living_entity() else {
        panic!("entity should be living");
    };
    living
}

fn pig_at(fixture: &CommandFixture, x: f64) -> SharedEntity {
    fixture.summon(PIG, DVec3::new(x, 64.0, 8.0))
}

#[test]
fn effect_graph_matches_vanilla_shape() {
    init_globals();
    let Ok(dispatcher) = create_dispatcher() else {
        panic!("built-in commands should register");
    };
    let effect = child(&dispatcher, dispatcher.root(), "effect");

    let clear = child(&dispatcher, effect, "clear");
    assert!(is_executable(&dispatcher, clear));
    let clear_targets = child(&dispatcher, clear, "targets");
    assert!(is_executable(&dispatcher, clear_targets));
    let clear_effect = child(&dispatcher, clear_targets, "effect");
    assert!(is_executable(&dispatcher, clear_effect));

    let give = child(&dispatcher, effect, "give");
    let targets = child(&dispatcher, give, "targets");
    let effect_argument = child(&dispatcher, targets, "effect");
    let seconds = child(&dispatcher, effect_argument, "seconds");
    assert_eq!(
        dispatcher
            .node(seconds)
            .and_then(|node| node.argument_type())
            .cloned(),
        Some(ArgumentType::integer(1, 1_000_000).into())
    );
    let amplifier = child(&dispatcher, seconds, "amplifier");
    let hide_particles = child(&dispatcher, amplifier, "hideParticles");
    assert!(is_executable(&dispatcher, hide_particles));
    let infinite = child(&dispatcher, effect_argument, "infinite");
    let infinite_amplifier = child(&dispatcher, infinite, "amplifier");
    let infinite_hide = child(&dispatcher, infinite_amplifier, "hideParticles");
    assert!(is_executable(&dispatcher, infinite_hide));
}

#[test]
fn give_defaults_to_ten_minutes_with_particles() {
    with_command_fixture("effect-give-default", |fixture| {
        let pig = pig_at(fixture, 8.5);
        let outcome = fixture.run("effect give @e[type=minecraft:pig] minecraft:speed");

        assert_eq!(
            (outcome.success, outcome.result),
            (true, 1),
            "{:?}",
            outcome.messages
        );
        assert_eq!(outcome.messages, ["Applied effect Speed to Pig"]);
        let Some(speed) = living(&pig).mob_effect(vanilla_mob_effects::SPEED) else {
            panic!("pig should have speed");
        };
        assert_eq!(speed.duration(), 600);
        assert_eq!(speed.amplifier(), 0);
        assert!(speed.is_visible());
    });
}

#[test]
fn give_converts_seconds_and_applies_amplifier_and_hidden_particles() {
    with_command_fixture("effect-give-explicit", |fixture| {
        let outcome = fixture.run("effect give Operator minecraft:strength 10 2 true");

        assert_eq!(outcome.messages, ["Applied effect Strength to Operator"]);
        let Some(strength) = living_operator(fixture).mob_effect(vanilla_mob_effects::STRENGTH)
        else {
            panic!("operator should have strength");
        };
        assert_eq!(strength.duration(), 200);
        assert_eq!(strength.amplifier(), 2);
        assert!(!strength.is_visible());
    });
}

fn living_operator(fixture: &CommandFixture) -> &dyn LivingEntity {
    fixture.operator.as_ref()
}

#[test]
fn give_infinite_uses_the_infinite_duration_sentinel() {
    with_command_fixture("effect-give-infinite", |fixture| {
        fixture.run("effect give Operator minecraft:speed infinite 1");

        let Some(speed) = living_operator(fixture).mob_effect(vanilla_mob_effects::SPEED) else {
            panic!("operator should have speed");
        };
        assert!(speed.is_infinite_duration());
        assert_eq!(speed.amplifier(), 1);
    });
}

#[test]
fn instantaneous_effects_default_to_one_tick_and_keep_seconds_unscaled() {
    with_command_fixture("effect-give-instant", |fixture| {
        let pig = pig_at(fixture, 8.5);
        fixture.run("effect give @e[type=minecraft:pig] minecraft:instant_damage");
        let Some(default) = living(&pig).mob_effect(vanilla_mob_effects::INSTANT_DAMAGE) else {
            panic!("pig should have instant damage");
        };
        assert_eq!(default.duration(), 1);

        fixture.run("effect clear @e[type=minecraft:pig]");
        fixture.run("effect give @e[type=minecraft:pig] minecraft:instant_damage 5");
        let Some(explicit) = living(&pig).mob_effect(vanilla_mob_effects::INSTANT_DAMAGE) else {
            panic!("pig should have instant damage");
        };
        assert_eq!(explicit.duration(), 5);
    });
}

#[test]
fn give_fails_when_every_target_is_immune_or_not_living() {
    with_command_fixture("effect-give-failures", |fixture| {
        let _horse = fixture.summon("minecraft:zombie_horse", DVec3::new(8.5, 64.0, 8.0));
        let immune = fixture.run("effect give @e[type=minecraft:zombie_horse] minecraft:poison");
        assert!(!immune.success);
        assert_eq!(
            immune.messages,
            [
                "Unable to apply this effect (target is either immune to effects, or has something stronger)"
            ]
        );

        let _marker = fixture.summon("minecraft:minecart", DVec3::new(2.5, 64.0, 8.0));
        let not_living = fixture.run("effect give @e[type=minecraft:minecart] minecraft:speed");
        assert_eq!(not_living.messages, immune.messages);
    });
}

#[test]
fn give_fails_when_the_target_has_something_stronger() {
    with_command_fixture("effect-give-stronger", |fixture| {
        fixture.run("effect give Operator minecraft:speed 100 3");
        let weaker = fixture.run("effect give Operator minecraft:speed 10 0");
        assert!(!weaker.success);
        assert_eq!(
            weaker.messages,
            [
                "Unable to apply this effect (target is either immune to effects, or has something stronger)"
            ]
        );
        let Some(speed) = living_operator(fixture).mob_effect(vanilla_mob_effects::SPEED) else {
            panic!("operator should keep speed");
        };
        assert_eq!((speed.duration(), speed.amplifier()), (2000, 3));
    });
}

#[test]
fn give_counts_each_changed_target_and_reports_the_multiple_message() {
    with_command_fixture("effect-give-multiple", |fixture| {
        let first = pig_at(fixture, 8.5);
        let second = pig_at(fixture, 10.5);
        let outcome = fixture.run("effect give @e[type=minecraft:pig] minecraft:speed 5");

        assert_eq!((outcome.success, outcome.result), (true, 2));
        assert_eq!(outcome.messages, ["Applied effect Speed to 2 targets"]);
        assert!(living(&first).has_mob_effect(vanilla_mob_effects::SPEED));
        assert!(living(&second).has_mob_effect(vanilla_mob_effects::SPEED));
    });
}

#[test]
fn clear_removes_every_effect_and_their_attribute_modifiers() {
    with_command_fixture("effect-clear-all", |fixture| {
        let pig = pig_at(fixture, 8.5);
        let base = living(&pig)
            .attributes()
            .lock()
            .required_value(vanilla_attributes::MOVEMENT_SPEED);
        fixture.run("effect give @e[type=minecraft:pig] minecraft:speed 100");
        fixture.run("effect give @e[type=minecraft:pig] minecraft:glowing 100");
        assert!(
            living(&pig)
                .attributes()
                .lock()
                .required_value(vanilla_attributes::MOVEMENT_SPEED)
                > base
        );

        let outcome = fixture.run("effect clear @e[type=minecraft:pig]");

        assert_eq!((outcome.success, outcome.result), (true, 1));
        assert_eq!(outcome.messages, ["Removed every effect from Pig"]);
        assert!(living(&pig).active_mob_effects().is_empty());
        let restored = living(&pig)
            .attributes()
            .lock()
            .required_value(vanilla_attributes::MOVEMENT_SPEED);
        assert!((restored - base).abs() < f64::EPSILON);

        let again = fixture.run("effect clear @e[type=minecraft:pig]");
        assert!(!again.success);
        assert_eq!(again.messages, ["Target has no effects to remove"]);
    });
}

#[test]
fn clear_without_targets_uses_the_command_source() {
    with_command_fixture("effect-clear-self", |fixture| {
        fixture.run("effect give Operator minecraft:speed 100");

        let outcome = fixture.run("effect clear");

        assert_eq!(outcome.messages, ["Removed every effect from Operator"]);
        assert!(living_operator(fixture).active_mob_effects().is_empty());
    });
}

#[test]
fn clear_specific_effect_reports_single_multiple_and_missing() {
    with_command_fixture("effect-clear-specific", |fixture| {
        let first = pig_at(fixture, 8.5);
        let second = pig_at(fixture, 10.5);
        fixture.run("effect give @e[type=minecraft:pig] minecraft:speed 100");
        fixture.run("effect give @e[type=minecraft:pig] minecraft:glowing 100");

        let multiple = fixture.run("effect clear @e[type=minecraft:pig] minecraft:speed");
        assert_eq!((multiple.success, multiple.result), (true, 2));
        assert_eq!(multiple.messages, ["Removed effect Speed from 2 targets"]);
        assert!(!living(&first).has_mob_effect(vanilla_mob_effects::SPEED));
        assert!(living(&second).has_mob_effect(vanilla_mob_effects::GLOWING));

        let missing = fixture.run("effect clear @e[type=minecraft:pig] minecraft:speed");
        assert!(!missing.success);
        assert_eq!(
            missing.messages,
            ["Target doesn't have the requested effect"]
        );

        fixture.run("effect give Operator minecraft:speed 100");
        let single = fixture.run("effect clear Operator minecraft:speed");
        assert_eq!(single.messages, ["Removed effect Speed from Operator"]);
    });
}
