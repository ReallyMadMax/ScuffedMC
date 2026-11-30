use std::io::Cursor;
use std::sync::Arc;

use glam::DVec3;
use simdnbt::borrow::read_compound;
use simdnbt::owned::NbtCompound;
use steel_registry::{
    RegistryEntry as _, init_vanilla_registry, vanilla_damage_types, vanilla_entities,
    vanilla_mob_effects, vanilla_poi_types,
};
use steel_utils::types::Difficulty;
use steel_utils::{BlockPos, ChunkPos};

use super::{Raid, RaidStatus, Raider, Raids, is_ominous_banner};
use crate::behavior::init_behaviors;
use crate::entity::damage::DamageSource;
use crate::entity::entities::WitchEntity;
use crate::entity::{
    Entity, EntitySpawnReason, LivingEntity, Mob, MobEffectInstance, SharedEntity, init_entities,
    next_entity_id,
};
use crate::inventory::equipment::EquipmentSlot;
use crate::player::{Player, ResetReason};
use crate::test_support::{
    TestPlayerBuilder, TestWorld, fresh_test_world, insert_ready_full_chunk,
};
use crate::world::World;

const CENTER: BlockPos = BlockPos::new(8, 64, 8);
const RAIDER_POS: DVec3 = DVec3::new(8.5, 64.0, 8.5);

fn world(key: &'static str) -> TestWorld {
    init_vanilla_registry();
    init_behaviors();
    init_entities();
    let fixture = fresh_test_world(key);
    insert_ready_full_chunk(&fixture.world, ChunkPos::new(0, 0));
    fixture.world.set_difficulty(Difficulty::Normal);
    fixture
}

/// A claimed bed at the raid center, which makes it a village.
fn make_village(world: &World) {
    let home = &vanilla_poi_types::HOME;
    let mut storage = world.poi_storage.lock();
    storage.add(CENTER, home.id(), home.ticket_count);
    assert!(storage.reserve_ticket(CENTER));
}

