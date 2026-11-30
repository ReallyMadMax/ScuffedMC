//! Dolphins breathe air, dry out on land and hop about there.

use steel_registry::vanilla_fluid_tags::FluidTag;

use super::{IN_WATER, ON_LAND, dolphin, pool, tick};
use crate::entity::ai::goal::{DolphinJumpGoal, Goal as _, TryFindLiquidGoal};
use crate::entity::{Entity, LivingEntity, Mob};

/// Vanilla `Dolphin.TOTAL_AIR_SUPPLY`.
const TOTAL_AIR_SUPPLY: i32 = 4800;
/// Vanilla `Dolphin.TOTAL_MOISTNESS_LEVEL`.
const TOTAL_MOISTNESS_LEVEL: i32 = 2400;
/// Air a dolphin has once it drowns.
const DROWNING_AIR: i32 = -19;

#[test]
fn a_dolphin_underwater_runs_out_of_air_and_drowns() {
    let fixture = pool("dolphin_holds_breath");
    let world = &fixture.world;
    let dolphin = dolphin(world, IN_WATER);
    dolphin.set_moistness_level(1);
    assert_eq!(dolphin.air_supply(), TOTAL_AIR_SUPPLY);
    assert_eq!(dolphin.max_air_supply(), TOTAL_AIR_SUPPLY);

    tick(world, &dolphin);
    assert_eq!(
        dolphin.air_supply(),
        TOTAL_AIR_SUPPLY - 1,
        "dolphins hold their breath"
    );

    dolphin.set_air_supply(DROWNING_AIR);
    let health = dolphin.get_health();
    tick(world, &dolphin);
    assert!(
        dolphin.get_health() < health,
        "out of air underwater, it drowns"
    );
    assert_eq!(
        dolphin.moistness_level(),
        TOTAL_MOISTNESS_LEVEL,
        "water wets it through"
    );
}

#[test]
fn a_dolphin_out_of_water_refills_its_air_at_once_but_dries_out() {
    let fixture = pool("dolphin_dries_out");
    let world = &fixture.world;
    let dolphin = dolphin(world, ON_LAND);
    dolphin.set_air_supply(1);

    tick(world, &dolphin);
    assert_eq!(
        dolphin.air_supply(),
        TOTAL_AIR_SUPPLY,
        "one breath fills its lungs"
    );
    assert_eq!(dolphin.moistness_level(), TOTAL_MOISTNESS_LEVEL - 1);

    dolphin.set_moistness_level(1);
    let health = dolphin.get_health();
    tick(world, &dolphin);
    assert_eq!(dolphin.moistness_level(), 0);
    assert!(dolphin.get_health() < health, "a dry dolphin takes damage");
}

#[test]
fn a_dolphin_on_dry_ground_flops_about() {
    let fixture = pool("dolphin_flops");
    let world = &fixture.world;
    let dolphin = dolphin(world, ON_LAND);

    // Out of water nothing but the flop can push the dolphin up: it lands, then kicks off
    // at the end of the same tick.
    let mut flopped = false;
    for _ in 0..20 {
        tick(world, &dolphin);
        if dolphin.velocity().y > 0.0 {
            flopped = true;
            break;
        }
    }
    assert!(flopped, "a grounded dolphin kicks itself up");
    assert!(!dolphin.on_ground());
}

#[test]
fn a_dolphin_without_ai_keeps_its_air() {
    let fixture = pool("dolphin_no_ai");
    let world = &fixture.world;
    let dolphin = dolphin(world, IN_WATER);
    dolphin.set_no_ai(true);
    dolphin.set_air_supply(10);

    tick(world, &dolphin);

    assert_eq!(dolphin.air_supply(), TOTAL_AIR_SUPPLY);
}

#[test]
fn a_stranded_dolphin_heads_for_water_but_not_from_it() {
    let fixture = pool("dolphin_finds_water");
    let world = &fixture.world;
    let stranded = dolphin(world, ON_LAND);
    stranded.set_on_ground(true);
    let swimming = dolphin(world, IN_WATER);
    swimming.set_on_ground(true);
    let mut goal = TryFindLiquidGoal::new(FluidTag::DOLPHIN_TRIES_TO_FIND);

    assert!(goal.can_use(stranded.as_ref()));
    assert!(
        !goal.can_use(swimming.as_ref()),
        "dolphins in water stay put"
    );
}

#[test]
fn a_leaping_dolphin_shoots_up_out_of_the_water() {
    let fixture = pool("dolphin_jumps");
    let world = &fixture.world;
    let dolphin = dolphin(world, IN_WATER);
    let before = dolphin.velocity();

    DolphinJumpGoal::new(10).start(dolphin.as_ref());

    // Vanilla `DolphinJumpGoal.start`: up 0.7, and 0.6 along the facing.
    assert!((dolphin.velocity().y - before.y - 0.7).abs() < 1e-9);
    let horizontal = dolphin.velocity() - before;
    assert!((horizontal.x.abs() + horizontal.z.abs() - 0.6).abs() < 1e-9);
}
