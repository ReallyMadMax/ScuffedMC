//! The fox's day: sleeping in shelter, perching, sheltering from thunder, fleeing,
//! defending those it trusts, picking berries and fetching items.

use std::sync::Arc;

use glam::DVec3;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::BlockStateProperties;
use steel_registry::item_stack::ItemStack;
use steel_registry::vanilla_game_rules::MOB_GRIEFING;
use steel_registry::{
    vanilla_biomes, vanilla_blocks, vanilla_damage_types, vanilla_entities, vanilla_items,
    vanilla_world_clocks,
};
use steel_utils::types::InteractionHand;
use steel_utils::types::{GameType, UpdateFlags};
use steel_utils::{BlockPos, Downcast as _, WorldAabb};

use super::super::goals::{
    DefendTrustedTargetGoal, FoxAvoidEntityGoal, FoxPanicGoal, PerchAndSearchGoal, SeekShelterGoal,
    SleepGoal,
};
use super::{FLOOR_Y, fox, meadow, on_floor, set, shared, spawn_player, tick, tick_until};
use crate::entity::ai::goal::Goal as _;
use crate::entity::damage::DamageSource;
use crate::entity::entities::{
    FoxEntity, ItemEntity, PolarBearEntity, SilverfishEntity, WolfEntity,
};
use crate::entity::{
    AgeableMob, Animal, Entity, LivingEntity, LivingTravelInput, Mob, PathfinderMob, SharedEntity,
    TamableAnimal as _, next_entity_id,
};
use crate::player::Player;
use crate::test_support::TestWorld;
use crate::world::World;

/// Vanilla `SleepGoal` waits up to `reducedTickDelay(140)` goal checks before sleeping.
const SLEEP_TICKS: usize = 600;
const SHELTER_TICKS: usize = 1200;
/// Vanilla `Fox.registerGoals`'s `SeekShelterGoal(1.25)`.
const SHELTER_SPEED: f64 = 1.25;
/// Vanilla `SeekShelterGoal` checks the sky every hundred goal checks, so twice that many
/// pass at least one check.
const SHELTER_CHECKS: usize = 200;
const FLEE_TICKS: usize = 600;
const DEFEND_TICKS: usize = 200;
const FORAGE_TICKS: usize = 1200;
/// The roof of a sheltered meadow, over the foxes' heads.
const ROOF_Y: i32 = FLOOR_Y + 3;
const MIDNIGHT: i64 = 18_000;
/// Pens are this tall, too high for a fox to climb.
const PEN_HEIGHT: i32 = 3;
const BREEDING_TICKS: usize = 1200;
/// Vanilla `FoxBreedGoal.breed`: both parents wait this long before breeding again.
const PARENT_AGE_AFTER_BREEDING: i32 = 6000;
/// The flight spot is random; one of this many tries finds one in the open.
const FLEE_TRIES: usize = 50;

/// Walls in the blocks from `min` to `max` with stone too tall to climb.
fn pen(world: &Arc<World>, min: BlockPos, max: BlockPos) {
    for x in min.x() - 1..=max.x() + 1 {
        for z in min.z() - 1..=max.z() + 1 {
            let inside = (min.x()..=max.x()).contains(&x) && (min.z()..=max.z()).contains(&z);
            if !inside {
                for y in 0..PEN_HEIGHT {
                    set(
                        world,
                        BlockPos::new(x, min.y() + y, z),
                        &vanilla_blocks::STONE,
                    );
                }
            }
        }
    }
}

/// Roofs the meadow over `x_min..=x_max`, darkening it beneath.
fn roof(world: &Arc<World>, x_min: i32, x_max: i32) {
    for x in x_min..=x_max {
        for z in -15..=30 {
            set(world, BlockPos::new(x, ROOF_Y, z), &vanilla_blocks::STONE);
        }
    }
    // The world tick drains queued light updates; tests do so themselves.
    world.chunk_map.broadcast_changed_chunks();
}

/// A taiga meadow roofed all over.
fn den(key: &'static str) -> TestWorld {
    let fixture = meadow(key, &vanilla_biomes::TAIGA);
    roof(&fixture.world, -15, 30);
    fixture
}

