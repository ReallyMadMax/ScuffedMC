use std::io::Cursor;
use std::sync::{Arc, Weak};

use glam::DVec3;
use simdnbt::borrow::read_compound;
use simdnbt::owned::{NbtCompound, NbtTag};
use steel_registry::{
    init_vanilla_registry, vanilla_blocks, vanilla_damage_types, vanilla_entities,
};
use steel_utils::types::UpdateFlags;
use steel_utils::{BlockPos, ChunkPos};

use super::CreakingEntity;
use crate::behavior::init_behaviors;
use crate::entity::ai::brain::memory;
use crate::entity::ai::path::PathType;
use crate::entity::damage::DamageSource;
use crate::entity::{
    Entity, EntityAnchor, LivingEntity, Mob, RemovalReason, SharedEntity, next_entity_id,
};
use crate::player::{Player, ResetReason};
use crate::test_support::{
    TestPlayerBuilder, TestWorld, advance_test_game_time_to, fresh_test_world,
    insert_ready_full_chunk,
};
use crate::world::World;

const CREAKING_POS: DVec3 = DVec3::new(8.5, 64.0, 8.5);
const FLOOR_Y: i32 = 63;
/// Long enough for every brain sensor to have scanned once.
const SENSOR_WARMUP_TICKS: usize = 25;
const HOME_POS: BlockPos = BlockPos::new(3, 70, -4);

fn world_with_floor(key: &'static str) -> TestWorld {
    init_vanilla_registry();
    init_behaviors();
    let fixture = fresh_test_world(key);
    insert_ready_full_chunk(&fixture.world, ChunkPos::new(0, 0));
    for x in 0..16 {
        for z in 0..16 {
            assert!(fixture.world.set_block(
                BlockPos::new(x, FLOOR_Y, z),
                vanilla_blocks::STONE.default_state(),
                UpdateFlags::UPDATE_ALL,
            ));
        }
    }
    fixture
}

