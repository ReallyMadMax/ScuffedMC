//! Vanilla `saveEverything`: players and worlds snapshotted at the tick safe point, then
//! written beside unloads and disconnects without older data landing last.

use std::sync::Arc;
use std::time::Instant;

use steel_protocol::packet_traits::EncodedPacket;
use steel_registry::packets::play::C_SYSTEM_CHAT;
use steel_utils::locks::SyncMutex;
use steel_utils::text::DisplayResolutor;
use tokio::runtime::Builder;
use tokio::task::{JoinSet, yield_now};
use tokio::time::{Duration, sleep};

use crate::command::execution::{
    CommandExecutionContext, CommandResultCallback, CommandSource, ExecutionStop,
};
use crate::command::sender::CommandSender;
use crate::config::ResolvedDomainConfig;
use crate::entity::LivingEntity as _;
use crate::permission::{OP_GROUP, PermissionSet, PermissionSubjectIndex, PermissionSubjectState};
use crate::player::connection::NetworkConnection as _;
use crate::player::{Player, ResetReason};
use crate::world::World;

use super::super::Server;
use super::super::save::{INITIAL_TICKS_UNTIL_AUTOSAVE, next_autosave_interval};
use super::{
    JOB_WAIT_TIMEOUT, Uuid, decode_system_chat, fresh_test_world, fresh_test_world_in_domain,
    packet_id, test_player, test_player_with_uuid_and_packets, test_server,
    test_server_with_worlds,
};

/// How often a test lets spawned save tasks run before checking they are still blocked.
const YIELDS_FOR_BLOCKED_SAVES: usize = 64;

fn online_player(server: &Arc<Server>, world: &Arc<World>) -> Arc<Player> {
    let player = test_player(server, Arc::clone(world));
    assert!(server.online_players.insert(Arc::clone(&player)));
    assert!(world.add_player(Arc::clone(&player), ResetReason::InitialJoin));
    let _ = player.mark_joined_world();
    player
}

async fn saved_health(server: &Server, player: &Player) -> Option<f32> {
    let saved = server
        .player_data_storage
        .load_domain(player.get_world().domain(), player.gameprofile.id())
        .await;
    let Ok(saved) = saved else {
        panic!("in-memory player data loads");
    };
    saved.map(|data| data.health)
}

fn run(test: impl AsyncFnOnce(Arc<Server>, Arc<World>)) {
    let fixture = fresh_test_world("autosave_server");
    let world = Arc::clone(&fixture.world);
    let Ok(runtime) = Builder::new_current_thread().enable_all().build() else {
        panic!("test runtime should initialize");
    };
    runtime.block_on(async {
        let Ok(server) = test_server(Arc::clone(&world), PermissionSubjectIndex::new()).await
        else {
            panic!("test server should initialize");
        };
        test(server, world).await;
    });
}

#[test]
fn save_everything_saves_online_players() {
    run(async |server, world| {
        let player = online_player(&server, &world);
        player.set_health(7.0);

        let save = server.prepare_save_everything();
        assert!(save.write(&server).await);

        assert_eq!(saved_health(&server, &player).await, Some(7.0));
    });
}

#[test]
fn save_everything_leaves_a_player_in_a_transition_to_that_transition() {
    run(async |server, world| {
        let player = online_player(&server, &world);
        assert!(server.reserve_player_relocation(&player));

        let save = server.prepare_save_everything();
        assert!(save.write(&server).await);

        assert_eq!(saved_health(&server, &player).await, None);
    });
}

