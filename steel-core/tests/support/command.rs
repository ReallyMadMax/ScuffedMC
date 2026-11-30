//! Shared harness for running commands against a real test [`Server`].

use std::io::Cursor;
use std::mem;
use std::slice;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use glam::DVec3;
use steel_protocol::packet_traits::{CompressionInfo, EncodedPacket};
use steel_protocol::packets::game::MessageSignature;
use steel_registry::packets::play::{C_DISGUISED_CHAT, C_PLAYER_CHAT, C_SYSTEM_CHAT};
use steel_utils::codec::VarInt;
use steel_utils::locks::SyncMutex;
use steel_utils::serial::ReadFrom;
use steel_utils::serial::prefixed_read::read_utf;
use steel_utils::text::DisplayResolutor;
use steel_utils::{ChunkPos, WorldAabb};
use text_components::TextComponent;
use tokio::runtime::Builder;
use uuid::Uuid;

use super::{TestPlayerBuilder, fresh_test_world, insert_ready_full_chunk, test_runtime_config};
use crate::bootstrap::init_globals;
use crate::command::execution::{
    CommandExecutionContext, CommandResultCallback, CommandSource, ExecutionCommandSource as _,
    ExecutionStop, SteelContextChain,
};
use crate::command::sender::CommandSender;
use crate::command::signing_context::CommandSigningContext;
use crate::config::ResolvedDomainConfig;
use crate::entity::{SharedEntity, init_entities, next_entity_id};
use crate::permission::PermissionSubjectIndex;
use crate::permission::{OP_GROUP, PermissionSet, PermissionSubjectState};
use crate::player::ResetReason;
use crate::player::connection::NetworkConnection;
use crate::player::{Player, PlayerConnection};
use crate::server::{Server, test_server_with_worlds_and_config};
use crate::world::World;

/// A connection that records every packet sent through it.
pub(crate) struct RecordingTestConnection {
    pub(crate) sent_packets: Arc<SyncMutex<Vec<EncodedPacket>>>,
    pub(crate) closed: AtomicBool,
    pub(crate) disconnect_reason: Arc<SyncMutex<Option<TextComponent>>>,
}

impl NetworkConnection for RecordingTestConnection {
    fn compression(&self) -> Option<CompressionInfo> {
        None
    }

    fn send_encoded(&self, packet: EncodedPacket) {
        self.sent_packets.lock().push(packet);
    }

    fn send_encoded_bundle(&self, packets: Vec<EncodedPacket>) {
        self.sent_packets.lock().extend(packets);
    }

    fn disconnect_with_reason(&self, reason: TextComponent) {
        *self.disconnect_reason.lock() = Some(reason);
        self.close();
    }

    fn tick(&self) {}

    fn latency(&self) -> i32 {
        0
    }

    fn close(&self) {
        self.closed.store(true, Ordering::Release);
    }

    fn closed(&self) -> bool {
        self.closed.load(Ordering::Acquire)
    }
}

pub(crate) struct TestConnectionHandles {
    pub(crate) connection: Arc<PlayerConnection>,
    pub(crate) sent_packets: Arc<SyncMutex<Vec<EncodedPacket>>>,
    pub(crate) disconnect_reason: Arc<SyncMutex<Option<TextComponent>>>,
}

pub(crate) fn test_connection() -> TestConnectionHandles {
    let sent_packets = Arc::new(SyncMutex::new(Vec::new()));
    let disconnect_reason = Arc::new(SyncMutex::new(None));
    let connection = Arc::new(PlayerConnection::Other(Box::new(RecordingTestConnection {
        sent_packets: Arc::clone(&sent_packets),
        closed: AtomicBool::new(false),
        disconnect_reason: Arc::clone(&disconnect_reason),
    })));
    TestConnectionHandles {
        connection,
        sent_packets,
        disconnect_reason,
    }
}

