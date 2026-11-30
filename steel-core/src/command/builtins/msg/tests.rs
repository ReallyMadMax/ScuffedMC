use steel_registry::{RegistryEntry, chat_type::ChatType, vanilla_chat_types};

use super::super::create_dispatcher;
use crate::bootstrap::init_globals;
use crate::command::signing_context::{CommandSigningContext, SignedArgument};
use crate::command::{
    brigadier::{CommandDispatcher, NodeId},
    execution::{CommandSource, SteelArgumentType, SteelCommandRuntime},
};
use crate::player::LastSeen;
use crate::player::chat::profile_key::{ProfilePublicKey, ProfilePublicKeyData, RemoteChatSession};
use crate::test_support::command::{DisguisedChat, PlayerChat, with_command_fixture};
use std::time::{Duration, SystemTime};
use steel_crypto::generate_key_pair;
use steel_protocol::packets::game::MessageSignature;
use uuid::Uuid;

/// How long the test chat session key stays valid.
const SESSION_KEY_LIFETIME: Duration = Duration::from_hours(1);
/// Filler for the dummy signature; the server forwards signatures without verifying them here.
const SIGNATURE_BYTE: u8 = 7;

type Dispatcher = CommandDispatcher<CommandSource, SteelCommandRuntime>;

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

fn chat_type_id(chat_type: &ChatType) -> i32 {
    chat_type.id() as i32
}

#[test]
fn msg_graph_matches_vanilla_shape_and_aliases_redirect_to_it() {
    init_globals();
    let Ok(dispatcher) = create_dispatcher() else {
        panic!("built-in commands should register");
    };
    let msg = child(&dispatcher, dispatcher.root(), "msg");
    let targets = child(&dispatcher, msg, "targets");
    assert_eq!(
        dispatcher
            .node(targets)
            .and_then(|node| node.argument_type())
            .cloned(),
        Some(SteelArgumentType::players())
    );
    let message = child(&dispatcher, targets, "message");
    assert_eq!(
        dispatcher
            .node(message)
            .and_then(|node| node.argument_type())
            .cloned(),
        Some(SteelArgumentType::message())
    );
    assert!(matches!(dispatcher.node(message), Some(node) if node.is_executable()));
    for alias in ["tell", "w"] {
        let alias = child(&dispatcher, dispatcher.root(), alias);
        let targets = child(&dispatcher, alias, "targets");
        assert!(dispatcher.node(targets).is_some());
    }
}

#[test]
fn msg_delivers_to_the_target_and_echoes_to_the_sender() {
    with_command_fixture("msg-delivery", |fixture| {
        let target = fixture.join_player("Target");

        let outcome = fixture.run("msg Target hello there");

        assert_eq!((outcome.success, outcome.result), (true, 1));
        assert_eq!(
            outcome.chats,
            [DisguisedChat {
                content: "hello there".to_owned(),
                chat_type: chat_type_id(&vanilla_chat_types::MSG_COMMAND_OUTGOING),
                sender: "Operator".to_owned(),
                target: Some("Target".to_owned()),
            }]
        );
        let (messages, chats) = target.take_chat();
        assert!(messages.is_empty());
        assert_eq!(
            chats,
            [DisguisedChat {
                content: "hello there".to_owned(),
                chat_type: chat_type_id(&vanilla_chat_types::MSG_COMMAND_INCOMING),
                sender: "Operator".to_owned(),
                target: None,
            }]
        );
    });
}

#[test]
fn tell_and_w_are_aliases_of_msg() {
    with_command_fixture("msg-aliases", |fixture| {
        let target = fixture.join_player("Target");

        for command in ["tell Target one", "w Target two"] {
            let outcome = fixture.run(command);
            assert_eq!((outcome.success, outcome.result), (true, 1), "{command}");
        }

        let (_, chats) = target.take_chat();
        let contents = chats.iter().map(|chat| chat.content.as_str());
        assert_eq!(contents.collect::<Vec<_>>(), ["one", "two"]);
    });
}

#[test]
fn msg_reports_the_number_of_targets_and_echoes_once_per_target() {
    with_command_fixture("msg-many-targets", |fixture| {
        let first = fixture.join_player("First");
        let second = fixture.join_player("Second");

        let outcome = fixture.run("msg @a hi");

        assert_eq!((outcome.success, outcome.result), (true, 3));
        let outgoing = chat_type_id(&vanilla_chat_types::MSG_COMMAND_OUTGOING);
        let mut echoed: Vec<_> = outcome
            .chats
            .iter()
            .filter(|chat| chat.chat_type == outgoing)
            .filter_map(|chat| chat.target.clone())
            .collect();
        echoed.sort();
        assert_eq!(echoed, ["First", "Operator", "Second"]);
        assert_eq!(first.take_chat().1.len(), 1);
        assert_eq!(second.take_chat().1.len(), 1);
    });
}

#[test]
fn msg_without_a_matching_player_fails() {
    with_command_fixture("msg-no-player", |fixture| {
        let outcome = fixture.run("msg Nobody hi");

        assert_eq!((outcome.success, outcome.result), (false, 0));
        assert_eq!(outcome.messages, ["No player was found"]);
        assert!(outcome.chats.is_empty());
    });
}

#[test]
fn msg_delivers_a_signed_message_as_player_chat() {
    with_command_fixture("msg-signed", |fixture| {
        let target = fixture.join_player("Target");
        let session_id = Uuid::from_u128(7);
        let Ok((_, public_key)) = generate_key_pair() else {
            panic!("test key pair should generate");
        };
        let key_data = ProfilePublicKeyData::new(
            SystemTime::now() + SESSION_KEY_LIFETIME,
            public_key,
            Vec::new(),
        );
        fixture.operator.chat().lock().chat_session = Some(RemoteChatSession::new(
            session_id,
            ProfilePublicKey::new(key_data),
        ));
        let signed = SignedArgument {
            index: 0,
            content: "signed hello".into(),
            signature: Some(MessageSignature([SIGNATURE_BYTE; MessageSignature::BYTES])),
        };
        let signing = CommandSigningContext::new(
            session_id,
            0,
            0,
            [("message", signed)],
            LastSeen::default(),
        );

        let outcome = fixture.run_signed("msg Target signed hello", Some(signing));

        assert_eq!((outcome.success, outcome.result), (true, 1));
        assert!(outcome.chats.is_empty());
        assert_eq!(
            outcome.player_chats,
            [PlayerChat {
                content: "signed hello".to_owned(),
                signed: true,
                chat_type: chat_type_id(&vanilla_chat_types::MSG_COMMAND_OUTGOING),
                sender: "Operator".to_owned(),
                target: Some("Target".to_owned()),
            }]
        );
        assert_eq!(
            target.take_player_chat(),
            [PlayerChat {
                content: "signed hello".to_owned(),
                signed: true,
                chat_type: chat_type_id(&vanilla_chat_types::MSG_COMMAND_INCOMING),
                sender: "Operator".to_owned(),
                target: None,
            }]
        );
    });
}
