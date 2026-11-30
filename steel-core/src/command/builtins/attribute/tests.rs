use glam::DVec3;
use steel_registry::vanilla_attributes;

use super::super::create_dispatcher;
use crate::bootstrap::init_globals;
use crate::command::{
    brigadier::{ArgumentType, CommandDispatcher, NodeId},
    execution::{CommandSource, SteelArgumentType, SteelCommandRuntime},
};
use crate::entity::SharedEntity;
use crate::test_support::command::{CommandFixture, with_command_fixture};

type Dispatcher = CommandDispatcher<CommandSource, SteelCommandRuntime>;

const PIG_TARGET: &str = "@e[type=minecraft:pig,limit=1]";
const PIG_MAX_HEALTH: f64 = 10.0;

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

fn pig(fixture: &CommandFixture) -> SharedEntity {
    fixture.summon("minecraft:pig", DVec3::new(8.5, 64.0, 8.0))
}

fn max_health(entity: &SharedEntity) -> f64 {
    let Some(living) = entity.as_living_entity() else {
        panic!("pig should be living");
    };
    living
        .attributes()
        .lock()
        .required_value(vanilla_attributes::MAX_HEALTH)
}

#[test]
fn attribute_graph_matches_vanilla_shape() {
    init_globals();
    let Ok(dispatcher) = create_dispatcher() else {
        panic!("built-in commands should register");
    };
    let attribute = child(&dispatcher, dispatcher.root(), "attribute");
    let target = child(&dispatcher, attribute, "target");
    assert_eq!(
        dispatcher
            .node(target)
            .and_then(|node| node.argument_type())
            .cloned(),
        Some(SteelArgumentType::entity())
    );
    let attribute_argument = child(&dispatcher, target, "attribute");
    assert_eq!(
        dispatcher
            .node(attribute_argument)
            .and_then(|node| node.argument_type())
            .cloned(),
        Some(SteelArgumentType::attribute())
    );

    let get = child(&dispatcher, attribute_argument, "get");
    let scale = child(&dispatcher, get, "scale");
    assert_eq!(
        dispatcher
            .node(scale)
            .and_then(|node| node.argument_type())
            .cloned(),
        Some(ArgumentType::double(f64::MIN, f64::MAX).into())
    );

    let base = child(&dispatcher, attribute_argument, "base");
    for name in ["set", "get", "reset"] {
        child(&dispatcher, base, name);
    }

    let modifier = child(&dispatcher, attribute_argument, "modifier");
    let add = child(&dispatcher, modifier, "add");
    let add_id = child(&dispatcher, add, "id");
    assert_eq!(
        dispatcher
            .node(add_id)
            .and_then(|node| node.argument_type())
            .cloned(),
        Some(SteelArgumentType::identifier())
    );
    let value = child(&dispatcher, add_id, "value");
    for operation in ["add_value", "add_multiplied_base", "add_multiplied_total"] {
        let operation = child(&dispatcher, value, operation);
        assert!(is_executable(&dispatcher, operation));
    }

    let remove = child(&dispatcher, modifier, "remove");
    let remove_id = child(&dispatcher, remove, "id");
    assert_eq!(
        dispatcher
            .node(remove_id)
            .and_then(|node| node.argument_type())
            .cloned(),
        Some(SteelArgumentType::attribute_modifier_id())
    );
    let value_literal = child(&dispatcher, modifier, "value");
    let value_get = child(&dispatcher, value_literal, "get");
    child(&dispatcher, value_get, "id");
}

#[test]
fn get_reports_the_value_and_scales_the_result_to_an_integer() {
    with_command_fixture("attribute-get", |fixture| {
        pig(fixture);

        let plain = fixture.run(&format!("attribute {PIG_TARGET} minecraft:max_health get"));
        assert_eq!((plain.success, plain.result), (true, 10));
        assert_eq!(
            plain.messages,
            ["The value of attribute Max Health for entity Pig is 10.0"]
        );

        let scaled = fixture.run(&format!(
            "attribute {PIG_TARGET} minecraft:max_health get 2.55"
        ));
        assert_eq!(scaled.result, 25);
    });
}