pub(crate) fn test_player_with_connection(
    server: &Arc<Server>,
    world: Arc<World>,
    name: &str,
    entity_id: i32,
    connection: Arc<PlayerConnection>,
) -> Arc<Player> {
    TestPlayerBuilder::new(world, name, entity_id)
        .connection(connection)
        .server(server)
        .build()
}

pub(crate) fn packet_id(packet: &EncodedPacket) -> i32 {
    let mut cursor = Cursor::new(packet.encoded_data.as_slice());
    assert!(
        VarInt::read(&mut cursor).is_ok(),
        "packet length should decode"
    );
    match VarInt::read(&mut cursor) {
        Ok(packet_id) => packet_id.0,
        Err(error) => panic!("packet id should decode: {error}"),
    }
}

pub(crate) fn decode_system_chat(packet: &EncodedPacket) -> TextComponent {
    let mut cursor = Cursor::new(packet.encoded_data.as_slice());
    let packet_length = VarInt::read(&mut cursor);
    assert!(packet_length.is_ok(), "packet length should decode");
    let packet_id = VarInt::read(&mut cursor);
    let Ok(packet_id) = packet_id else {
        panic!("packet id should decode");
    };
    assert_eq!(packet_id.0, C_SYSTEM_CHAT, "packet should be system chat");
    let component = TextComponent::read(&mut cursor);
    let Ok(component) = component else {
        panic!("system chat component should decode");
    };
    component
}

/// A disguised (unsigned) chat packet as the receiving client sees it, rendered as plain text.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct DisguisedChat {
    pub(crate) content: String,
    /// Registry id of the bound chat type.
    pub(crate) chat_type: i32,
    pub(crate) sender: String,
    pub(crate) target: Option<String>,
}

pub(crate) fn decode_disguised_chat(packet: &EncodedPacket) -> DisguisedChat {
    let mut cursor = Cursor::new(packet.encoded_data.as_slice());
    assert!(
        VarInt::read(&mut cursor).is_ok(),
        "packet length should decode"
    );
    let Ok(packet_id) = VarInt::read(&mut cursor) else {
        panic!("packet id should decode");
    };
    assert_eq!(
        packet_id.0, C_DISGUISED_CHAT,
        "packet should be disguised chat"
    );
    let plain = |component: Result<TextComponent, _>| match component {
        Ok(component) => component.to_plain(&DisplayResolutor),
        Err(error) => panic!("chat component should decode: {error}"),
    };
    let content = plain(TextComponent::read(&mut cursor));
    let Ok(holder) = VarInt::read(&mut cursor) else {
        panic!("chat type holder should decode");
    };
    let sender = plain(TextComponent::read(&mut cursor));
    let Ok(has_target) = u8::read(&mut cursor) else {
        panic!("target presence should decode");
    };
    let target = (has_target != 0).then(|| plain(TextComponent::read(&mut cursor)));
    DisguisedChat {
        content,
        // The holder is written as the registry id plus one.
        chat_type: holder.0 - 1,
        sender,
        target,
    }
}

/// A player chat packet as the receiving client sees it, rendered as plain text.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct PlayerChat {
    pub(crate) content: String,
    pub(crate) signed: bool,
    /// Registry id of the bound chat type.
    pub(crate) chat_type: i32,
    pub(crate) sender: String,
    pub(crate) target: Option<String>,
}

/// Longest chat message the test decoder accepts, in UTF-16 units.
const MAX_CHAT_UNITS: usize = 1024;

