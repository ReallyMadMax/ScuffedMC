//! Sitting, standing, cactus, breeding, saving and spawning.

use steel_registry::entity_data::EntityPose;
use steel_registry::item_stack::ItemStack;
use steel_registry::{vanilla_blocks, vanilla_damage_types, vanilla_entities, vanilla_items};
use steel_utils::types::UpdateFlags;
use steel_utils::{BlockPos, WorldAabb};

use super::{
    desert, hold, interact, on_floor, reload, save, shared, spawn_camel, spawn_player, tick,
    tick_until,
};
use crate::entity::damage::DamageSource;
use crate::entity::entities::Camel as _;
use crate::entity::{
    AbstractHorse, AgeableMob, Animal, Entity, EntitySpawnReason, LivingEntity, SpawnPlacements,
};
use crate::test_support::legacy_random;

/// Vanilla `SITDOWN_DURATION_TICKS`.
const SITDOWN_DURATION_TICKS: usize = 40;
/// Vanilla `STANDUP_DURATION_TICKS`.
const STANDUP_DURATION_TICKS: usize = 52;
/// Vanilla `SITTING_HEIGHT_DIFFERENCE`.
const SITTING_HEIGHT_DIFFERENCE: f32 = 1.43;

#[test]
fn a_camel_sits_down_slowly_and_stands_up_slower() {
    let fixture = desert("camel_sit");
    let world = &fixture.world;
    let camel = spawn_camel(world, on_floor(0, 0));
    camel.stand_up_instantly();
    assert!(!camel.is_camel_sitting() && !camel.refuse_to_move());

    camel.sit_down();
    assert!(camel.is_camel_sitting());
    assert_eq!(camel.pose(), EntityPose::Sitting);
    assert!(camel.is_in_pose_transition() && camel.refuse_to_move());
    let standing_height = vanilla_entities::CAMEL.dimensions.height;
    assert!(
        (camel.base().dimensions().height - (standing_height - SITTING_HEIGHT_DIFFERENCE)).abs()
            < 1e-5,
        "a sitting camel is lower"
    );
    for _ in 0..SITDOWN_DURATION_TICKS {
        tick(world, &[]);
    }
    assert!(
        !camel.is_in_pose_transition(),
        "sitting down takes two seconds"
    );

    camel.stand_up();
    assert!(!camel.is_camel_sitting());
    assert_eq!(camel.pose(), EntityPose::Standing);
    for _ in 0..STANDUP_DURATION_TICKS - 1 {
        tick(world, &[]);
    }
    assert!(camel.is_in_pose_transition(), "standing up takes longer");
    tick(world, &[]);
    assert!(!camel.is_in_pose_transition());
}

#[test]
fn hurt_or_wet_camels_stand_up_at_once() {
    let fixture = desert("camel_stand_instantly");
    let world = &fixture.world;
    let camel = spawn_camel(world, on_floor(0, 0));
    camel.sit_down();
    camel.living_base().set_invulnerable_time(0);

    assert!(camel.hurt_server(
        world,
        &DamageSource::environment(&vanilla_damage_types::GENERIC),
        1.0
    ));

    assert!(!camel.is_camel_sitting());
    assert!(
        !camel.is_in_pose_transition(),
        "no slow stand-up after a hit"
    );
}

#[test]
fn idle_camels_sometimes_sit_down_on_their_own() {
    let fixture = desert("camel_random_sitting");
    let world = &fixture.world;
    let camel = spawn_camel(world, on_floor(0, 0));
    camel.stand_up_instantly();

    assert!(
        tick_until(world, &[shared(&camel)], 40_000, || camel
            .is_camel_sitting()),
        "a camel takes a seat now and then"
    );
}

#[test]
fn cactus_heals_breeds_and_grows_camels() {
    let fixture = desert("camel_cactus");
    let world = &fixture.world;
    let camel = spawn_camel(world, on_floor(0, 0));
    let calf = spawn_camel(world, on_floor(6, 0));
    let player = spawn_player(world, "Keeper", on_floor(0, 3));
    camel.set_health(10.0);
    calf.set_age(-24_000);
    hold(&player, ItemStack::with_count(&vanilla_items::CACTUS, 3));

    assert!(interact(&player, camel.as_ref()).consumes_action());
    assert_eq!(camel.get_health(), 12.0);
    assert!(
        camel.is_in_love(),
        "camels are always tamed, so cactus breeds them"
    );

    interact(&player, calf.as_ref());
    assert_eq!(
        calf.get_age(),
        -24_000 + 10 * 20,
        "a calf grows ten seconds a cactus"
    );
}

#[test]
fn camels_in_love_have_a_calf() {
    let fixture = desert("camel_breed");
    let world = &fixture.world;
    let mother = spawn_camel(world, on_floor(0, 0));
    let father = spawn_camel(world, on_floor(4, 0));
    for camel in [&mother, &father] {
        camel.stand_up_instantly();
        camel.set_age(0);
        camel.set_in_love_time(600);
    }

    let calves = || {
        world.get_entities_in_aabb_matching(
            &WorldAabb::new(-16.0, 60.0, -16.0, 32.0, 80.0, 32.0),
            |entity| {
                entity.entity_type() == &vanilla_entities::CAMEL
                    && entity.as_ageable_mob().is_some_and(AgeableMob::is_baby)
            },
        )
    };
    assert!(tick_until(
        world,
        &[shared(&mother), shared(&father)],
        3000,
        || !calves().is_empty()
    ));
    assert!(mother.can_parent() || mother.get_age() > 0);
}

#[test]
fn a_sitting_camel_saves_as_sitting() {
    let fixture = desert("camel_save");
    let world = &fixture.world;
    let camel = spawn_camel(world, on_floor(0, 0));
    tick(world, &[]);
    camel.sit_down();

    let nbt = save(camel.as_ref());
    assert!(
        nbt.long("LastPoseTick").is_some_and(|tick| tick < 0),
        "sitting saves negative"
    );
    let loaded = reload(world, &nbt);

    assert!(loaded.is_camel_sitting());
    assert_eq!(loaded.pose(), EntityPose::Sitting);
}

#[test]
fn camels_spawn_on_lit_sand_only() {
    let fixture = desert("camel_spawn_rule");
    let world = &fixture.world;
    let spawns_at = |pos| {
        SpawnPlacements::check_spawn_rules(
            &vanilla_entities::CAMEL,
            world,
            EntitySpawnReason::Natural,
            pos,
            &mut legacy_random(1),
        )
    };
    let sand = BlockPos::new(0, 64, 0);
    assert!(spawns_at(sand));
    assert!(world.set_block(
        sand.below(),
        vanilla_blocks::GRASS_BLOCK.default_state(),
        UpdateFlags::UPDATE_CLIENTS
    ));
    assert!(!spawns_at(sand), "camels need sand below");
}