#[test]
fn base_set_get_and_reset_use_the_entity_type_default() {
    with_command_fixture("attribute-base", |fixture| {
        let pig = pig(fixture);

        let set = fixture.run(&format!(
            "attribute {PIG_TARGET} minecraft:max_health base set 40"
        ));
        assert_eq!((set.success, set.result), (true, 1));
        assert_eq!(
            set.messages,
            ["The base value for attribute Max Health for entity Pig set to 40.0"]
        );
        assert!((max_health(&pig) - 40.0).abs() < f64::EPSILON);

        let get = fixture.run(&format!(
            "attribute {PIG_TARGET} minecraft:max_health base get 0.5"
        ));
        assert_eq!(get.result, 20);
        assert_eq!(
            get.messages,
            ["The base value of attribute Max Health for entity Pig is 40.0"]
        );

        let reset = fixture.run(&format!(
            "attribute {PIG_TARGET} minecraft:max_health base reset"
        ));
        assert_eq!(
            reset.messages,
            ["The base value for attribute Max Health for entity Pig reset to default 10.0"]
        );
        assert!((max_health(&pig) - PIG_MAX_HEALTH).abs() < f64::EPSILON);
    });
}

#[test]
fn modifiers_combine_by_operation_and_report_their_amount() {
    with_command_fixture("attribute-modifiers", |fixture| {
        let pig = pig(fixture);
        let run = |tail: &str| {
            fixture.run(&format!(
                "attribute {PIG_TARGET} minecraft:max_health {tail}"
            ))
        };

        let added = run("modifier add test:flat 5 add_value");
        assert_eq!((added.success, added.result), (true, 1));
        assert_eq!(
            added.messages,
            ["Added modifier test:flat to attribute Max Health for entity Pig"]
        );
        run("modifier add test:base 1 add_multiplied_base");
        run("modifier add test:total 0.5 add_multiplied_total");
        // ((10 + 5) + (10 + 5) * 1) * (1 + 0.5)
        assert!((max_health(&pig) - 45.0).abs() < f64::EPSILON);

        let amount = run("modifier value get test:base 10");
        assert_eq!(amount.result, 10);
        assert_eq!(
            amount.messages,
            ["The value of modifier test:base on attribute Max Health for entity Pig is 1.0"]
        );

        let removed = run("modifier remove test:base");
        assert_eq!(
            removed.messages,
            ["Removed modifier test:base from attribute Max Health for entity Pig"]
        );
        // (10 + 5) * 1.5
        assert!((max_health(&pig) - 22.5).abs() < f64::EPSILON);
    });
}

#[test]
fn modifier_errors_follow_vanilla() {
    with_command_fixture("attribute-modifier-errors", |fixture| {
        pig(fixture);
        let run = |tail: &str| {
            fixture.run(&format!(
                "attribute {PIG_TARGET} minecraft:max_health {tail}"
            ))
        };
        run("modifier add test:flat 5 add_value");

        let duplicate = run("modifier add test:flat 1 add_value");
        assert!(!duplicate.success);
        assert_eq!(
            duplicate.messages,
            ["Modifier test:flat is already present on attribute Max Health for entity Pig"]
        );

        let missing_remove = run("modifier remove test:absent");
        assert!(!missing_remove.success);
        assert_eq!(
            missing_remove.messages,
            ["Attribute Max Health for entity Pig has no modifier test:absent"]
        );

        let missing_value = run("modifier value get test:absent");
        assert_eq!(missing_value.messages, missing_remove.messages);
    });
}

#[test]
fn attribute_and_entity_errors_follow_vanilla() {
    with_command_fixture("attribute-target-errors", |fixture| {
        pig(fixture);
        let no_attribute = "Entity Pig has no attribute Attack Damage";
        for tail in [
            "get",
            "base get",
            "base set 1",
            "base reset",
            "modifier add test:a 1 add_value",
        ] {
            let outcome = fixture.run(&format!(
                "attribute {PIG_TARGET} minecraft:attack_damage {tail}"
            ));
            assert!(!outcome.success, "{tail}");
            assert_eq!(outcome.messages, [no_attribute], "{tail}");
        }

        fixture.summon("minecraft:minecart", DVec3::new(2.5, 64.0, 8.0));
        let not_living =
            fixture.run("attribute @e[type=minecraft:minecart,limit=1] minecraft:max_health get");
        assert!(!not_living.success);
        assert_eq!(
            not_living.messages,
            ["Minecart is not a valid entity for this command"]
        );
    });
}

#[test]
fn modifier_ids_are_suggested_from_the_selected_entity() {
    with_command_fixture("attribute-modifier-suggestions", |fixture| {
        pig(fixture);
        let prefix = format!("attribute {PIG_TARGET} minecraft:max_health modifier");
        fixture.run(&format!("{prefix} add test:flat 5 add_value"));

        assert_eq!(
            fixture.suggestions(&format!("{prefix} remove ")),
            ["test:flat"]
        );
        assert_eq!(
            fixture.suggestions(&format!("{prefix} value get ")),
            ["test:flat"]
        );
        assert!(fixture.suggestions(&format!("{prefix} add ")).is_empty());
    });
}