pub(crate) fn decode_player_chat(packet: &EncodedPacket) -> PlayerChat {
    let mut cursor = Cursor::new(packet.encoded_data.as_slice());
    assert!(
        VarInt::read(&mut cursor).is_ok(),
        "packet length should decode"
    );
    let Ok(packet_id) = VarInt::read(&mut cursor) else {
        panic!("packet id should decode");
    };
    assert_eq!(packet_id.0, C_PLAYER_CHAT, "packet should be player chat");
    let skip =
        |cursor: &mut Cursor<&[u8]>, bytes: u64| cursor.set_position(cursor.position() + bytes);
    let var_int = |cursor: &mut Cursor<&[u8]>| match VarInt::read(cursor) {
        Ok(value) => value.0,
        Err(error) => panic!("var int should decode: {error}"),
    };
    let flag = |cursor: &mut Cursor<&[u8]>| match u8::read(cursor) {
        Ok(value) => value != 0,
        Err(error) => panic!("flag should decode: {error}"),
    };
    let component = |cursor: &mut Cursor<&[u8]>| match TextComponent::read(cursor) {
        Ok(component) => component.to_plain(&DisplayResolutor),
        Err(error) => panic!("chat component should decode: {error}"),
    };

    var_int(&mut cursor); // global index
    skip(&mut cursor, 16); // sender uuid
    var_int(&mut cursor); // chain index
    let signed = flag(&mut cursor);
    if signed {
        skip(&mut cursor, MessageSignature::BYTES as u64);
    }
    let Ok(message) = read_utf(&mut cursor, MAX_CHAT_UNITS) else {
        panic!("message should decode");
    };
    skip(&mut cursor, 16); // timestamp and salt
    for _ in 0..var_int(&mut cursor) {
        if var_int(&mut cursor) == 0 {
            skip(&mut cursor, MessageSignature::BYTES as u64);
        }
    }
    let content = if flag(&mut cursor) {
        component(&mut cursor)
    } else {
        message
    };
    assert_eq!(var_int(&mut cursor), 0, "chat should not be filtered");
    let chat_type = var_int(&mut cursor) - 1;
    let sender = component(&mut cursor);
    let target = flag(&mut cursor).then(|| component(&mut cursor));
    PlayerChat {
        content,
        signed,
        chat_type,
        sender,
        target,
    }
}

fn drain_chat(packets: &SyncMutex<Vec<EncodedPacket>>) -> (Vec<String>, Vec<DisguisedChat>) {
    let (messages, chats, ..) = drain_packets(packets);
    (messages, chats)
}

fn drain_packets(
    packets: &SyncMutex<Vec<EncodedPacket>>,
) -> (Vec<String>, Vec<DisguisedChat>, Vec<i32>, Vec<PlayerChat>) {
    let mut messages = Vec::new();
    let mut chats = Vec::new();
    let mut others = Vec::new();
    let mut player_chats = Vec::new();
    for packet in packets.lock().drain(..) {
        match packet_id(&packet) {
            C_SYSTEM_CHAT => {
                messages.push(decode_system_chat(&packet).to_plain(&DisplayResolutor));
            }
            C_DISGUISED_CHAT => chats.push(decode_disguised_chat(&packet)),
            C_PLAYER_CHAT => player_chats.push(decode_player_chat(&packet)),
            other => others.push(other),
        }
    }
    (messages, chats, others, player_chats)
}

pub(crate) async fn test_server(
    world: Arc<World>,
    player_permission_states: PermissionSubjectIndex,
) -> Result<Arc<Server>, String> {
    test_server_with_max_players(world, player_permission_states, 1).await
}

pub(crate) async fn test_server_with_max_players(
    world: Arc<World>,
    player_permission_states: PermissionSubjectIndex,
    max_players: u32,
) -> Result<Arc<Server>, String> {
    let domain = ResolvedDomainConfig {
        name: world.domain().to_owned(),
        default_world: world.key.clone(),
        worlds: vec![world.key.clone()],
    };
    test_server_with_worlds_and_config(
        domain.name.clone(),
        slice::from_ref(&domain),
        slice::from_ref(&world),
        player_permission_states,
        test_runtime_config(max_players),
    )
    .await
}

/// Parses `command` for `source` and runs it to completion on `server`.
pub(crate) fn run_command(server: &Server, source: CommandSource, command: &str) {
    let chain = parse_command(server, &source, command);
    let mut execution = CommandExecutionContext::for_source(&source);
    execution.queue_initial_command(chain, source, CommandResultCallback::empty());
    assert!(matches!(execution.run(), ExecutionStop::Completed));
}