#[test]
fn a_disconnect_save_lands_after_an_autosave_of_the_same_player() {
    run(async |server, world| {
        let player = online_player(&server, &world);
        let player_id = player.gameprofile.id();
        player.set_health(7.0);
        let autosave = server.prepare_save_everything();

        player.set_health(5.0);
        player.connection.close();
        server.queue_player_disconnect(Arc::clone(&player));
        let mut disconnect_saves = JoinSet::new();
        server.start_player_disconnect_saves(&mut disconnect_saves);
        for _ in 0..YIELDS_FOR_BLOCKED_SAVES {
            yield_now().await;
        }
        assert!(autosave.write(&server).await);

        let deadline = Instant::now() + JOB_WAIT_TIMEOUT;
        while server.player_admissions.lock().contains_key(&player_id) {
            assert!(Instant::now() < deadline, "the disconnect save finishes");
            server.start_player_disconnect_saves(&mut disconnect_saves);
            sleep(Duration::from_millis(1)).await;
        }
        assert_eq!(saved_health(&server, &player).await, Some(5.0));
    });
}

#[test]
fn a_domain_switch_save_lands_after_an_autosave_of_the_same_player() {
    let source_fixture = fresh_test_world_in_domain("source", "spawn");
    let source = &source_fixture.world;
    let target_fixture = fresh_test_world_in_domain("target", "spawn");
    let target = &target_fixture.world;
    let Ok(runtime) = Builder::new_current_thread().enable_all().build() else {
        panic!("test runtime should initialize");
    };
    runtime.block_on(async {
        let domains = [source, target].map(|world| ResolvedDomainConfig {
            name: world.domain().to_owned(),
            default_world: world.key.clone(),
            worlds: vec![world.key.clone()],
        });
        let worlds = [Arc::clone(source), Arc::clone(target)];
        let Ok(server) = test_server_with_worlds(
            "source".to_owned(),
            &domains,
            &worlds,
            PermissionSubjectIndex::new(),
        )
        .await
        else {
            panic!("test server should initialize");
        };
        let player = online_player(&server, source);
        player.set_health(7.0);
        let autosave = server.prepare_save_everything();

        player.set_health(5.0);
        assert!(
            server
                .queue_domain_switch(Arc::clone(&player), "target".to_owned())
                .is_ok()
        );
        server.process_domain_switches();
        for _ in 0..YIELDS_FOR_BLOCKED_SAVES {
            yield_now().await;
        }
        assert!(autosave.write(&server).await);

        let deadline = Instant::now() + JOB_WAIT_TIMEOUT;
        for tick in 1.. {
            assert!(Instant::now() < deadline, "the domain switch finishes");
            source.chunk_map.advance_scheduling();
            target.chunk_map.advance_scheduling();
            server.tick_jobs(tick, true);
            if server.jobs.is_empty() {
                break;
            }
            sleep(Duration::from_millis(1)).await;
        }
        let saved = server
            .player_data_storage
            .load_domain("source", player.gameprofile.id())
            .await;
        let Ok(Some(saved)) = saved else {
            panic!("the switch saved the source domain");
        };
        assert_eq!(saved.health.to_bits(), 5.0_f32.to_bits());
    });
}

#[test]
fn the_autosave_interval_is_five_minutes_of_ticks_with_a_floor() {
    const NANOS_PER_MILLI: u64 = 1_000_000;
    assert_eq!(next_autosave_interval(20.0, false, 0), 6000);
    assert_eq!(next_autosave_interval(1.0, false, 0), 300);
    assert_eq!(next_autosave_interval(0.2, false, 0), 100);
    // While sprinting the rate comes from the average tick time, plus one nanosecond.
    assert_eq!(
        next_autosave_interval(20.0, true, NANOS_PER_MILLI - 1),
        300_000
    );
    assert_eq!(
        next_autosave_interval(20.0, true, 10_000 * NANOS_PER_MILLI),
        100
    );
}

#[test]
fn an_autosave_starts_when_the_countdown_runs_out() {
    run(async |server, world| {
        let player = online_player(&server, &world);
        player.set_health(7.0);

        for _ in 1..INITIAL_TICKS_UNTIL_AUTOSAVE {
            server.tick_autosave();
        }
        assert!(!server.is_saving());
        server.tick_autosave();
        assert!(server.is_saving());
        server.wait_for_saves().await;

        assert!(!server.is_saving());
        assert_eq!(saved_health(&server, &player).await, Some(7.0));
        assert_eq!(server.ticks_until_autosave(), INITIAL_TICKS_UNTIL_AUTOSAVE);
    });
}

