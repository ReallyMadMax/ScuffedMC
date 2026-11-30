//! Axolotls drying out on land and splash potions of water rehydrating them.

use std::sync::Arc;

use glam::DVec3;
use steel_registry::data_components::PotionContents;
use steel_registry::potion::PotionRef;
use steel_registry::{vanilla_entities, vanilla_items, vanilla_potions};
use steel_utils::{BlockPos, Direction};

use super::{IN_WATER, ON_LAND, axolotl, pool, tick};
use crate::entity::entities::{AxolotlEntity, SplashPotionEntity};
use crate::entity::projectile::ThrowableItemProjectile as _;
use crate::entity::{
    Entity, LivingEntity, Mob, Projectile as _, ProjectileHit, SharedEntity, next_entity_id,
};
use crate::world::{ClipHitResult, World};

/// Vanilla `Axolotl.AXOLOTL_TOTAL_AIR_SUPPLY`, in ticks.
const TOTAL_AIR_SUPPLY: i32 = 6000;
/// Vanilla `Axolotl.REHYDRATE_AIR_SUPPLY`, in ticks.
const REHYDRATE_AIR_SUPPLY: i32 = 1800;
/// Vanilla `LivingEntity.shouldTakeDrowningDamage`: dry damage lands at this air.
const DROWNING_AIR: i32 = -20;
/// Vanilla `Axolotl.handleAirSupply`'s dry-out damage.
const DRY_OUT_DAMAGE: f32 = 2.0;

fn splash(world: &Arc<World>, position: DVec3, potion: PotionRef) {
    let thrown = Arc::new(SplashPotionEntity::new(
        &vanilla_entities::SPLASH_POTION,
        next_entity_id(),
        position,
        Arc::downgrade(world),
    ));
    thrown.set_item(PotionContents::create_item_stack(
        &vanilla_items::SPLASH_POTION,
        potion,
    ));
    let hit = ProjectileHit::Block {
        location: position,
        hit: ClipHitResult {
            location: position,
            direction: Direction::Up,
            block_pos: BlockPos::containing(position.x, position.y - 1.0, position.z),
            miss: false,
            inside: false,
            world_border_hit: false,
        },
    };
    Arc::clone(&thrown).on_hit(&hit);
}

#[test]
fn an_axolotl_on_land_dries_out_and_takes_damage_once_its_air_runs_out() {
    let fixture = pool("axolotl_drying_out");
    let world = &fixture.world;
    let beached = axolotl(world, ON_LAND);
    let entity: SharedEntity = Arc::<AxolotlEntity>::clone(&beached);
    assert_eq!(beached.air_supply(), TOTAL_AIR_SUPPLY);

    tick(world, &[&entity]);
    assert_eq!(
        beached.air_supply(),
        TOTAL_AIR_SUPPLY - 1,
        "a tick of air lost"
    );

    beached.set_air_supply(DROWNING_AIR + 1);
    let health = beached.get_health();
    tick(world, &[&entity]);
    assert_eq!(beached.air_supply(), 0);
    assert!((health - beached.get_health() - DRY_OUT_DAMAGE).abs() < f32::EPSILON);
}

#[test]
fn an_axolotl_in_water_breathes_freely() {
    let fixture = pool("axolotl_wet");
    let world = &fixture.world;
    let swimmer = axolotl(world, IN_WATER);
    let entity: SharedEntity = Arc::<AxolotlEntity>::clone(&swimmer);
    swimmer.set_air_supply(10);

    tick(world, &[&entity]);

    assert_eq!(swimmer.air_supply(), TOTAL_AIR_SUPPLY);
}

#[test]
fn an_axolotl_without_ai_does_not_dry_out() {
    let fixture = pool("axolotl_no_ai_air");
    let world = &fixture.world;
    let beached = axolotl(world, ON_LAND);
    let entity: SharedEntity = Arc::<AxolotlEntity>::clone(&beached);
    Mob::set_no_ai(beached.as_ref(), true);

    tick(world, &[&entity]);

    assert_eq!(beached.air_supply(), TOTAL_AIR_SUPPLY);
}

#[test]
fn a_splash_potion_of_water_rehydrates_nearby_axolotls() {
    let fixture = pool("axolotl_rehydrate");
    let world = &fixture.world;
    let near = axolotl(world, ON_LAND);
    let dry = axolotl(world, ON_LAND + DVec3::new(1.0, 0.0, 0.0));
    near.set_air_supply(100);
    dry.set_air_supply(TOTAL_AIR_SUPPLY - 100);

    splash(
        world,
        ON_LAND + DVec3::new(0.5, 0.0, 0.0),
        &vanilla_potions::WATER,
    );

    assert_eq!(near.air_supply(), 100 + REHYDRATE_AIR_SUPPLY);
    assert_eq!(
        dry.air_supply(),
        TOTAL_AIR_SUPPLY,
        "rehydration stops at a full supply"
    );
}

#[test]
fn other_splash_potions_do_not_rehydrate_axolotls() {
    let fixture = pool("axolotl_no_rehydrate");
    let world = &fixture.world;
    let near = axolotl(world, ON_LAND);
    near.set_air_supply(100);

    splash(world, ON_LAND, &vanilla_potions::AWKWARD);

    assert_eq!(near.air_supply(), 100);
}