/// Like [`run_command`], returning the terminal `(success, result)` the command reported.
pub(crate) fn run_command_for_result(
    server: &Server,
    source: CommandSource,
    command: &str,
) -> (bool, i32) {
    let outcome = Arc::new(SyncMutex::new(None));
    let recorder = Arc::clone(&outcome);
    let source = source.with_callback(CommandResultCallback::new(move |success, result| {
        *recorder.lock() = Some((success, result));
    }));
    run_command(server, source, command);
    let Some(outcome) = *outcome.lock() else {
        panic!("{command} should report a result");
    };
    outcome
}

fn parse_command(
    server: &Server,
    source: &CommandSource,
    command: &str,
) -> SteelContextChain<CommandSource> {
    let dispatcher = server.command_dispatcher_for_tests().read();
    let parse = dispatcher.parse(command, source.clone());
    match dispatcher.context_chain(parse) {
        Ok(chain) => chain,
        Err(error) => panic!("{command} should parse: {error}"),
    }
}

/// One finished command run: the terminal `(success, result)` and the chat lines the
/// sender received, rendered as plain text.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct CommandOutcome {
    pub(crate) success: bool,
    pub(crate) result: i32,
    pub(crate) messages: Vec<String>,
    /// Disguised chat lines the sender received (for example `/msg` echoes).
    pub(crate) chats: Vec<DisguisedChat>,
    /// Player chat packets the sender received (for example signed `/msg` echoes).
    pub(crate) player_chats: Vec<PlayerChat>,
    /// Ids of the other packets the sender received.
    pub(crate) other_packet_ids: Vec<i32>,
}

/// An extra online player recording the chat it receives.
pub(crate) struct JoinedPlayer {
    pub(crate) player: Arc<Player>,
    packets: Arc<SyncMutex<Vec<EncodedPacket>>>,
}

impl JoinedPlayer {
    /// Takes the player chat packets received since the last call.
    pub(crate) fn take_player_chat(&self) -> Vec<PlayerChat> {
        let (.., player_chats) = drain_packets(&self.packets);
        player_chats
    }

    /// Takes the system messages and disguised chat lines received since the last call.
    pub(crate) fn take_chat(&self) -> (Vec<String>, Vec<DisguisedChat>) {
        drain_chat(&self.packets)
    }

    /// Takes every packet received since the last call.
    pub(crate) fn take_packets(&self) -> Vec<EncodedPacket> {
        mem::take(&mut *self.packets.lock())
    }
}

/// A running test server with one operator player who issues commands and records the
/// chat they receive.
pub(crate) struct CommandFixture {
    pub(crate) server: Arc<Server>,
    pub(crate) world: Arc<World>,
    pub(crate) operator: Arc<Player>,
    operator_packets: Arc<SyncMutex<Vec<EncodedPacket>>>,
}

impl CommandFixture {
    /// Runs `command` as the operator and collects its outcome.
    pub(crate) fn run(&self, command: &str) -> CommandOutcome {
        self.run_signed(command, None)
    }

    /// Like [`Self::run`], carrying the signing context a signed command packet would have.
    pub(crate) fn run_signed(
        &self,
        command: &str,
        signing_context: Option<CommandSigningContext>,
    ) -> CommandOutcome {
        let source = CommandSource::new(
            CommandSender::Player(Arc::clone(&self.operator)),
            Arc::clone(&self.server),
        )
        .with_signing_context(signing_context);
        let (success, result) = run_command_for_result(&self.server, source, command);
        let (messages, chats, other_packet_ids, player_chats) =
            drain_packets(&self.operator_packets);
        CommandOutcome {
            success,
            result,
            messages,
            chats,
            player_chats,
            other_packet_ids,
        }
    }

