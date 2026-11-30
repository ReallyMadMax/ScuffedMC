use std::sync::Arc;

use glam::DVec3;
use steel_registry::{init_vanilla_registry, vanilla_entities};
use steel_utils::{ChunkPos, types::GameType};

use crate::behavior::init_behaviors;
use crate::config::ResolvedDomainConfig;
use crate::entity::entities::PigEntity;
use crate::entity::{
    Entity as _, SharedEntity, change_entity_world, init_entities, next_entity_id,
};
use crate::permission::PermissionSubjectIndex;
use crate::player::{Player, ResetReason};
use crate::portal::{TeleportPostTransition, TeleportTransition};
use crate::server::test_server_with_worlds_and_config;
use crate::test_support::command::with_command_fixture;
use crate::test_support::{
    TestPlayerBuilder, fresh_test_derived_world, fresh_test_world_in_domain,
    insert_ready_full_chunk, test_runtime_config,
};
use std::slice;
use steel_protocol::packets::game::RelativeMovement;
use tokio::runtime::Builder;

#[test]
fn changing_the_camera_resyncs_the_movement_validation_position() {
    with_command_fixture("camera-reset-position", |fixture| {
        let pig_position = DVec3::new(8.5, 64.0, 8.0);
        let pig = fixture.summon("minecraft:pig", pig_position);
        assert!(fixture.operator.set_game_mode(GameType::Spectator));

        fixture.run("spectate @e[type=minecraft:pig,limit=1]");

        let (first_good, last_good) = fixture.operator.movement.lock().good_positions();
        assert_eq!((first_good, last_good), (pig.position(), pig.position()));
    });
}

#[test]
fn spectators_follow_their_camera_entity_to_another_world_and_reset() {
    spectator_follows_camera_across_worlds(true);
}

#[test]
fn spectators_follow_a_camera_entity_nobody_else_keeps_alive() {
    spectator_follows_camera_across_worlds(false);
}

fn spectator_follows_camera_across_worlds(keep_old_entity_alive: bool) {
    init_vanilla_registry();
    init_behaviors();
    init_entities();
    let source = fresh_test_world_in_domain("camera_cross_world", "source");
    let target = fresh_test_derived_world(&source.world, "target");
    let (source, target) = (&source.world, &target.world);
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
            test_runtime_config(2),
        ))
        .expect("test server should initialize");
    let position = DVec3::new(8.5, 64.0, 8.5);
    let chunk = ChunkPos::from_entity_pos(position);
    insert_ready_full_chunk(source, chunk);
    insert_ready_full_chunk(target, chunk);

    let pig = Arc::new(PigEntity::new(
        &vanilla_entities::PIG,
        next_entity_id(),
        position,
        Arc::downgrade(source),
    ));
    let pig_entity: SharedEntity = Arc::<PigEntity>::clone(&pig);
    let (pig_id, pig_rotation) = (pig.id(), pig.rotation());
    // Without this Arc the source entity dies as soon as the world change consumes it.
    let _kept_alive = keep_old_entity_alive.then(|| Arc::clone(&pig));
    drop(pig);
    source
        .try_add_entity(Arc::clone(&pig_entity))
        .expect("pig should enter the loaded source chunk");
    let spectator = TestPlayerBuilder::new(Arc::clone(source), "Spectator", next_entity_id())
        .server(&server)
        .build();
    assert!(source.add_player(Arc::clone(&spectator), ResetReason::InitialJoin));
    assert!(spectator.set_game_mode(GameType::Spectator));
    spectator.set_camera(Some(&pig_entity));
    assert_eq!(spectator.camera().map(|camera| camera.id()), Some(pig_id));

    let transition = TeleportTransition {
        target_world: Arc::clone(target),
        position,
        rotation: pig_rotation,
        velocity: DVec3::ZERO,
        relatives: RelativeMovement::NONE,
        portal_cooldown: 0,
        as_passenger: false,
        post_transition: TeleportPostTransition::do_nothing(),
    };
    let moved = change_entity_world(pig_entity, &transition).expect("pig should change world");

    assert!(Arc::ptr_eq(&spectator.get_world(), target));
    assert!(spectator.camera().is_none());
    assert!(Arc::ptr_eq(
        &moved.level().expect("moved pig level"),
        target
    ));
}

#[test]
fn spectators_stop_following_a_disconnected_player_even_while_it_is_still_referenced() {
    with_command_fixture("camera-disconnected-target", |fixture| {
        let target = fixture.join_player("Target");
        assert!(fixture.operator.set_game_mode(GameType::Spectator));
        let camera: SharedEntity = Arc::<Player>::clone(&target.player);
        fixture.operator.set_camera(Some(&camera));
        drop(camera);
        assert!(fixture.operator.has_other_camera());

        // The disconnect save keeps its own `Arc` of the player past the tick.
        let _pending_save = fixture
            .world
            .detach_player_for_disconnect(Arc::clone(&target.player));
        fixture.operator.tick_camera();

        assert!(!fixture.operator.has_other_camera());
    });
}