#[test]
fn a_tick_rate_change_only_ever_shortens_the_countdown() {
    run(async |server, _world| {
        server.tick_rate_manager.write().set_tick_rate(1.0);
        server.on_tick_rate_changed();
        assert_eq!(server.ticks_until_autosave(), 300);

        server.tick_rate_manager.write().set_tick_rate(20.0);
        server.on_tick_rate_changed();
        assert_eq!(server.ticks_until_autosave(), 300);
    });
}

#[test]
fn only_one_save_runs_at_a_time() {
    run(async |server, _world| {
        let Some(first) = server.start_save_everything() else {
            panic!("no save runs yet");
        };
        assert!(server.start_save_everything().is_none());

        assert!(matches!(first.await, Ok(true)));
        server.wait_for_saves().await;
        assert!(server.start_save_everything().is_some());
        server.wait_for_saves().await;
    });
}

/// Runs `command` for `source`, polling its suspension until it completes, and returns the
/// system messages `packets` received.
async fn run_suspended_command(
    server: &Arc<Server>,
    source: CommandSource,
    command: &str,
    packets: &SyncMutex<Vec<EncodedPacket>>,
) -> Vec<String> {
    let chain = {
        let dispatcher = server.command_dispatcher_for_tests().read();
        let parse = dispatcher.parse(command, source.clone());
        match dispatcher.context_chain(parse) {
            Ok(chain) => chain,
            Err(error) => panic!("{command} should parse: {error}"),
        }
    };
    let mut execution = CommandExecutionContext::for_source(&source);
    execution.queue_initial_command(chain, source, CommandResultCallback::empty());
    let deadline = Instant::now() + JOB_WAIT_TIMEOUT;
    let mut stop = execution.run();
    while stop == ExecutionStop::Suspended {
        assert!(Instant::now() < deadline, "{command} finishes");
        sleep(Duration::from_millis(1)).await;
        stop = execution.poll_suspension();
    }
    assert_eq!(stop, ExecutionStop::Completed);
    packets
        .lock()
        .drain(..)
        .filter(|packet| packet_id(packet) == C_SYSTEM_CHAT)
        .map(|packet| decode_system_chat(&packet).to_plain(&DisplayResolutor))
        .collect()
}

#[test]
fn save_all_flush_reports_success_once_the_save_has_landed() {
    let fixture = fresh_test_world("save_all_command");
    let world = Arc::clone(&fixture.world);
    let Ok(runtime) = Builder::new_current_thread().enable_all().build() else {
        panic!("test runtime should initialize");
    };
    runtime.block_on(async {
        let operator = Uuid::from_u128(1);
        let mut subjects = PermissionSubjectIndex::new();
        subjects.set(
            operator,
            PermissionSubjectState::new(vec![OP_GROUP.to_owned()], PermissionSet::new()),
        );
        let Ok(server) = test_server(Arc::clone(&world), subjects).await else {
            panic!("test server should initialize");
        };
        let (player, packets) =
            test_player_with_uuid_and_packets(&server, Arc::clone(&world), operator, "Op", 1);
        assert!(server.online_players.insert(Arc::clone(&player)));
        assert!(world.add_player(Arc::clone(&player), ResetReason::InitialJoin));
        let _ = player.mark_joined_world();
        player.set_health(7.0);
        let source = CommandSource::new(
            CommandSender::Player(Arc::clone(&player)),
            Arc::clone(&server),
        );

        let messages = run_suspended_command(&server, source, "save-all flush", &packets).await;

        assert_eq!(
            messages,
            [
                "Saving the game (this may take a moment!)",
                "Saved the game"
            ]
        );
        assert_eq!(saved_health(&server, &player).await, Some(7.0));
    });
}