fn spawn_creaking(world: &Arc<World>) -> Arc<CreakingEntity> {
    let creaking = Arc::new(CreakingEntity::new(
        &vanilla_entities::CREAKING,
        next_entity_id(),
        CREAKING_POS,
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<CreakingEntity>::clone(&creaking))
        .expect("creaking should attach to the loaded chunk");
    creaking
}

fn spawn_player(world: &Arc<World>, position: DVec3) -> Arc<Player> {
    let player = TestPlayerBuilder::new(Arc::clone(world), "Watcher", next_entity_id()).build();
    player.set_client_loaded(true);
    assert!(player.try_set_position(position).is_ok());
    assert!(world.add_player(Arc::clone(&player), ResetReason::InitialJoin));
    player
}

fn look_at_creaking(player: &Player, creaking: &CreakingEntity) {
    let position = creaking.position();
    player.look_at(
        EntityAnchor::Eyes,
        DVec3::new(position.x, creaking.get_eye_y(), position.z),
    );
}

fn look_away_from(player: &Player, creaking: &CreakingEntity) {
    let away = player.position() * 2.0 - creaking.position();
    player.look_at(
        EntityAnchor::Eyes,
        DVec3::new(away.x, player.get_eye_y(), away.z),
    );
}

fn tick(world: &World, creaking: &Arc<CreakingEntity>) {
    advance_test_game_time_to(world, world.game_time() + 1);
    Arc::<CreakingEntity>::clone(creaking).tick();
}

fn attack_target(creaking: &CreakingEntity) -> Option<SharedEntity> {
    creaking
        .living_base()
        .brain()
        .get_memory(&memory::ATTACK_TARGET)
        .map(|target| Arc::clone(target.entity()))
}

fn is_player(entity: Option<SharedEntity>, player: &Player) -> bool {
    entity.is_some_and(|entity| entity.id() == player.id())
}

/// Ticks until `done` holds, returning whether it did within `max_ticks`.
fn tick_until(
    world: &World,
    creaking: &Arc<CreakingEntity>,
    max_ticks: usize,
    mut done: impl FnMut() -> bool,
) -> bool {
    (0..max_ticks).any(|_| {
        tick(world, creaking);
        done()
    })
}

#[test]
fn freezes_while_a_player_watches_it_and_moves_once_unwatched() {
    let fixture = world_with_floor("creaking_frozen_while_watched");
    let world = &fixture.world;
    let creaking = spawn_creaking(world);
    let player = spawn_player(world, DVec3::new(8.5, 64.0, 13.5));
    look_at_creaking(&player, &creaking);

    assert!(
        tick_until(world, &creaking, SENSOR_WARMUP_TICKS, || !creaking
            .can_move()),
        "a watching player within activation range freezes the creaking"
    );
    assert!(creaking.is_active());
    assert!(is_player(attack_target(&creaking), &player));
    for _ in 0..SENSOR_WARMUP_TICKS {
        tick(world, &creaking);
        assert!(!creaking.can_move(), "it stays frozen while watched");
    }

    look_away_from(&player, &creaking);
    tick(world, &creaking);

    assert!(creaking.can_move());
    assert!(
        creaking.is_active(),
        "an unwatched creaking keeps its target"
    );
}

#[test]
fn a_far_watcher_freezes_nothing() {
    let fixture = world_with_floor("creaking_far_watcher");
    let world = &fixture.world;
    let creaking = spawn_creaking(world);
    let player = spawn_player(world, DVec3::new(8.5, 64.0, 8.5 + 13.0));
    look_at_creaking(&player, &creaking);

    for _ in 0..SENSOR_WARMUP_TICKS {
        tick(world, &creaking);
    }

    assert!(creaking.can_move(), "13 blocks is beyond activation range");
    assert!(!creaking.is_active());
}

#[test]
fn attacks_a_visible_attackable_player_once_it_can_move() {
    let fixture = world_with_floor("creaking_attacks_player");
    let world = &fixture.world;
    let creaking = spawn_creaking(world);
    let player = spawn_player(world, CREAKING_POS + DVec3::X);
    let full_health = player.get_health();
    look_at_creaking(&player, &creaking);
    assert!(tick_until(world, &creaking, SENSOR_WARMUP_TICKS, || {
        creaking.is_active()
    }));
    assert_eq!(
        player.get_health(),
        full_health,
        "a frozen creaking cannot hit"
    );

    look_away_from(&player, &creaking);
    assert!(
        tick_until(world, &creaking, SENSOR_WARMUP_TICKS, || {
            player.get_health() < full_health
        }),
        "the creaking hits its target once unwatched"
    );
    assert!(
        creaking
            .living_base()
            .brain()
            .has_memory_value(&memory::ATTACK_COOLING_DOWN)
    );
}

fn wall_off_player(world: &Arc<World>) {
    for x in 0..16 {
        for y in FLOOR_Y + 1..FLOOR_Y + 5 {
            assert!(world.set_block(
                BlockPos::new(x, y, 11),
                vanilla_blocks::STONE.default_state(),
                UpdateFlags::UPDATE_ALL,
            ));
        }
    }
}

/// Activates the creaking against a player standing five blocks away and runs a few
/// fight ticks, returning the creaking's attack target afterwards.
fn target_after_fighting(
    key: &'static str,
    walled_off: bool,
) -> (Arc<Player>, Option<SharedEntity>, bool) {
    let fixture = world_with_floor(key);
    let world = &fixture.world;
    if walled_off {
        wall_off_player(world);
    }
    let creaking = spawn_creaking(world);
    let player = spawn_player(world, DVec3::new(8.5, 64.0, 13.5));
    look_away_from(&player, &creaking);
    assert!(tick_until(world, &creaking, SENSOR_WARMUP_TICKS, || {
        creaking
            .living_base()
            .brain()
            .has_memory_value(&memory::NEAREST_PLAYERS)
    }));

    creaking.activate(&player);
    for _ in 0..3 {
        tick(world, &creaking);
    }
    let target = attack_target(&creaking);
    (player, target, creaking.is_active())
}

#[test]
fn keeps_attacking_a_visible_attackable_player() {
    let (player, target, active) = target_after_fighting("creaking_keeps_target", false);

    assert!(is_player(target, &player));
    assert!(active);
}

#[test]
fn stops_attacking_a_target_missing_from_its_visible_attackable_players() {
    let (_player, target, active) = target_after_fighting("creaking_drops_target", true);

    assert!(
        target.is_none(),
        "a walled-off player is not a visible target"
    );
    assert!(active, "dropping the target is not a deactivation");
}

fn reload(creaking: &CreakingEntity) -> CreakingEntity {
    let mut nbt = NbtCompound::new();
    creaking.save_additional(&mut nbt);
    creaking.save_persistent_living_data(&mut nbt);
    let mut bytes = Vec::new();
    nbt.write(&mut bytes);
    let borrowed = read_compound(&mut Cursor::new(&bytes))
        .unwrap_or_else(|error| panic!("saved creaking should parse: {error}"));

    let loaded = CreakingEntity::new(&vanilla_entities::CREAKING, 2, DVec3::ZERO, Weak::new());
    loaded.load_persistent_living_data((&borrowed).into());
    loaded.load_additional((&borrowed).into());
    loaded
}

#[test]
fn home_pos_and_its_pathfinding_malus_round_trip_through_nbt() {
    init_vanilla_registry();
    let creaking = CreakingEntity::new(&vanilla_entities::CREAKING, 1, DVec3::ZERO, Weak::new());
    creaking.set_transient(HOME_POS);

    let mut nbt = NbtCompound::new();
    creaking.save_additional(&mut nbt);
    assert_eq!(
        nbt.get("home_pos"),
        Some(&NbtTag::IntArray(vec![
            HOME_POS.x(),
            HOME_POS.y(),
            HOME_POS.z()
        ]))
    );

    let loaded = reload(&creaking);
    assert_eq!(loaded.home_pos(), Some(HOME_POS));
    assert!(loaded.is_heart_bound());
    assert_eq!(loaded.get_pathfinding_malus(PathType::Damaging), 8.0);
    assert_eq!(loaded.get_pathfinding_malus(PathType::Fire), 0.0);
}

#[test]
fn a_natural_creaking_saves_no_home_and_an_empty_brain() {
    init_vanilla_registry();
    let creaking = CreakingEntity::new(&vanilla_entities::CREAKING, 1, DVec3::ZERO, Weak::new());

    let mut nbt = NbtCompound::new();
    creaking.save_additional(&mut nbt);
    creaking.save_persistent_living_data(&mut nbt);

    assert!(nbt.get("home_pos").is_none());
    let mut empty_brain = NbtCompound::new();
    empty_brain.insert("memories", NbtTag::Compound(NbtCompound::new()));
    assert_eq!(nbt.get("Brain"), Some(&NbtTag::Compound(empty_brain)));
    assert!(!reload(&creaking).is_heart_bound());
}

fn player_attack(player: &Arc<Player>) -> DamageSource {
    let attacker: SharedEntity = Arc::<Player>::clone(player);
    DamageSource::direct(&vanilla_damage_types::PLAYER_ATTACK, attacker)
}

#[test]
fn a_natural_creaking_dies_to_one_hit() {
    let fixture = world_with_floor("creaking_natural_damage");
    let world = &fixture.world;
    let creaking = spawn_creaking(world);
    let player = spawn_player(world, DVec3::new(10.5, 64.0, 8.5));

    assert!(creaking.hurt_server(world, &player_attack(&player), 1.0));

    assert!(creaking.is_dead_or_dying());
}

#[test]
fn a_heart_bound_creaking_shrugs_off_damage_without_a_culprit() {
    let fixture = world_with_floor("creaking_heart_bound_damage");
    let world = &fixture.world;
    let creaking = spawn_creaking(world);
    creaking.set_transient(HOME_POS);
    let player = spawn_player(world, DVec3::new(10.5, 64.0, 8.5));
    let health = creaking.get_health();

    assert!(
        !creaking.hurt_server(
            world,
            &DamageSource::environment(&vanilla_damage_types::GENERIC),
            1.0
        ),
        "damage nobody is responsible for is ignored"
    );
    assert!(creaking.hurt_server(world, &player_attack(&player), 1.0));
    assert_eq!(creaking.get_health(), health, "the heart protects it");
    assert!(
        !creaking.hurt_server(world, &player_attack(&player), 1.0),
        "it stays invulnerable while shaking"
    );

    assert!(creaking.hurt_server(
        world,
        &DamageSource::environment(&vanilla_damage_types::GENERIC_KILL),
        f32::MAX
    ));
    assert!(creaking.is_dead_or_dying(), "/kill bypasses the heart");
}

#[test]
fn a_torn_down_creaking_twitches_then_crumbles() {
    let fixture = world_with_floor("creaking_tear_down");
    let world = &fixture.world;
    let creaking = spawn_creaking(world);
    creaking.set_transient(HOME_POS);
    creaking.set_tearing_down();
    creaking.creaking_death_effects(&DamageSource::environment(&vanilla_damage_types::GENERIC));

    for _ in 0..super::TWITCH_DEATH_DURATION {
        creaking.tick_death();
    }
    assert!(!creaking.is_removed(), "it twitches for the whole duration");

    creaking.tick_death();
    assert_eq!(creaking.removal_reason(), Some(RemovalReason::Discarded));
}

#[test]
fn ambient_sounds_stop_while_hunting() {
    init_vanilla_registry();
    let creaking = CreakingEntity::new(&vanilla_entities::CREAKING, 1, DVec3::ZERO, Weak::new());
    assert!(creaking.ambient_sound().is_some());

    creaking.set_is_active(true);

    assert!(creaking.ambient_sound().is_none());
}