fn thunder(world: &World) {
    let mut weather = world.weather.lock();
    weather.rain_level = 1.0;
    weather.thunder_level = 1.0;
}

fn trust(fox: &FoxEntity, player: &Player) {
    fox.add_trusted(player.uuid());
}

#[test]
fn a_sheltered_fox_sleeps_through_the_day() {
    let fixture = den("fox_sleeps");
    let world = &fixture.world;
    let fox = fox(world, on_floor(4, 4));

    assert!(
        tick_until(world, &[shared(&fox)], SLEEP_TICKS, || fox.is_sleeping()),
        "the fox fell asleep"
    );
    assert!(!fox.is_sitting());
}

#[test]
fn a_fox_under_the_open_sky_stays_awake() {
    let fixture = meadow("fox_open_sky", &vanilla_biomes::TAIGA);
    let world = &fixture.world;
    let fox = fox(world, on_floor(4, 4));

    for _ in 0..SLEEP_TICKS {
        tick(world, &[shared(&fox)]);
        assert!(!fox.is_sleeping());
    }
}

/// Whether a fox standing still in the den would fall asleep with `player` beside it.
fn sleeps_beside(key: &'static str, prepare: impl FnOnce(&FoxEntity, &Player)) -> bool {
    let fixture = den(key);
    let world = &fixture.world;
    let player = spawn_player(world, on_floor(10, 4));
    let fox = fox(world, on_floor(4, 4));
    fox.remove_free_will();
    assert!(tick_until(world, &[shared(&fox)], 20, || fox.on_ground()));
    prepare(&fox, &player);
    let mut goal = SleepGoal::new();
    // The goal first waits out its countdown of up to 70 checks.
    (0..SLEEP_TICKS).any(|_| goal.can_use(fox.as_ref()))
}

#[test]
fn strangers_keep_a_fox_awake_but_trusted_and_sneaking_players_do_not() {
    assert!(
        !sleeps_beside("fox_stranger_awake", |_, _| {}),
        "a stranger"
    );
    assert!(
        sleeps_beside("fox_friend_asleep", trust),
        "a trusted player"
    );
    assert!(
        sleeps_beside("fox_sneaker_asleep", |_, player| {
            player.set_shared_shift_key_down(true);
        }),
        "a sneaking player"
    );
    assert!(
        sleeps_beside("fox_creative_asleep", |_, player| {
            player.restore_game_modes(GameType::Creative, None);
        }),
        "a creative player"
    );
    assert!(
        !sleeps_beside("fox_monster_awake", |fox, player| {
            trust(fox, player);
            let Some(world) = fox.level() else {
                panic!("the fox is in the den");
            };
            let _monster = silverfish(&world, 8, 8);
        }),
        "a monster"
    );
    assert!(
        !sleeps_beside("fox_trusted_monster_awake", |fox, player| {
            trust(fox, player);
            let Some(world) = fox.level() else {
                panic!("the fox is in the den");
            };
            let monster = silverfish(&world, 8, 8);
            fox.add_trusted(monster.uuid());
        }),
        "a monster, even one the fox trusts"
    );
}

#[test]
fn a_sleeping_fox_stops_walking() {
    let fixture = den("fox_sleeps_still");
    let world = &fixture.world;
    let fox = fox(world, on_floor(4, 4));
    fox.remove_free_will();
    assert!(tick_until(world, &[shared(&fox)], 20, || fox.on_ground()));
    fox.set_sleeping(true);
    fox.set_travel_input(LivingTravelInput::new(1.0, 0.0, 1.0));

    tick(world, &[shared(&fox)]);

    let input = fox.travel_input();
    assert_eq!((input.sideways(), input.forward()), (0.0, 0.0));
    assert!(fox.is_sleeping());
}

#[test]
fn thunder_wakes_a_sleeping_fox() {
    let fixture = den("fox_thunder_wakes");
    let world = &fixture.world;
    let fox = fox(world, on_floor(4, 4));
    fox.set_sleeping(true);
    thunder(world);

    tick(world, &[shared(&fox)]);

    assert!(!fox.is_sleeping());
}

