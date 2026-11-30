//! Ocelot trust, saving, food, sounds, despawning and spawn rules.

use std::sync::Weak;

use glam::DVec3;
use simdnbt::owned::NbtCompound;
use steel_registry::item_stack::ItemStack;
use steel_registry::{
    sound_events, vanilla_biomes, vanilla_blocks, vanilla_damage_types, vanilla_entities,
    vanilla_items,
};
use steel_utils::BlockPos;
use steel_utils::random::{Random as _, RandomSource};

use super::{FLOOR_Y, load, meadow, ocelot, on_floor, save_and_load, set};
use crate::entity::damage::DamageSource;
use crate::entity::entities::OcelotEntity;
use crate::entity::{
    AgeableMob, Animal, Entity, EntitySpawnReason, LivingEntity, Mob, RemovalReason,
};
use crate::test_support::legacy_random_where;
use crate::world::LevelReader as _;

/// Vanilla `Ocelot.removeWhenFarAway`: an untrusting ocelot older than this many ticks may
/// despawn.
const DESPAWN_AGE: i32 = 2400;
/// Vanilla `Ocelot.getAmbientSoundInterval`.
const AMBIENT_SOUND_INTERVAL: i32 = 900;
/// Vanilla `BABY_DIMENSIONS`.
const BABY_WIDTH: f32 = 0.3;
const BABY_HEIGHT: f32 = 0.35;
const BABY_EYE_HEIGHT: f32 = 0.34375;

fn detached() -> OcelotEntity {
    super::init();
    OcelotEntity::new(&vanilla_entities::OCELOT, 1, DVec3::ZERO, Weak::new())
}

#[test]
fn trust_round_trips_through_nbt() {
    let saved = detached();
    saved.set_trusting(true);
    let loaded = detached();

    let nbt = save_and_load(&saved, &loaded);

    assert_eq!(nbt.byte("Trusting"), Some(1));
    assert!(loaded.is_trusting());
    load(&loaded, &NbtCompound::new());
    assert!(!loaded.is_trusting(), "a missing tag means no trust");
}

#[test]
fn trust_removes_and_restores_the_fear_of_players() {
    let ocelot = detached();
    let goals = || {
        ocelot
            .mob_base()
            .goal_selector()
            .lock()
            .available_goal_count()
    };
    let wary = goals();

    ocelot.set_trusting(true);
    assert_eq!(goals(), wary - 1, "a trusting ocelot drops its avoid goal");
    ocelot.set_trusting(true);
    assert_eq!(goals(), wary - 1);
    ocelot.set_trusting(false);
    assert_eq!(goals(), wary);
}

#[test]
fn ocelots_eat_raw_cod_and_salmon() {
    let ocelot = detached();
    for item in [&vanilla_items::COD, &vanilla_items::SALMON] {
        assert!(ocelot.is_food(&ItemStack::new(item)), "{}", item.key);
    }
    assert!(!ocelot.is_food(&ItemStack::new(&vanilla_items::COOKED_COD)));
}

#[test]
fn ocelots_purr_hurt_and_die_with_their_own_sounds_seldom() {
    let ocelot = detached();
    let source = DamageSource::environment(&vanilla_damage_types::GENERIC);

    assert_eq!(
        ocelot.ambient_sound(),
        Some(&sound_events::ENTITY_OCELOT_AMBIENT)
    );
    assert_eq!(ocelot.ambient_sound_interval(), AMBIENT_SOUND_INTERVAL);
    assert_eq!(
        ocelot.hurt_sound(&source),
        Some(&sound_events::ENTITY_OCELOT_HURT)
    );
    assert_eq!(
        ocelot.death_sound(),
        Some(&sound_events::ENTITY_OCELOT_DEATH)
    );
}

