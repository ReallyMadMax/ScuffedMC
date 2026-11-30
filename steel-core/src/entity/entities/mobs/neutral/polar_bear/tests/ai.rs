//! The polar bear's goals: fighting back, standing to strike, protecting cubs, panicking
//! cubs and grudges.

use std::sync::Arc;

use steel_registry::{vanilla_biomes, vanilla_blocks, vanilla_damage_types};
use steel_utils::BlockPos;

use super::super::goals::PolarBearAttackPlayersGoal;
use super::PolarBearEntity;
use super::{FLOOR_Y, bear, cub, field, on_floor, set, shared, spawn_player, tick, tick_until};
use crate::entity::ai::goal::Goal as _;
use crate::entity::damage::DamageSource;
use crate::entity::{
    Entity, EntityReference, LivingEntity, Mob, NeutralMob, PathfinderMob, SharedEntity,
};
use crate::player::Player;
use crate::world::World;

const FIGHT_TICKS: usize = 600;
const PANIC_TICKS: usize = 40;
/// Vanilla `PolarBearAttackPlayersGoal` checks once in `reducedTickDelay(20)` goal ticks.
const PROTECT_TICKS: usize = 400;
const SETTLE_TICKS: usize = 5;
/// Pens are this tall, too high for a bear to climb.
const PEN_HEIGHT: i32 = 3;

fn attack_by(player: &Arc<Player>) -> DamageSource {
    let attacker: SharedEntity = Arc::<Player>::clone(player);
    DamageSource::environment(&vanilla_damage_types::PLAYER_ATTACK)
        .with_causing_entity(Arc::clone(&attacker))
        .with_direct_entity(attacker)
}