#[test]
fn a_target_wakes_a_sleeping_fox() {
    let fixture = den("fox_target_wakes");
    let world = &fixture.world;
    let fox = fox(world, on_floor(4, 4));
    let silverfish = silverfish(world, 8, 4);
    fox.set_sleeping(true);
    assert!(fox.set_target(Some(&silverfish)));

    tick(world, &[shared(&fox)]);

    assert!(!fox.is_sleeping());
}

/// A taiga meadow at midnight, roofed over but for a courtyard round (4, 4).
fn courtyard_den(key: &'static str) -> TestWorld {
    let fixture = meadow(key, &vanilla_biomes::TAIGA);
    let world = &fixture.world;
    // At night only the thunder sends a fox to shelter.
    world.set_clock_total_ticks(&vanilla_world_clocks::OVERWORLD, MIDNIGHT);
    // A roofed den round an open courtyard. Vanilla foxes hide where they would rather not
    // walk, which the den's dark podzol is and the courtyard's grass is not.
    let courtyard = |x: i32, z: i32| (2..=6).contains(&x) && (2..=6).contains(&z);
    for x in -15..=30 {
        for z in -15..=30 {
            if !courtyard(x, z) {
                set(world, BlockPos::new(x, FLOOR_Y, z), &vanilla_blocks::PODZOL);
                set(world, BlockPos::new(x, ROOF_Y, z), &vanilla_blocks::STONE);
            }
        }
    }
    world.chunk_map.broadcast_changed_chunks();
    fixture
}

#[test]
fn foxes_run_for_shelter_from_thunder() {
    let fixture = courtyard_den("fox_shelters");
    let world = &fixture.world;
    thunder(world);
    let fox = fox(world, on_floor(4, 4));
    assert!(world.can_see_sky(fox.block_position()));

    assert!(
        tick_until(world, &[shared(&fox)], SHELTER_TICKS, || {
            !world.can_see_sky(fox.block_position())
        }),
        "the fox got under the roof, ending at {}",
        fox.position()
    );
}

#[test]
fn thunder_sends_a_fox_under_the_open_sky_looking_for_shelter_at_once() {
    let fixture = courtyard_den("fox_shelter_check");
    let world = &fixture.world;
    let fox = fox(world, on_floor(4, 4));
    fox.remove_free_will();
    assert!(tick_until(world, &[shared(&fox)], 20, || fox.on_ground()));
    let mut goal = SeekShelterGoal::new(SHELTER_SPEED);
    assert!(
        (0..SHELTER_CHECKS).all(|_| !goal.can_use(fox.as_ref())),
        "a clear night"
    );

    thunder(world);

    assert!(
        goal.can_use(fox.as_ref()),
        "thunder skips the check interval"
    );
}

#[test]
fn a_perching_fox_sits_and_looks_around_a_few_times() {
    let fixture = meadow("fox_perches", &vanilla_biomes::TAIGA);
    let world = &fixture.world;
    let fox = fox(world, on_floor(4, 4));
    let entity = shared(&fox);
    let mut goal = PerchAndSearchGoal::new();

    goal.start(fox.as_ref());
    assert!(fox.is_sitting());
    let mut looked = 0;
    while goal.can_continue_to_use(fox.as_ref()) {
        goal.tick(fox.as_ref(), &entity);
        looked += 1;
        assert!(looked < 1000, "the perch ends");
    }
    goal.stop(fox.as_ref());

    assert!(!fox.is_sitting());
    // Two to four looks of 40 to 50 goal ticks each.
    assert!((80..=200).contains(&looked), "{looked}");
}

#[test]
fn foxes_flee_strangers_but_not_those_they_trust() {
    let fixture = meadow("fox_avoids_players", &vanilla_biomes::TAIGA);
    let world = &fixture.world;
    let player = spawn_player(world, on_floor(0, 0));
    let fox = fox(world, on_floor(3, 0));
    fox.remove_free_will();
    assert!(tick_until(world, &[shared(&fox)], 20, || fox.on_ground()));
    let mut goal = FoxAvoidEntityGoal::players();
    let mut scared = || (0..FLEE_TRIES).any(|_| goal.can_use(fox.as_ref()));

    assert!(scared(), "a stranger");
    player.set_shared_shift_key_down(true);
    assert!(!scared(), "a sneaking stranger");
    player.set_shared_shift_key_down(false);
    player.restore_game_modes(GameType::Creative, None);
    assert!(!scared(), "a creative player");
    player.restore_game_modes(GameType::Survival, None);
    trust(&fox, &player);
    assert!(!scared(), "a trusted player");
}

