use std::iter;
use std::sync::Arc;

use glam::DVec3;
use simdnbt::owned::NbtCompound;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::{BlockStateProperties, TrialSpawnerState};
use steel_registry::trial_spawner::TrialSpawnerConfigHolder;
use steel_registry::vanilla_mob_effects;
use steel_registry::{vanilla_blocks, vanilla_entities, vanilla_game_rules, vanilla_items};
use steel_utils::nbt::parse_snbt_compound;
use steel_utils::types::{Difficulty, GameType, UpdateFlags};
use steel_utils::{BlockPos, ChunkPos, Downcast as _, PackedBlockPos, UuidExt as _, WorldAabb};
use uuid::Uuid;

use super::TrialSpawnerBlockEntity;
use crate::block_entity::BlockEntity;
use crate::bootstrap::init_globals;
use crate::entity::entities::{ItemEntity, OminousItemSpawnerEntity};
use crate::entity::{
    Entity as _, LivingEntity as _, MobEffectInstance, SharedEntity, next_entity_id,
};
use crate::player::{Player, ResetReason};
use crate::test_support::{
    TestPlayerBuilder, TestWorld, advance_test_game_time_to, dropped_items, fresh_test_world,
    insert_ready_full_chunk,
};
use crate::world::{LevelReader as _, World};

const POS: BlockPos = BlockPos::new(8, 64, 8);
/// Player scans run once every 20 ticks.
const SCAN_TICKS: i64 = 20;
/// Upper bound on the ticks a test waits for something to happen.
const MAX_WAIT_TICKS: i64 = 400;
/// Ticks after a trial ends until its first reward: the shutter opens after 40 ticks and
/// rewards come out every 30 ticks of the cooldown.
const FIRST_EJECTION_TICKS: i64 = 60;
/// Enough ticks for the first reward and the shutter closing after it.
const REWARD_TICKS: i64 = 100;
/// Vanilla `DETECT_PLAYER_SPAWN_BUFFER`.
const FIRST_SPAWN_DELAY: i64 = 40;
const COOLDOWN_TICKS: i64 = 200;
/// Search size covering the whole test chunk.
const CHUNK_SEARCH_SIZE: f64 = 32.0;
const SILVERFISH_CONFIG: &str = r#"{
    spawn_potentials: [{weight: 1, data: {entity: {id: "minecraft:silverfish"}}}],
    total_mobs: 2.0f, total_mobs_added_per_player: 0.0f,
    simultaneous_mobs: 1.0f, simultaneous_mobs_added_per_player: 0.0f,
    ticks_between_spawn: 0,
    loot_tables_to_eject: [{weight: 1, data: "minecraft:spawners/trial_chamber/key"}]
}"#;

fn silverfish_trial(extra: &str) -> String {
    format!(
        "{{normal_config: {SILVERFISH_CONFIG}, ominous_config: {SILVERFISH_CONFIG}, \
         target_cooldown_length: {COOLDOWN_TICKS}{extra}}}"
    )
}

fn fixture(name: &'static str) -> TestWorld {
    init_globals();
    let fixture = fresh_test_world(name);
    let world = &fixture.world;
    insert_ready_full_chunk(world, ChunkPos::from_block_pos(POS));
    assert!(world.set_block(
        POS,
        vanilla_blocks::TRIAL_SPAWNER.default_state(),
        UpdateFlags::UPDATE_ALL
    ));
    fixture
}

fn with_spawner<R>(world: &World, f: impl FnOnce(&TrialSpawnerBlockEntity) -> R) -> R {
    let Some(block_entity) = world.get_block_entity(POS) else {
        panic!("trial spawner has no block entity");
    };
    let Some(spawner) = block_entity.downcast_ref::<TrialSpawnerBlockEntity>() else {
        panic!("block entity is not a trial spawner");
    };
    f(spawner)
}

fn load(world: &World, snbt: &str) {
    let nbt = parse_snbt_compound(snbt).expect("test SNBT should parse");
    with_spawner(world, |spawner| spawner.load_with_owned_components(&nbt))
        .expect("trial spawner NBT should load");
}

fn saved(world: &World) -> NbtCompound {
    with_spawner(world, BlockEntity::save_custom_only)
}

