use std::io::Cursor;
use std::sync::Arc;

use glam::DVec3;
use simdnbt::borrow::read_compound;
use simdnbt::owned::NbtCompound;
use steel_registry::{vanilla_blocks, vanilla_damage_types, vanilla_entities};
use steel_utils::types::{GameType, UpdateFlags};
use steel_utils::{BlockPos, ChunkPos};

use super::WardenEntity;
use super::behaviors::SonicBoom;
use crate::bootstrap::init_globals;
use crate::entity::ai::brain::memory::{self, LivingEntityHandle};
use crate::entity::damage::DamageSource;
use crate::entity::monster::warden::AngerLevel;
use crate::entity::{
    Entity, EntityPose, EntitySpawnReason, LivingEntity, Mob, RemovalReason, SharedEntity,
    next_entity_id,
};
use crate::player::{Player, ResetReason};
use crate::test_support::{
    TestPlayerBuilder, TestWorld, advance_test_game_time_to, fresh_test_world,
    insert_ready_full_chunk,
};
use crate::world::World;

const WARDEN_POS: DVec3 = DVec3::new(8.5, 64.0, 8.5);
const FLOOR_Y: i32 = 63;
const MAX_HEALTH: f32 = 500.0;
/// Enough ticks to land, start digging and finish the 100-tick dig.
const DIG_AWAY_TICKS: i64 = 200;

fn world(key: &'static str) -> TestWorld {
    init_globals();
    let fixture = fresh_test_world(key);
    let world = &fixture.world;
    insert_ready_full_chunk(world, ChunkPos::new(0, 0));
    for x in 0..16 {
        for z in 0..16 {
            assert!(world.set_block(
                BlockPos::new(x, FLOOR_Y, z),
                vanilla_blocks::STONE.default_state(),
                UpdateFlags::UPDATE_ALL,
            ));
        }
    }
    fixture
}