    /// Joins another player named `name` into the fixture world.
    pub(crate) fn join_player(&self, name: &str) -> JoinedPlayer {
        let TestConnectionHandles {
            connection,
            sent_packets,
            ..
        } = test_connection();
        let player = TestPlayerBuilder::new(Arc::clone(&self.world), name, next_entity_id())
            .connection(connection)
            .server(&self.server)
            .build();
        assert!(
            self.world
                .add_player(Arc::clone(&player), ResetReason::InitialJoin)
        );
        assert!(
            self.server
                .online_players_for_tests()
                .insert(Arc::clone(&player))
        );
        let _ = player.mark_joined_world();
        player.set_client_loaded(true);
        JoinedPlayer {
            player,
            packets: sent_packets,
        }
    }
}

impl CommandFixture {
    /// Returns the completions the operator would be offered for the end of `input`.
    pub(crate) fn suggestions(&self, input: &str) -> Vec<String> {
        let source = CommandSource::new(
            CommandSender::Player(Arc::clone(&self.operator)),
            Arc::clone(&self.server),
        );
        let dispatcher = self.server.command_dispatcher_for_tests().read();
        let parse = dispatcher.parse(input, source);
        let Ok(suggestions) = dispatcher.completion_suggestions(&parse) else {
            panic!("suggestions for {input} should build");
        };
        suggestions
            .list()
            .iter()
            .map(|suggestion| suggestion.text().to_owned())
            .collect()
    }

    /// Summons `entity_type` (for example `minecraft:zombie`) at `position` with `/summon`
    /// and returns the entity found there.
    pub(crate) fn summon(&self, entity_type: &str, position: DVec3) -> SharedEntity {
        let outcome = self.run(&format!(
            "summon {entity_type} {} {} {}",
            position.x, position.y, position.z
        ));
        assert!(outcome.success, "summon {entity_type} should succeed");
        let found = self.world.get_entities_in_aabb_matching(
            &WorldAabb::of_size(
                position,
                SUMMON_SEARCH_SIZE,
                SUMMON_SEARCH_SIZE,
                SUMMON_SEARCH_SIZE,
            ),
            |entity| entity.entity_type().key.to_string() == entity_type,
        );
        let Some(entity) = found.into_iter().next() else {
            panic!("{entity_type} should exist at {position}");
        };
        entity
    }
}

/// Player capacity of the fixture server, leaving room for [`CommandFixture::join_player`].
const FIXTURE_MAX_PLAYERS: u32 = 8;

/// Edge length of the cube searched for a freshly summoned entity.
const SUMMON_SEARCH_SIZE: f64 = 0.5;

/// Runs `test` against a fresh world containing one ready chunk at the origin and an
/// operator player named `Operator`.
pub(crate) fn with_command_fixture(world_key: &'static str, test: impl FnOnce(&CommandFixture)) {
    init_globals();
    init_entities();
    let world_fixture = fresh_test_world(world_key);
    let world = Arc::clone(&world_fixture.world);
    insert_ready_full_chunk(&world, ChunkPos::new(0, 0));
    let runtime = Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("test runtime should initialize");
    runtime.block_on(async {
        let operator_uuid = Uuid::from_u128(1);
        let mut subjects = PermissionSubjectIndex::new();
        subjects.set(
            operator_uuid,
            PermissionSubjectState::new(vec![OP_GROUP.to_owned()], PermissionSet::new()),
        );
        let server =
            test_server_with_max_players(Arc::clone(&world), subjects, FIXTURE_MAX_PLAYERS)
                .await
                .expect("test server should initialize");
        let TestConnectionHandles {
            connection,
            sent_packets,
            ..
        } = test_connection();
        let operator = TestPlayerBuilder::new(Arc::clone(&world), "Operator", next_entity_id())
            .uuid(operator_uuid)
            .connection(connection)
            .server(&server)
            .build();
        assert!(world.add_player(Arc::clone(&operator), ResetReason::InitialJoin));
        assert!(
            server
                .online_players_for_tests()
                .insert(Arc::clone(&operator))
        );
        let _ = operator.mark_joined_world();
        operator.set_client_loaded(true);

        let fixture = CommandFixture {
            server,
            world,
            operator,
            operator_packets: sent_packets,
        };
        test(&fixture);
        drop(fixture);
    });
}