/// Walls in the blocks from `min` to `max` with stone too tall to climb.
fn pen(world: &Arc<World>, min: BlockPos, max: BlockPos) {
    for x in min.x() - 1..=max.x() + 1 {
        for z in min.z() - 1..=max.z() + 1 {
            let inside = (min.x()..=max.x()).contains(&x) && (min.z()..=max.z()).contains(&z);
            if inside {
                continue;
            }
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

/// Ticks `bears` a while first: vanilla's hurt-by goal ignores hurts stamped at tick zero.
fn settle(world: &World, bears: &[SharedEntity]) {
    for _ in 0..SETTLE_TICKS {
        tick(world, bears);
    }
}

fn targets(mob: &dyn Mob, player: &Player) -> bool {
    mob.target()
        .is_some_and(|target| target.uuid() == player.uuid())
}

#[test]
fn an_adult_hurt_by_a_player_rises_up_and_fights_back_without_panicking() {
    let fixture = field("polar_bear_fights_back", &vanilla_biomes::SNOWY_PLAINS);
    let world = &fixture.world;
    let player = spawn_player(world, on_floor(3, 0));
    let bear = bear(world, on_floor(0, 0));
    settle(world, &[shared(&bear)]);
    assert!(bear.hurt_server(world, &attack_by(&player), 1.0));
    let health = player.get_health();
    let mut stood = false;
    let mut panicked = false;

    let struck = tick_until(world, &[shared(&bear)], FIGHT_TICKS, || {
        stood |= bear.is_standing();
        panicked |= bear.is_panicking();
        player.get_health() < health
    });

    assert!(struck, "the bear struck the player");
    assert!(stood, "the bear rose up before striking");
    assert!(!panicked, "adults only panic from the environment");
    assert!(targets(bear.as_ref(), &player));
}

#[test]
fn a_striking_bear_drops_back_down() {
    let fixture = field("polar_bear_stands_down", &vanilla_biomes::SNOWY_PLAINS);
    let world = &fixture.world;
    let player = spawn_player(world, on_floor(2, 0));
    let bear = bear(world, on_floor(0, 0));
    settle(world, &[shared(&bear)]);
    assert!(bear.hurt_server(world, &attack_by(&player), 1.0));
    let health = player.get_health();
    assert!(tick_until(world, &[shared(&bear)], FIGHT_TICKS, || {
        player.get_health() < health
    }));

    assert!(!bear.is_standing(), "the strike ends the stand");
}

#[test]
fn a_burning_adult_panics() {
    let fixture = field("polar_bear_adult_panics", &vanilla_biomes::SNOWY_PLAINS);
    let world = &fixture.world;
    let bear = bear(world, on_floor(0, 0));
    assert!(bear.hurt_server(
        world,
        &DamageSource::environment(&vanilla_damage_types::ON_FIRE),
        1.0
    ));

    assert!(tick_until(world, &[shared(&bear)], PANIC_TICKS, || bear.is_panicking()));
}

#[test]
fn a_cub_panics_when_a_player_hits_it() {
    let fixture = field("polar_bear_cub_panics", &vanilla_biomes::SNOWY_PLAINS);
    let world = &fixture.world;
    let player = spawn_player(world, on_floor(3, 0));
    let cub = cub(world, on_floor(0, 0));
    assert!(cub.hurt_server(world, &attack_by(&player), 1.0));

    assert!(tick_until(world, &[shared(&cub)], PANIC_TICKS, || cub.is_panicking()));
}

#[test]
fn a_hit_cub_calls_the_adults_to_fight_for_it() {
    let fixture = field("polar_bear_cub_alerts", &vanilla_biomes::SNOWY_PLAINS);
    let world = &fixture.world;
    let player = spawn_player(world, on_floor(14, 0));
    let cub = cub(world, on_floor(0, 0));
    let mother = bear(world, on_floor(0, 4));
    let other_cub = cub_beside(world);
    let entities = [shared(&cub), shared(&mother), shared(&other_cub)];
    settle(world, &entities);
    assert!(cub.hurt_server(world, &attack_by(&player), 1.0));

    assert!(
        tick_until(world, &entities, PANIC_TICKS, || targets(
            mother.as_ref(),
            &player
        )),
        "the adult took up the fight"
    );
    assert!(
        !targets(cub.as_ref(), &player),
        "the cub left it to the adult"
    );
    assert!(
        !targets(other_cub.as_ref(), &player),
        "only adults are called"
    );
}

fn cub_beside(world: &Arc<World>) -> Arc<PolarBearEntity> {
    cub(world, on_floor(-3, 0))
}

#[test]
fn adults_attack_players_who_come_near_their_cubs() {
    let fixture = field("polar_bear_protects_cubs", &vanilla_biomes::SNOWY_PLAINS);
    let world = &fixture.world;
    // Penned together, the mother can't stroll off from her cub or the player.
    pen(
        world,
        BlockPos::new(-2, FLOOR_Y + 1, -3),
        BlockPos::new(7, FLOOR_Y + 1, 4),
    );
    let player = spawn_player(world, on_floor(6, 0));
    let mother = bear(world, on_floor(0, 0));
    let cub = cub(world, on_floor(0, 3));
    let entities = [shared(&mother), shared(&cub)];

    assert!(
        tick_until(world, &entities, PROTECT_TICKS, || targets(
            mother.as_ref(),
            &player
        )),
        "the mother turned on the player"
    );
    assert!(!targets(cub.as_ref(), &player), "cubs do not attack");
}

#[test]
fn adults_without_cubs_leave_players_alone() {
    let fixture = field("polar_bear_no_cubs", &vanilla_biomes::SNOWY_PLAINS);
    let world = &fixture.world;
    let player = spawn_player(world, on_floor(6, 0));
    let bear = bear(world, on_floor(0, 0));
    let entities = [shared(&bear)];

    for _ in 0..PROTECT_TICKS {
        tick(world, &entities);
        assert!(!targets(bear.as_ref(), &player));
    }
}

#[test]
fn cub_protection_only_reaches_half_the_follow_range() {
    let fixture = field("polar_bear_cub_range", &vanilla_biomes::SNOWY_PLAINS);
    let world = &fixture.world;
    // The polar bear's follow range is 20; protecting cubs reaches 10.
    let player = spawn_player(world, on_floor(12, 0));
    let mother = bear(world, on_floor(0, 0));
    let _cub = cub(world, on_floor(-2, 0));
    let mut goal = PolarBearAttackPlayersGoal::new();

    assert!((0..PROTECT_TICKS).all(|_| !goal.can_use(mother.as_ref())));
    assert!(player.try_set_position(on_floor(8, 0)).is_ok());
    assert!((0..PROTECT_TICKS).any(|_| goal.can_use(mother.as_ref())));
}

#[test]
fn a_bear_holding_a_grudge_hunts_its_target() {
    let fixture = field("polar_bear_grudge", &vanilla_biomes::SNOWY_PLAINS);
    let world = &fixture.world;
    let player = spawn_player(world, on_floor(6, 0));
    let bear = bear(world, on_floor(0, 0));
    bear.set_persistent_anger_target(Some(EntityReference::from_entity(
        &(Arc::clone(&player) as SharedEntity),
    )));
    bear.start_persistent_anger_timer();

    assert!(tick_until(world, &[shared(&bear)], PROTECT_TICKS, || {
        targets(bear.as_ref(), &player)
    }));
}

#[test]
fn a_bear_hurt_by_a_player_holds_a_grudge_against_it() {
    let fixture = field("polar_bear_records_grudge", &vanilla_biomes::SNOWY_PLAINS);
    let world = &fixture.world;
    let player = spawn_player(world, on_floor(3, 0));
    let bear = bear(world, on_floor(0, 0));
    settle(world, &[shared(&bear)]);
    assert!(bear.hurt_server(world, &attack_by(&player), 1.0));

    assert!(tick_until(world, &[shared(&bear)], PANIC_TICKS, || {
        bear.persistent_anger_target()
            .is_some_and(|target| target.uuid() == player.uuid())
    }));
    assert!(bear.is_angry());
}