fn witch(world: &Arc<World>, pos: DVec3) -> Arc<WitchEntity> {
    let witch = Arc::new(WitchEntity::new(
        &vanilla_entities::WITCH,
        next_entity_id(),
        pos,
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<WitchEntity>::clone(&witch))
        .expect("the witch attaches to the loaded chunk");
    witch
}

fn shared(witch: &Arc<WitchEntity>) -> SharedEntity {
    Arc::<WitchEntity>::clone(witch)
}

fn player(world: &Arc<World>) -> Arc<Player> {
    let player = TestPlayerBuilder::new(Arc::clone(world), "Hero", next_entity_id()).build();
    assert!(world.add_player(Arc::clone(&player), ResetReason::InitialJoin));
    player
        .teleport_to(RAIDER_POS)
        .expect("the player moves into the village");
    player
}

#[test]
fn a_new_raid_waits_for_its_first_wave() {
    init_vanilla_registry();
    let raid = Raid::new(CENTER, Difficulty::Normal);
    assert_eq!(raid.group_count(), 5);
    assert!(raid.is_active());
    assert!(!raid.is_started());
    assert_eq!(raid.status(), RaidStatus::Ongoing);
    assert!(raid.bar_progress().abs() < f32::EPSILON);
    assert_eq!(Raid::new(CENTER, Difficulty::Easy).group_count(), 3);
    assert_eq!(Raid::new(CENTER, Difficulty::Hard).group_count(), 7);
}

#[test]
fn enchant_odds_follow_the_omen_level() {
    init_vanilla_registry();
    let raid = Raid::new(CENTER, Difficulty::Normal);
    for (level, odds) in [(1, 0.0), (2, 0.1), (3, 0.25), (4, 0.5), (5, 0.75)] {
        raid.set_raid_omen_level(level);
        assert!(
            (raid.enchant_odds() - odds).abs() < f32::EPSILON,
            "level {level}"
        );
    }
}

#[test]
fn raids_round_trip_through_their_saved_form() {
    init_vanilla_registry();
    let raids = Raids::default();
    let raid = Arc::new(Raid::new(CENTER, Difficulty::Hard));
    raid.set_raid_omen_level(3);
    raid.add_hero_of_the_village(uuid::Uuid::from_u128(7));
    let id = raids.insert_for_test(Arc::clone(&raid));

    let loaded = raids.round_trip_for_test();
    let loaded_raid = loaded.get(id).expect("the raid keeps its id");
    assert_eq!(loaded_raid.center(), CENTER);
    assert_eq!(loaded_raid.group_count(), 7);
    assert_eq!(loaded_raid.raid_omen_level(), 3);
    assert_eq!(
        loaded_raid.heroes_of_the_village(),
        vec![uuid::Uuid::from_u128(7)]
    );
}

#[test]
fn a_raid_covers_96_blocks_around_its_center() {
    init_vanilla_registry();
    let raids = Raids::default();
    let raid = Arc::new(Raid::new(CENTER, Difficulty::Normal));
    raids.insert_for_test(Arc::clone(&raid));
    assert!(raids.raid_at(CENTER.offset(95, 0, 0)).is_some());
    assert!(raids.raid_at(CENTER.offset(96, 0, 0)).is_none());
    raid.stop();
    assert!(
        raids.raid_at(CENTER).is_none(),
        "a stopped raid is inactive"
    );
}

#[test]
fn joining_a_raid_sets_the_wave_and_counts_the_health() {
    let fixture = world("raid_join");
    let world = &fixture.world;
    let witch = witch(world, RAIDER_POS);
    let raid = Arc::new(Raid::new(CENTER, Difficulty::Normal));

    raid.join_raid(world, 2, &shared(&witch), None, true);

    assert!(
        witch
            .current_raid()
            .is_some_and(|joined| Arc::ptr_eq(&joined, &raid))
    );
    assert_eq!(witch.wave(), 2);
    assert!(witch.can_join_raid());
    assert_eq!(raid.total_raiders_alive(), 1);
    assert!((raid.total_health() - witch.get_health()).abs() < f32::EPSILON);
    assert!((raid.bar_progress() - 1.0).abs() < f32::EPSILON);
}

#[test]
fn joining_twice_keeps_one_copy() {
    let fixture = world("raid_join_twice");
    let world = &fixture.world;
    let witch = witch(world, RAIDER_POS);
    let raid = Arc::new(Raid::new(CENTER, Difficulty::Normal));
    raid.join_raid(world, 1, &shared(&witch), None, true);
    raid.join_raid(world, 1, &shared(&witch), None, true);
    assert_eq!(raid.total_raiders_alive(), 1);
}

#[test]
fn a_dying_raider_leaves_its_raid_and_its_player_killer_is_a_hero() {
    let fixture = world("raid_hero");
    let world = &fixture.world;
    let witch = witch(world, RAIDER_POS);
    let hero = player(world);
    let raid = Arc::new(Raid::new(CENTER, Difficulty::Normal));
    raid.join_raid(world, 1, &shared(&witch), None, true);

    let hero_entity: SharedEntity = Arc::<Player>::clone(&hero);
    witch.die(&DamageSource::direct(
        &vanilla_damage_types::PLAYER_ATTACK,
        hero_entity,
    ));

    assert_eq!(raid.total_raiders_alive(), 0);
    assert!(witch.current_raid().is_none());
    assert_eq!(raid.heroes_of_the_village(), vec![hero.uuid()]);
}

#[test]
fn raiders_stay_in_a_raid_and_patrols_only_despawn_far_away() {
    let fixture = world("raid_despawn");
    let world = &fixture.world;
    let witch = witch(world, RAIDER_POS);
    assert!(witch.remove_when_far_away(1.0), "not patrolling");
    witch.set_patrolling(true);
    assert!(!witch.remove_when_far_away(16_384.0));
    assert!(witch.remove_when_far_away(16_385.0));

    let raid = Arc::new(Raid::new(CENTER, Difficulty::Normal));
    raid.join_raid(world, 1, &shared(&witch), None, true);
    assert!(!witch.remove_when_far_away(1.0e9));
    assert!(witch.requires_custom_persistence());
}

#[test]
fn patrol_state_round_trips_through_nbt() {
    let fixture = world("raid_patrol_nbt");
    let world = &fixture.world;
    let witch = witch(world, RAIDER_POS);
    witch.set_patrol_target(BlockPos::new(100, 70, -40));
    witch.set_patrol_leader(true);
    witch.set_wave(3);
    witch.set_can_join_raid(true);
    let mut nbt = NbtCompound::new();
    witch.save_additional(&mut nbt);

    let loaded = self::witch(world, RAIDER_POS);
    let mut bytes = Vec::new();
    nbt.write(&mut bytes);
    let borrowed =
        read_compound(&mut Cursor::new(bytes.as_slice())).expect("the saved raider reads back");
    loaded.load_additional((&borrowed).into());

    assert_eq!(loaded.patrol_target(), Some(BlockPos::new(100, 70, -40)));
    assert!(loaded.is_patrol_leader());
    assert!(loaded.is_patrolling());
    assert_eq!(loaded.wave(), 3);
    assert!(loaded.can_join_raid());
}

#[test]
fn a_patrol_spawn_patrols() {
    let fixture = world("raid_patrol_spawn");
    let world = &fixture.world;
    let witch = witch(world, RAIDER_POS);
    let difficulty = world.get_current_difficulty_at(CENTER);
    let _ = witch.finalize_spawn(world, difficulty, EntitySpawnReason::Patrol, None);
    assert!(witch.is_patrolling());
    assert!(!witch.is_patrol_leader(), "witches never lead");
}

#[test]
fn a_leader_wears_the_ominous_banner() {
    let fixture = world("raid_leader_banner");
    let world = &fixture.world;
    let witch = witch(world, RAIDER_POS);
    let raid = Arc::new(Raid::new(CENTER, Difficulty::Normal));
    raid.set_leader(1, &shared(&witch));
    assert!(is_ominous_banner(
        &witch.equipment_in_slot(EquipmentSlot::Head)
    ));
    assert!(raid.leader(1).is_some());
}

#[test]
fn a_raid_outside_a_village_stops_before_its_first_wave() {
    let fixture = world("raid_no_village");
    let world = &fixture.world;
    let raid = Arc::new(Raid::new(CENTER, Difficulty::Normal));
    raid.tick(world);
    assert!(raid.is_stopped());
}

#[test]
fn peaceful_stops_a_raid() {
    let fixture = world("raid_peaceful");
    let world = &fixture.world;
    make_village(world);
    world.set_difficulty(Difficulty::Peaceful);
    let raid = Arc::new(Raid::new(CENTER, Difficulty::Normal));
    raid.tick(world);
    assert!(raid.is_stopped());
}

#[test]
fn a_raid_in_a_village_counts_down_and_shows_its_bar() {
    let fixture = world("raid_countdown");
    let world = &fixture.world;
    make_village(world);
    let _hero = player(world);
    let raids = &world.raids;
    let raid = Arc::new(Raid::new(CENTER, Difficulty::Normal));
    raids.insert_for_test(Arc::clone(&raid));

    raid.tick(world);

    assert_eq!(raid.status(), RaidStatus::Ongoing);
    assert!(
        raid.bar_progress() > 0.0,
        "the pre-raid countdown fills the bar"
    );
    assert_eq!(raid.bar_players(), 1, "the player in the raid sees the bar");
}

#[test]
fn a_raid_omen_starts_a_raid_at_the_village() {
    let fixture = world("raid_omen_start");
    let world = &fixture.world;
    make_village(world);
    let hero = player(world);
    assert!(hero.add_mob_effect(MobEffectInstance::with_duration(
        vanilla_mob_effects::RAID_OMEN,
        600,
        1
    )));

    let raid = world
        .raids
        .create_or_extend_raid(world, &hero, CENTER)
        .expect("a village starts a raid");

    assert_eq!(raid.center(), CENTER);
    assert_eq!(raid.raid_omen_level(), 2);
    assert!(world.raids.id_of(&raid).is_some());
}

#[test]
fn a_raider_in_a_raid_area_joins_it() {
    let fixture = world("raid_ai_join");
    let world = &fixture.world;
    make_village(world);
    let raid = Arc::new(Raid::new(CENTER, Difficulty::Normal));
    world.raids.insert_for_test(Arc::clone(&raid));
    let witch = witch(world, RAIDER_POS);
    witch.set_can_join_raid(true);

    assert_eq!(
        world.game_time() % 20,
        0,
        "a fresh world searches this tick"
    );
    witch.raider_ai_step(&shared(&witch));

    assert!(
        witch
            .current_raid()
            .is_some_and(|joined| Arc::ptr_eq(&joined, &raid))
    );
}

#[test]
fn a_bad_omen_in_a_village_becomes_a_raid_omen_there() {
    use crate::entity::mob_effect::{BadOmenBehavior, MobEffectBehavior as _};
    let fixture = world("raid_bad_omen");
    let world = &fixture.world;
    make_village(world);
    let hero = player(world);

    let keep = BadOmenBehavior.apply_effect_tick(world, hero.as_ref(), 2);

    assert!(!keep, "the bad omen is used up");
    let omen = hero
        .mob_effect(vanilla_mob_effects::RAID_OMEN)
        .expect("a raid omen follows");
    assert_eq!(omen.amplifier(), 2);
    assert_eq!(hero.raid_omen_position(), Some(hero.block_position()));
}

#[test]
fn a_bad_omen_outside_a_village_waits() {
    use crate::entity::mob_effect::{BadOmenBehavior, MobEffectBehavior as _};
    let fixture = world("raid_bad_omen_wild");
    let world = &fixture.world;
    let hero = player(world);
    assert!(BadOmenBehavior.apply_effect_tick(world, hero.as_ref(), 0));
    assert!(hero.mob_effect(vanilla_mob_effects::RAID_OMEN).is_none());
}

#[test]
fn an_ending_raid_omen_starts_the_raid() {
    use crate::entity::mob_effect::{MobEffectBehavior as _, RaidOmenBehavior};
    let fixture = world("raid_omen_ends");
    let world = &fixture.world;
    make_village(world);
    let hero = player(world);
    assert!(hero.add_mob_effect(MobEffectInstance::with_duration(
        vanilla_mob_effects::RAID_OMEN,
        1,
        0
    )));
    hero.set_raid_omen_position(Some(CENTER));

    assert!(RaidOmenBehavior.should_apply_effect_tick_this_tick(1, 0));
    let keep = RaidOmenBehavior.apply_effect_tick(world, hero.as_ref(), 0);

    assert!(!keep);
    assert!(hero.raid_omen_position().is_none());
    let raid = world.raids.raid_at(CENTER).expect("the raid started");
    assert_eq!(raid.raid_omen_level(), 1);
}