#[test]
fn foxes_flee_polar_bears() {
    let fixture = meadow("fox_avoids_polar_bears", &vanilla_biomes::TAIGA);
    let world = &fixture.world;
    let bear = Arc::new(PolarBearEntity::new(
        &vanilla_entities::POLAR_BEAR,
        next_entity_id(),
        on_floor(0, 0),
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<PolarBearEntity>::clone(&bear))
        .expect("the bear attaches to the loaded chunk");
    let fox = fox(world, on_floor(3, 0));

    assert!(
        tick_until(world, &[shared(&fox)], FLEE_TICKS, || {
            fox.position().distance(bear.position()) > 8.0
        }),
        "the fox fled the bear, ending at {}",
        fox.position()
    );
}

fn silverfish(world: &Arc<World>, x: i32, z: i32) -> SharedEntity {
    let silverfish = Arc::new(SilverfishEntity::new(
        &vanilla_entities::SILVERFISH,
        next_entity_id(),
        on_floor(x, z),
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<SilverfishEntity>::clone(&silverfish))
        .expect("the silverfish attaches to the loaded chunk");
    silverfish
}

#[test]
fn a_fox_defends_a_trusted_player_from_its_attacker() {
    let fixture = meadow("fox_defends", &vanilla_biomes::TAIGA);
    let world = &fixture.world;
    let player = spawn_player(world, on_floor(0, 0));
    let attacker = silverfish(world, 2, 0);
    let fox = fox(world, on_floor(4, 4));
    trust(&fox, &player);
    let entities = [shared(&fox)];
    for _ in 0..5 {
        tick(world, &entities);
    }
    for _ in 0..5 {
        player.advance_tick_count();
    }
    let player_entity: SharedEntity = Arc::<Player>::clone(&player);
    let Some(attacker_living) = attacker.as_living_entity() else {
        panic!("a silverfish is alive");
    };
    attacker_living.set_last_hurt_mob(Some(&player_entity));
    player.set_last_hurt_by_mob(Some(&attacker));

    assert!(
        tick_until(world, &entities, DEFEND_TICKS, || {
            fox.target()
                .is_some_and(|target| target.uuid() == attacker.uuid())
        }),
        "the fox took on the attacker"
    );
    assert!(fox.is_defending());
    let _ = fox.set_target(None);
    assert!(!fox.is_defending(), "dropping the target ends the defense");
}

#[test]
fn a_fox_does_not_turn_on_an_attacker_it_also_trusts() {
    let fixture = meadow("fox_trusts_both", &vanilla_biomes::TAIGA);
    let world = &fixture.world;
    let player = spawn_player(world, on_floor(0, 0));
    let attacker = silverfish(world, 2, 0);
    let fox = fox(world, on_floor(4, 4));
    trust(&fox, &player);
    fox.add_trusted(attacker.uuid());
    let entities = [shared(&fox)];
    for _ in 0..5 {
        tick(world, &entities);
    }
    for _ in 0..5 {
        player.advance_tick_count();
    }
    let player_entity: SharedEntity = Arc::<Player>::clone(&player);
    if let Some(attacker_living) = attacker.as_living_entity() {
        attacker_living.set_last_hurt_mob(Some(&player_entity));
    }
    player.set_last_hurt_by_mob(Some(&attacker));
    let mut goal = DefendTrustedTargetGoal::new();

    assert!((0..DEFEND_TICKS).all(|_| !goal.can_use(fox.as_ref())));
}

#[test]
fn a_fox_ignores_fights_of_players_it_does_not_trust() {
    let fixture = meadow("fox_does_not_defend", &vanilla_biomes::TAIGA);
    let world = &fixture.world;
    let player = spawn_player(world, on_floor(0, 0));
    let attacker = silverfish(world, 2, 0);
    let fox = fox(world, on_floor(4, 4));
    let entities = [shared(&fox)];
    for _ in 0..5 {
        tick(world, &entities);
    }
    for _ in 0..5 {
        player.advance_tick_count();
    }
    let player_entity: SharedEntity = Arc::<Player>::clone(&player);
    if let Some(attacker_living) = attacker.as_living_entity() {
        attacker_living.set_last_hurt_mob(Some(&player_entity));
    }
    player.set_last_hurt_by_mob(Some(&attacker));

    for _ in 0..DEFEND_TICKS {
        tick(world, &entities);
        assert!(!fox.is_defending());
    }
}

/// A sweet berry bush of `age` at `x`, `z` on the meadow.
fn bush(world: &Arc<World>, x: i32, z: i32, age: u8) -> BlockPos {
    let pos = BlockPos::new(x, FLOOR_Y + 1, z);
    let state = vanilla_blocks::SWEET_BERRY_BUSH
        .default_state()
        .set_value(&BlockStateProperties::AGE_3, age);
    assert!(world.set_block(pos, state, UpdateFlags::UPDATE_ALL));
    pos
}

fn bush_age(world: &World, pos: BlockPos) -> u8 {
    world
        .get_block_state(pos)
        .get_value(&BlockStateProperties::AGE_3)
}

#[test]
fn foxes_pick_ripe_sweet_berries_into_their_mouths() {
    let fixture = meadow("fox_picks_berries", &vanilla_biomes::TAIGA);
    let world = &fixture.world;
    let bush = bush(world, 6, 0, 3);
    let fox = fox(world, on_floor(0, 0));

    assert!(
        tick_until(world, &[shared(&fox)], FORAGE_TICKS, || bush_age(
            world, bush
        ) == 1),
        "the fox picked the bush, ending at {}",
        fox.position()
    );
    assert!(fox.mouth_item().is(&vanilla_items::SWEET_BERRIES));
}

#[test]
fn foxes_leave_berry_bushes_alone_without_mob_griefing() {
    let fixture = meadow("fox_berries_griefing", &vanilla_biomes::TAIGA);
    let world = &fixture.world;
    world.set_game_rule(&MOB_GRIEFING, false);
    let bush = bush(world, 3, 0, 3);
    let fox = fox(world, on_floor(0, 0));

    for _ in 0..FORAGE_TICKS / 2 {
        tick(world, &[shared(&fox)]);
    }

    assert_eq!(bush_age(world, bush), 3);
}

#[test]
fn foxes_pick_glow_berries_from_cave_vines() {
    let fixture = meadow("fox_picks_glow_berries", &vanilla_biomes::TAIGA);
    let world = &fixture.world;
    let vines = BlockPos::new(5, FLOOR_Y + 1, 0);
    set(world, vines.above(), &vanilla_blocks::STONE);
    let berries = vanilla_blocks::CAVE_VINES
        .default_state()
        .set_value(&BlockStateProperties::BERRIES, true);
    assert!(world.set_block(vines, berries, UpdateFlags::UPDATE_ALL));
    let fox = fox(world, on_floor(0, 0));

    assert!(
        tick_until(world, &[shared(&fox)], FORAGE_TICKS, || {
            !world
                .get_block_state(vines)
                .get_value(&BlockStateProperties::BERRIES)
        }),
        "the fox picked the vines, ending at {}",
        fox.position()
    );
}

#[test]
fn foxes_fetch_dropped_items() {
    let fixture = meadow("fox_fetches", &vanilla_biomes::TAIGA);
    let world = &fixture.world;
    // Penned with the item, the fox can't stroll out of its reach.
    pen(
        world,
        BlockPos::new(-1, FLOOR_Y + 1, -2),
        BlockPos::new(8, FLOOR_Y + 1, 2),
    );
    let fox = fox(world, on_floor(0, 0));
    let item = Arc::new(ItemEntity::with_item_and_velocity(
        &vanilla_entities::ITEM,
        next_entity_id(),
        on_floor(6, 0),
        ItemStack::new(&vanilla_items::FEATHER),
        DVec3::ZERO,
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<ItemEntity>::clone(&item))
        .expect("the item attaches to the loaded chunk");
    let entities = [
        shared(&fox),
        Arc::<ItemEntity>::clone(&item) as SharedEntity,
    ];

    assert!(
        tick_until(world, &entities, FORAGE_TICKS, || fox
            .mouth_item()
            .is(&vanilla_items::FEATHER)),
        "the fox fetched the feather, ending at {}",
        fox.position()
    );
}

#[test]
fn a_kit_bred_by_two_players_trusts_both() {
    let fixture = meadow("fox_breeding_trust", &vanilla_biomes::TAIGA);
    let world = &fixture.world;
    let first_player = spawn_player(world, on_floor(-10, -10));
    let second_player = spawn_player(world, on_floor(-10, 10));
    let first = fox(world, on_floor(0, 4));
    let second = fox(world, on_floor(2, 4));
    for (parent, player) in [(&first, &first_player), (&second, &second_player)] {
        trust(parent, &first_player);
        trust(parent, &second_player);
        player.inventory.lock().set_item_in_hand(
            InteractionHand::MainHand,
            ItemStack::new(&vanilla_items::SWEET_BERRIES),
        );
        let _ = parent.mob_interact(player, InteractionHand::MainHand);
        assert!(parent.is_in_love());
    }
    let kits = || {
        world.get_entities_in_aabb_matching(
            &WorldAabb::of_size(on_floor(1, 4), 16.0, 8.0, 16.0),
            |entity| {
                entity.entity_type() == &vanilla_entities::FOX
                    && entity.uuid() != first.uuid()
                    && entity.uuid() != second.uuid()
            },
        )
    };

    assert!(
        tick_until(
            world,
            &[shared(&first), shared(&second)],
            BREEDING_TICKS,
            || { !kits().is_empty() }
        ),
        "the pair breeds"
    );

    let kits = kits();
    let Some(kit) = kits[0].downcast_ref::<FoxEntity>() else {
        panic!("a fox's kit is a fox");
    };
    let mut trusted = kit.trusted();
    trusted.sort();
    let mut expected = vec![first_player.uuid(), second_player.uuid()];
    expected.sort();
    assert_eq!(trusted, expected);
    assert!(AgeableMob::is_baby(kit));
    for parent in [&first, &second] {
        let age = parent.get_age();
        assert!(
            (PARENT_AGE_AFTER_BREEDING - 2..=PARENT_AGE_AFTER_BREEDING).contains(&age),
            "{age}"
        );
        assert!(!parent.is_in_love());
    }
}

#[test]
fn a_defending_fox_does_not_panic() {
    let fixture = meadow("fox_defending_panic", &vanilla_biomes::TAIGA);
    let world = &fixture.world;
    let fox = fox(world, on_floor(0, 0));
    assert!(tick_until(world, &[shared(&fox)], 20, || fox.on_ground()));
    assert!(fox.hurt_server(
        world,
        &DamageSource::environment(&vanilla_damage_types::MOB_ATTACK),
        1.0
    ));
    let mut goal = FoxPanicGoal::new(2.2);
    let mut panics = || (0..10).any(|_| goal.can_use(fox.as_ref()));

    assert!(panics(), "a hurt fox panics");
    fox.set_defending(true);
    assert!(!panics(), "unless it defends someone");
}

#[test]
fn foxes_flee_wild_wolves_but_not_tame_ones() {
    let fixture = meadow("fox_avoids_wolves", &vanilla_biomes::TAIGA);
    let world = &fixture.world;
    let player = spawn_player(world, on_floor(-20, -20));
    let wolf = Arc::new(WolfEntity::new(
        &vanilla_entities::WOLF,
        next_entity_id(),
        on_floor(0, 0),
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<WolfEntity>::clone(&wolf))
        .expect("the wolf attaches to the loaded chunk");
    let fox = fox(world, on_floor(3, 0));
    fox.remove_free_will();
    assert!(tick_until(world, &[shared(&fox)], 20, || fox.on_ground()));
    let mut goal = FoxAvoidEntityGoal::wolves();
    let mut scared = || (0..FLEE_TRIES).any(|_| goal.can_use(fox.as_ref()));

    assert!(scared(), "a wild wolf");
    wolf.tame(&player);
    assert!(!scared(), "a tame wolf");
}