fn uuids(nbt: &NbtCompound, key: &str) -> Vec<Uuid> {
    nbt.list(key)
        .and_then(|list| list.int_arrays())
        .map_or_default(|arrays| {
            arrays
                .iter()
                .filter_map(|array| Uuid::from_int_array(array))
                .collect()
        })
}

fn state(world: &World) -> TrialSpawnerState {
    world
        .get_block_state(POS)
        .get_value(&BlockStateProperties::TRIAL_SPAWNER_STATE)
}

fn block_is_ominous(world: &World) -> bool {
    world
        .get_block_state(POS)
        .get_value(&BlockStateProperties::OMINOUS)
}

fn tick(world: &Arc<World>) {
    advance_test_game_time_to(world, world.game_time() + 1);
    with_spawner(world, |spawner| spawner.tick(world));
}

fn tick_for(world: &Arc<World>, ticks: i64) {
    for _ in 0..ticks {
        tick(world);
    }
}

fn tick_until(world: &Arc<World>, done: impl Fn(&Arc<World>) -> bool) {
    for _ in 0..MAX_WAIT_TICKS {
        if done(world) {
            return;
        }
        tick(world);
    }
    panic!("condition not reached within {MAX_WAIT_TICKS} ticks");
}

fn nearby_player(world: &Arc<World>, name: &'static str) -> Arc<Player> {
    let player = TestPlayerBuilder::new(Arc::clone(world), name, next_entity_id()).build();
    assert!(
        player
            .try_set_position(DVec3::new(
                f64::from(POS.x()) + 2.5,
                f64::from(POS.y()),
                f64::from(POS.z()) + 0.5
            ))
            .is_ok()
    );
    assert!(world.add_player(Arc::clone(&player), ResetReason::InitialJoin));
    player
}

/// The living mobs the spawner currently counts toward its trial.
fn tracked_mobs(world: &World) -> Vec<SharedEntity> {
    uuids(&saved(world), "current_mobs")
        .iter()
        .filter_map(|uuid| world.get_entity_by_uuid(uuid))
        .filter(|mob| mob.is_alive())
        .collect()
}

fn item_spawners(world: &World) -> Vec<SharedEntity> {
    world.get_entities_in_aabb_matching(
        &WorldAabb::of_size(
            POS.get_center(),
            CHUNK_SEARCH_SIZE,
            CHUNK_SEARCH_SIZE,
            CHUNK_SEARCH_SIZE,
        ),
        |entity| entity.entity_type() == &vanilla_entities::OMINOUS_ITEM_SPAWNER,
    )
}

fn waiting_trial(name: &'static str) -> TestWorld {
    let fixture = fixture(name);
    load(&fixture.world, &silverfish_trial(""));
    tick(&fixture.world);
    assert_eq!(state(&fixture.world), TrialSpawnerState::WaitingForPlayers);
    fixture
}

#[test]
fn spawn_eggs_restart_the_spawner_with_their_entity() {
    let fixture = fixture("trial_spawner_spawn_egg");
    let world = &fixture.world;
    load(
        world,
        r#"{normal_config: "minecraft:trial_chamber/breeze/normal",
            registered_players: [[I; 1, 2, 3, 4]], total_mobs_spawned: 3}"#,
    );
    world.set_block(
        POS,
        world.get_block_state(POS).set_value(
            &BlockStateProperties::TRIAL_SPAWNER_STATE,
            TrialSpawnerState::Cooldown,
        ),
        UpdateFlags::UPDATE_ALL,
    );

    let Some(block_entity) = world.get_block_entity(POS) else {
        panic!("trial spawner has no block entity");
    };
    let Some(spawner) = block_entity.as_spawner() else {
        panic!("trial spawners accept spawn eggs");
    };
    spawner.set_entity_id(&vanilla_entities::SILVERFISH);

    let config = with_spawner(world, TrialSpawnerBlockEntity::config);
    for holder in [&config.normal, &config.ominous] {
        let TrialSpawnerConfigHolder::Direct(value) = holder else {
            panic!("spawn eggs inline both configs");
        };
        assert_eq!(value.spawn_potentials.len(), 1);
        assert_eq!(
            value.spawn_potentials[0]
                .data
                .entity_to_spawn
                .string("id")
                .map(ToString::to_string),
            Some("minecraft:silverfish".to_owned())
        );
    }
    assert_eq!(
        config.normal.value().ticks_between_spawn,
        20,
        "the overridden config keeps its other fields"
    );
    let saved = saved(world);
    assert!(!saved.contains("registered_players"));
    assert!(!saved.contains("total_mobs_spawned"));
    assert_eq!(state(world), TrialSpawnerState::Inactive);
}