#[test]
fn only_old_untrusting_ocelots_despawn() {
    let ocelot = detached();
    assert!(!ocelot.remove_when_far_away(f64::MAX), "a young ocelot");
    for _ in 0..=DESPAWN_AGE {
        ocelot.advance_tick_count();
    }
    assert!(ocelot.remove_when_far_away(f64::MAX), "an old ocelot");
    ocelot.set_trusting(true);
    assert!(!ocelot.remove_when_far_away(f64::MAX), "a trusting ocelot");
}

#[test]
fn a_baby_ocelot_is_small() {
    let ocelot = detached();
    ocelot.set_baby(true);
    ocelot.refresh_dimensions();

    let dimensions = ocelot.base().dimensions();
    assert_eq!(dimensions.width, BABY_WIDTH);
    assert_eq!(dimensions.height, BABY_HEIGHT);
    assert_eq!(dimensions.eye_height, BABY_EYE_HEIGHT);
}

#[test]
fn two_in_three_ocelot_spawn_attempts_pass_the_spawn_rule() {
    let fixture = meadow("ocelot_spawn_rule", &vanilla_biomes::JUNGLE);
    let world = &fixture.world;
    let check = |random: &mut RandomSource| {
        (OcelotEntity::SPAWN_RULE)(
            &vanilla_entities::OCELOT,
            world,
            EntitySpawnReason::Natural,
            BlockPos::new(0, FLOOR_Y + 1, 0),
            random,
        )
    };

    assert!(!check(&mut legacy_random_where(|random| {
        random.next_i32_bounded(3) == 0
    })));
    for roll in [1, 2] {
        assert!(check(&mut legacy_random_where(|random| {
            random.next_i32_bounded(3) == roll
        })));
    }
}

#[test]
fn ocelots_spawn_on_grass_and_leaves_at_or_above_sea_level() {
    let fixture = meadow("ocelot_spawn_obstruction", &vanilla_biomes::JUNGLE);
    let world = &fixture.world;
    set(
        world,
        BlockPos::new(2, FLOOR_Y, 0),
        &vanilla_blocks::JUNGLE_LEAVES,
    );
    set(world, BlockPos::new(4, FLOOR_Y, 0), &vanilla_blocks::STONE);
    let placed = |x: i32, y: i32| {
        let ocelot = ocelot(world, DVec3::new(f64::from(x) + 0.5, f64::from(y), 0.5));
        let fits = ocelot.check_spawn_obstruction(world);
        ocelot.set_removed(RemovalReason::Discarded);
        fits
    };

    assert!(placed(0, FLOOR_Y + 1), "grass");
    assert!(placed(2, FLOOR_Y + 1), "leaves");
    assert!(!placed(4, FLOOR_Y + 1), "stone");
    set(
        world,
        BlockPos::new(6, FLOOR_Y - 2, 0),
        &vanilla_blocks::GRASS_BLOCK,
    );
    set(world, BlockPos::new(6, FLOOR_Y, 0), &vanilla_blocks::AIR);
    assert!(
        world.sea_level() > FLOOR_Y - 1,
        "the hollow sits below sea level"
    );
    assert!(!placed(6, FLOOR_Y - 1), "grass below sea level");
}

#[test]
fn every_ocelot_after_the_first_in_a_spawn_group_is_a_kitten() {
    let fixture = meadow("ocelot_spawn_group", &vanilla_biomes::JUNGLE);
    let world = &fixture.world;
    let first = ocelot(world, on_floor(0, 0));
    let second = ocelot(world, on_floor(2, 0));
    let difficulty = world.get_current_difficulty_at(first.block_position());

    let group = Mob::finalize_spawn(
        first.as_ref(),
        world,
        difficulty,
        EntitySpawnReason::Natural,
        None,
    );
    let _ = Mob::finalize_spawn(
        second.as_ref(),
        world,
        difficulty,
        EntitySpawnReason::Natural,
        group,
    );

    assert!(!AgeableMob::is_baby(first.as_ref()));
    assert!(AgeableMob::is_baby(second.as_ref()));
}