fn warden(world: &Arc<World>) -> Arc<WardenEntity> {
    let warden = Arc::new(WardenEntity::new(
        &vanilla_entities::WARDEN,
        next_entity_id(),
        WARDEN_POS,
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<WardenEntity>::clone(&warden))
        .expect("warden should attach to the loaded chunk");
    warden
}

fn player(world: &Arc<World>, position: DVec3) -> Arc<Player> {
    let player = TestPlayerBuilder::new(Arc::clone(world), "Intruder", next_entity_id()).build();
    player.set_client_loaded(true);
    assert!(player.try_set_position(position).is_ok());
    assert!(world.add_player(Arc::clone(&player), ResetReason::InitialJoin));
    player
}

fn player_attack(player: &Arc<Player>) -> DamageSource {
    let attacker: SharedEntity = Arc::<Player>::clone(player);
    DamageSource::direct(&vanilla_damage_types::PLAYER_ATTACK, attacker)
}

#[test]
fn a_warden_has_five_hundred_health() {
    let fixture = world("warden_health");
    let world = &fixture.world;
    let warden = warden(world);
    assert!((warden.get_max_health() - MAX_HEALTH).abs() < f32::EPSILON);
}

#[test]
fn a_summoned_warden_emerges_and_shrugs_off_hits_meanwhile() {
    let fixture = world("warden_emerging");
    let world = &fixture.world;
    let warden = warden(world);
    let difficulty = world.get_current_difficulty_at(warden.block_position());
    let _ = warden.finalize_spawn(world, difficulty, EntitySpawnReason::Triggered, None);

    assert_eq!(warden.pose(), EntityPose::Emerging);
    let brain = warden.living_base().brain();
    assert!(brain.has_memory_value(&memory::IS_EMERGING));
    assert!(brain.has_memory_value(&memory::DIG_COOLDOWN));

    let player = player(world, DVec3::new(10.5, 64.0, 8.5));
    assert!(!warden.hurt_server(world, &player_attack(&player), 1.0));
    assert_eq!(warden.anger_level(), AngerLevel::Calm);
}

#[test]
fn a_player_hit_makes_it_angry_and_fight_back() {
    let fixture = world("warden_hurt");
    let world = &fixture.world;
    let warden = warden(world);
    let player = player(world, DVec3::new(10.5, 64.0, 8.5));

    assert!(warden.hurt_server(world, &player_attack(&player), 1.0));

    assert!(warden.anger_level().is_angry());
    assert_eq!(warden.target().map(|target| target.id()), Some(player.id()));
    assert!(
        warden
            .living_base()
            .brain()
            .has_memory_value(&memory::SONIC_BOOM_COOLDOWN),
        "a fresh fight starts with the sonic boom on cooldown"
    );
}

#[test]
fn creative_players_and_other_wardens_are_never_targets() {
    let fixture = world("warden_targets");
    let world = &fixture.world;
    let warden = warden(world);
    let other = self::warden(world);
    let player = player(world, DVec3::new(10.5, 64.0, 8.5));
    assert!(warden.can_target_entity(player.as_ref()));

    player.restore_game_modes(GameType::Creative, None);
    assert!(!warden.can_target_entity(player.as_ref()));
    assert!(!warden.can_target_entity(other.as_ref()));
}

#[test]
fn a_heard_footstep_angers_it_and_sends_it_to_investigate() {
    let fixture = world("warden_vibration");
    let world = &fixture.world;
    let warden = warden(world);
    let player = player(world, DVec3::new(12.5, 64.0, 8.5));
    let source: SharedEntity = Arc::<Player>::clone(&player);
    let step = BlockPos::new(12, 64, 8);

    warden.on_receive_vibration(world, step, Some(source), None);

    assert_eq!(warden.anger_level(), AngerLevel::Calm);
    assert_eq!(warden.active_anger(), super::DEFAULT_ANGER);
    let brain = warden.living_base().brain();
    assert!(brain.has_memory_value(&memory::VIBRATION_COOLDOWN));
    assert_eq!(brain.get_memory(&memory::DISTURBANCE_LOCATION), Some(step));
}

#[test]
fn anger_is_saved_by_uuid() {
    let fixture = world("warden_save");
    let world = &fixture.world;
    let warden = warden(world);
    let player = player(world, DVec3::new(10.5, 64.0, 8.5));
    let source: SharedEntity = Arc::<Player>::clone(&player);
    warden.increase_anger_at(Some(&source), 60, false);

    let mut saved = NbtCompound::new();
    warden.save_additional(&mut saved);
    let mut bytes = Vec::new();
    saved.write(&mut bytes);
    let borrowed = read_compound(&mut Cursor::new(&bytes)).expect("saved warden should parse");

    let loaded = self::warden(world);
    loaded.load_additional((&borrowed).into());
    let pending = loaded.anger.lock().anger_by_uuid().to_vec();
    assert_eq!(pending, vec![(player.uuid(), 60)]);
}

#[test]
fn a_sonic_boom_hurts_and_flings_its_target_through_armor() {
    let fixture = world("warden_sonic_boom");
    let world = &fixture.world;
    let warden = warden(world);
    let player = player(world, DVec3::new(14.5, 64.0, 8.5));
    let health = player.get_health();
    let target = LivingEntityHandle::new(Arc::<Player>::clone(&player))
        .expect("players are living entities");
    let entity: SharedEntity = Arc::<WardenEntity>::clone(&warden);

    SonicBoom::blast_for_test(world, &warden, &entity, &target);

    assert!(player.get_health() < health);
    assert!(player.velocity().x > 0.0, "flung away from the warden");
}

#[test]
fn a_warden_without_a_dig_cooldown_digs_away() {
    let fixture = world("warden_digs_away");
    let world = &fixture.world;
    let warden = warden(world);

    let mut dug = false;
    for tick in 1..=DIG_AWAY_TICKS {
        advance_test_game_time_to(world, tick);
        Arc::<WardenEntity>::clone(&warden).tick();
        dug |= warden.pose() == EntityPose::Digging;
        if warden.removal_reason().is_some() {
            break;
        }
    }

    assert!(dug, "it sinks into the ground first");
    assert_eq!(warden.removal_reason(), Some(RemovalReason::Discarded));
}