#[test]
fn inactive_spawners_wake_only_for_creatable_mobs() {
    let fixture = fixture("trial_spawner_display_entity");
    let world = &fixture.world;
    load(
        world,
        &format!(
            "{{normal_config: {}}}",
            SILVERFISH_CONFIG.replace("minecraft:silverfish", "minecraft:mannequin")
        ),
    );
    tick_for(world, SCAN_TICKS);
    assert_eq!(
        state(world),
        TrialSpawnerState::Inactive,
        "Steel cannot create mannequins yet"
    );

    load(world, &silverfish_trial(""));
    tick(world);
    assert_eq!(state(world), TrialSpawnerState::WaitingForPlayers);
}

#[test]
fn only_survival_players_in_sight_start_a_trial() {
    let fixture = waiting_trial("trial_spawner_detection");
    let world = &fixture.world;
    let player = nearby_player(world, "Challenger");
    let wall = [POS.east(), POS.east().above()];

    player.restore_game_modes(GameType::Creative, None);
    tick_for(world, SCAN_TICKS);
    assert_eq!(state(world), TrialSpawnerState::WaitingForPlayers);

    player.restore_game_modes(GameType::Survival, None);
    for pos in wall {
        assert!(world.set_block(
            pos,
            vanilla_blocks::STONE.default_state(),
            UpdateFlags::UPDATE_ALL
        ));
    }
    tick_for(world, SCAN_TICKS);
    assert_eq!(state(world), TrialSpawnerState::WaitingForPlayers);

    for pos in wall {
        assert!(world.set_block(
            pos,
            vanilla_blocks::AIR.default_state(),
            UpdateFlags::UPDATE_ALL
        ));
    }
    // Vanilla scans when the packed position plus the game time is a multiple of 20.
    let packed_pos = PackedBlockPos::from(POS).as_raw();
    while (packed_pos + world.game_time() + 1) % SCAN_TICKS != 0 {
        tick(world);
        assert_eq!(state(world), TrialSpawnerState::WaitingForPlayers);
    }
    tick(world);
    assert_eq!(state(world), TrialSpawnerState::Active);
    assert_eq!(uuids(&saved(world), "registered_players"), [player.uuid()]);
}

/// Turns off one of the conditions trial spawners need.
type Disabler = fn(&World);

#[test]
fn disabled_spawning_keeps_a_trial_from_starting() {
    let disablers: [(&'static str, Disabler); 3] = [
        ("trial_spawner_peaceful", |world| {
            world.set_difficulty(Difficulty::Peaceful);
        }),
        ("trial_spawner_no_mob_spawning", |world| {
            assert!(world.set_game_rule(&vanilla_game_rules::SPAWN_MOBS, false));
        }),
        ("trial_spawner_blocks_disabled", |world| {
            assert!(world.set_game_rule(&vanilla_game_rules::SPAWNER_BLOCKS_WORK, false));
        }),
    ];
    for (name, disable) in disablers {
        let fixture = waiting_trial(name);
        let world = &fixture.world;
        let _player = nearby_player(world, "Challenger");
        disable(world);
        tick_for(world, SCAN_TICKS);
        assert_eq!(state(world), TrialSpawnerState::WaitingForPlayers, "{name}");
        assert!(!saved(world).contains("registered_players"), "{name}");
    }
}

#[test]
fn active_trials_spawn_persistent_mobs_up_to_their_limits() {
    let fixture = waiting_trial("trial_spawner_spawning");
    let world = &fixture.world;
    let _player = nearby_player(world, "Challenger");
    tick_until(world, |world| state(world) == TrialSpawnerState::Active);
    let detected_at = world.game_time();
    tick_until(world, |world| tracked_mobs(world).len() == 1);
    assert!(
        world.game_time() >= detected_at + FIRST_SPAWN_DELAY,
        "new players get a head start"
    );

    let first = tracked_mobs(world);
    let Some(mob) = first[0].as_mob() else {
        panic!("trial spawner mobs are mobs");
    };
    assert!(mob.is_persistence_required());
    assert_eq!(first[0].entity_type(), &vanilla_entities::SILVERFISH);
    tick_for(world, SCAN_TICKS);
    assert_eq!(
        tracked_mobs(world).len(),
        1,
        "one simultaneous mob at a time"
    );

    first[0].kill(world);
    tick_until(world, |world| {
        let mobs = tracked_mobs(world);
        mobs.len() == 1 && mobs[0].uuid() != first[0].uuid()
    });
    assert_eq!(saved(world).int("total_mobs_spawned"), Some(2));
}

#[test]
fn finished_trials_eject_a_reward_per_player_then_cool_down() {
    let fixture = waiting_trial("trial_spawner_reward");
    let world = &fixture.world;
    let _player = nearby_player(world, "Challenger");
    for _ in 0..2 {
        tick_until(world, |world| !tracked_mobs(world).is_empty());
        for mob in tracked_mobs(world) {
            mob.kill(world);
        }
    }
    tick_until(world, |world| {
        state(world) == TrialSpawnerState::WaitingForRewardEjection
    });
    let finished_at = world.game_time();

    tick_for(world, FIRST_EJECTION_TICKS - 1);
    assert!(dropped_items(world, POS.above().get_center()).is_empty());
    tick_for(world, REWARD_TICKS - FIRST_EJECTION_TICKS + 1);
    let rewards = dropped_items(world, POS.above().get_center());
    assert_eq!(rewards.len(), 1, "one reward for the one player");
    let Some(reward) = rewards[0].downcast_ref::<ItemEntity>() else {
        panic!("rewards are item entities");
    };
    assert!(reward.get_item().is(&vanilla_items::TRIAL_KEY));
    assert!(
        reward.position().y > f64::from(POS.y()) + 1.0,
        "rewards come out of the top"
    );
    assert_eq!(state(world), TrialSpawnerState::Cooldown);

    tick_until(world, |world| state(world) != TrialSpawnerState::Cooldown);
    assert_eq!(
        state(world),
        TrialSpawnerState::WaitingForPlayers,
        "players without an omen cannot restart a cooling spawner"
    );
    assert_eq!(world.game_time(), finished_at + COOLDOWN_TICKS);
}

#[test]
fn bad_omen_turns_a_running_trial_ominous() {
    let fixture = waiting_trial("trial_spawner_bad_omen");
    let world = &fixture.world;
    let player = nearby_player(world, "Raider");
    tick_until(world, |world| !tracked_mobs(world).is_empty());
    let normal_mob = Arc::clone(&tracked_mobs(world)[0]);

    let bad_omen_amplifier = 2;
    player.add_mob_effect(MobEffectInstance::with_duration(
        vanilla_mob_effects::BAD_OMEN,
        COOLDOWN_TICKS as i32,
        bad_omen_amplifier,
    ));
    tick_until(world, |world| block_is_ominous(world));

    assert!(!player.has_mob_effect(vanilla_mob_effects::BAD_OMEN));
    let Some(trial_omen) = player.mob_effect(vanilla_mob_effects::TRIAL_OMEN) else {
        panic!("bad omen becomes trial omen");
    };
    assert_eq!(trial_omen.amplifier(), 0);
    assert_eq!(trial_omen.duration(), 18_000 * (bad_omen_amplifier + 1));
    assert!(normal_mob.is_removed(), "the normal trial's mobs vanish");
    assert!(
        tracked_mobs(world)
            .iter()
            .all(|mob| mob.uuid() != normal_mob.uuid())
    );
    assert_eq!(state(world), TrialSpawnerState::Active);
    assert!(with_spawner(world, TrialSpawnerBlockEntity::is_ominous));
}

#[test]
fn ominous_trials_drop_item_spawners_on_their_players() {
    let fixture = fixture("trial_spawner_ominous_items");
    let world = &fixture.world;
    load(world, &silverfish_trial(""));
    world.set_block(
        POS,
        world
            .get_block_state(POS)
            .set_value(&BlockStateProperties::OMINOUS, true),
        UpdateFlags::UPDATE_ALL,
    );
    tick(world);
    let player = nearby_player(world, "Raider");

    tick_until(world, |world| !item_spawners(world).is_empty());
    let spawned = item_spawners(world);
    assert_eq!(spawned.len(), 1);
    let Some(item_spawner) = spawned[0].downcast_ref::<OminousItemSpawnerEntity>() else {
        panic!("ominous item spawner entity type");
    };
    assert!(!item_spawner.item().is_empty());

    let spot = item_spawner.position();
    let above_a_target = iter::once(player.position())
        .chain(tracked_mobs(world).iter().map(|mob| mob.position()))
        .any(|target| {
            BlockPos::from(spot).x() == BlockPos::from(target).x()
                && BlockPos::from(spot).z() == BlockPos::from(target).z()
                && spot.y > target.y
        });
    assert!(above_a_target, "item spawners appear above a player or mob");
}

#[test]
fn nbt_keeps_registry_configs_by_key_and_defaults_malformed_fields() {
    let fixture = fixture("trial_spawner_nbt");
    let world = &fixture.world;
    load(
        world,
        r#"{
            normal_config: "minecraft:trial_chamber/breeze/normal",
            ominous_config: {spawn_range: 2},
            target_cooldown_length: 100,
            required_player_range: 200,
            registered_players: [[I; 1, 2, 3, 4]],
            current_mobs: [[I; 5, 6, 7, 8], [I; 9]],
            cooldown_ends_at: 50L,
            total_mobs_spawned: -1,
            spawn_data: {entity: {id: "minecraft:pig"}, equipment: {slot_drop_chances: 0.5f}},
            ejecting_loot_table: "minecraft:spawners/trial_chamber/key"
        }"#,
    );
    let saved = saved(world);

    assert_eq!(
        saved.string("normal_config").map(ToString::to_string),
        Some("minecraft:trial_chamber/breeze/normal".to_owned())
    );
    assert_eq!(
        saved
            .compound("ominous_config")
            .and_then(|config| config.int("spawn_range")),
        Some(2)
    );
    assert_eq!(saved.int("target_cooldown_length"), Some(100));
    assert!(
        !saved.contains("required_player_range"),
        "an out of range value reads as the default, which saving omits"
    );
    assert_eq!(
        uuids(&saved, "registered_players"),
        [Uuid::from_int_array(&[1, 2, 3, 4]).expect("four ints")]
    );
    assert!(
        !saved.contains("current_mobs"),
        "one malformed UUID drops the set"
    );
    assert_eq!(saved.long("cooldown_ends_at"), Some(50));
    assert!(!saved.contains("total_mobs_spawned"));
    assert!(
        !saved.contains("spawn_data"),
        "lenient spawn data drops malformed equipment entirely"
    );
    assert_eq!(
        saved.string("ejecting_loot_table").map(ToString::to_string),
        Some("minecraft:spawners/trial_chamber/key".to_owned())
    );
}

#[test]
fn clients_see_the_next_spawn_time_only_while_active() {
    let fixture = fixture("trial_spawner_update_tag");
    let world = &fixture.world;
    load(
        world,
        &silverfish_trial(
            r#", next_mob_spawns_at: 77L, spawn_data: {entity: {id: "minecraft:silverfish"}}"#,
        ),
    );
    let update_tag = || with_spawner(world, BlockEntity::get_update_tag).unwrap_or_default();

    let inactive = update_tag();
    assert!(inactive.contains("spawn_data"));
    assert!(!inactive.contains("next_mob_spawns_at"));

    world.set_block(
        POS,
        world.get_block_state(POS).set_value(
            &BlockStateProperties::TRIAL_SPAWNER_STATE,
            TrialSpawnerState::Active,
        ),
        UpdateFlags::UPDATE_ALL,
    );
    assert_eq!(update_tag().long("next_mob_spawns_at"), Some(77));
}
