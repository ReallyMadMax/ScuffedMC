//! The goat's brain: ramming mobs and horn-snapping blocks, long jumps, temptation,
//! breeding and panic.

use std::sync::Arc;

use glam::DVec3;
use steel_registry::entity_data::EntityPose;
use steel_registry::item_stack::ItemStack;
use steel_registry::{
    vanilla_attributes, vanilla_blocks, vanilla_damage_types, vanilla_enchantments,
    vanilla_entities, vanilla_items,
};
use steel_utils::types::InteractionHand;
use steel_utils::{BlockPos, WorldAabb};

use super::super::ai::GoatAi;
use super::{
    FLOOR_Y, field, hold, items_near, on_floor, set, spawn_goat, spawn_player, tick, tick_until,
};
use crate::behavior::InteractionResult;
use crate::entity::ai::brain::Activity;
use crate::entity::ai::brain::memory::{self, PlayerHandle};
use crate::entity::damage::DamageSource;
use crate::entity::entities::{GoatEntity, ItemEntity, PigEntity};
use crate::entity::{
    AgeableMob, Animal, Entity, LivingEntity, Mob, PathfinderMob, RemovalReason, SharedEntity,
    next_entity_id,
};
use crate::inventory::equipment::{EntityEquipment as _, EquipmentSlot};
use crate::player::Player;
use crate::test_support::legacy_random;
use crate::world::World;

/// Within this many ticks a goat notices a target, lines up and rams it.
const RAM_TICKS: usize = 600;
/// Long enough for a failed attempt's cooldown to run out and the goat to try again.
const LONG_JUMP_TICKS: usize = 3000;
const TEMPT_TICKS: usize = 200;
const BREEDING_TICKS: usize = 600;
/// Within this many ticks a goat hit by a player starts panicking.
const PANIC_TICKS: usize = 40;
/// A fresh goat lands and its sensors fill within this many ticks.
const SETTLING_TICKS: usize = 40;
/// Long enough that the cooldown never runs out during a test.
const LASTING_COOLDOWN: i32 = 100_000;
/// Vanilla `TIME_BETWEEN_RAMS` and `TIME_BETWEEN_RAMS_SCREAMER`, in ticks.
const MIN_RAM_COOLDOWN: i32 = 600;
const MAX_RAM_COOLDOWN: i32 = 6000;
const MIN_SCREAMER_RAM_COOLDOWN: i32 = 100;
const MAX_SCREAMER_RAM_COOLDOWN: i32 = 300;
/// Vanilla `TIME_BETWEEN_LONG_JUMPS`, in ticks.
const MIN_LONG_JUMP_COOLDOWN: i32 = 600;
const MAX_LONG_JUMP_COOLDOWN: i32 = 1200;
/// Vanilla `Attributes.ATTACK_DAMAGE` of an adult goat.
const RAM_DAMAGE: f32 = 2.0;
/// A ram at full speed knocks its target this fast or faster, in blocks per tick.
const MIN_RAM_KNOCKBACK_SPEED: f64 = 1.0;
const STACK_SIZE: i32 = 64;
/// Longer than a sensor's scan interval.
const SENSOR_TICKS: usize = 40;
/// A goat this slow, in blocks per tick, charges at half the default speed.
const SLOW_GOAT_SPEED: f64 = 0.1;
/// The slow goat's ram knocks back at most this fraction of the default one.
const SLOW_RAM_KNOCKBACK_RATIO: f64 = 0.75;
/// Thorns at this level answers every hit.
const ALWAYS_THORNS_LEVEL: u32 = 7;
/// The pit test's pit covers these blocks on both horizontal axes, inside a stone rim
/// this wide and this deep.
const PIT_MIN: i32 = 4;
const PIT_MAX: i32 = 6;
const PIT_RIM: i32 = 5;
const PIT_DEPTH: i32 = 4;
/// Leaps out of the pit miss now and then, each costing up to a minute's cooldown, so
/// the pit test allows several.
const PIT_JUMP_TICKS: usize = 8000;
/// The pen's walls rise this far above the floor, too high to walk over.
const PEN_HEIGHT: i32 = 3;

fn pig(world: &Arc<World>, position: DVec3) -> Arc<PigEntity> {
    let pig = Arc::new(PigEntity::new(
        &vanilla_entities::PIG,
        next_entity_id(),
        position,
        Arc::downgrade(world),
    ));
    pig.set_on_ground(true);
    world
        .try_add_entity(Arc::<PigEntity>::clone(&pig))
        .expect("the pig attaches to the loaded chunk");
    pig
}

/// Keeps the goat from long-jumping, so it only rams or idles.
fn grounded(goat: &GoatEntity) {
    goat.living_base()
        .brain()
        .set_memory(&memory::LONG_JUMP_COOLDOWN_TICKS, LASTING_COOLDOWN);
}

/// Lets a fresh goat land and notice what is around, then readies it to ram with no
/// walk under way.
///
/// A stroll still under way would outlast the ram's preparation: vanilla
/// `PrepareRamNearestTarget` probes paths to its start spots, which makes that spot the
/// navigation's target, so the walk sink's repath hands back the stroll's path.
fn settle_then_ready_to_ram(world: &World, goat: &Arc<GoatEntity>) {
    grounded(goat);
    let brain = goat.living_base().brain();
    brain.set_memory(&memory::RAM_COOLDOWN_TICKS, LASTING_COOLDOWN);
    for _ in 0..SETTLING_TICKS {
        tick(world, &[goat]);
    }
    goat.mob_base().navigation().lock().stop();
    brain.erase_memory(&memory::WALK_TARGET);
    brain.erase_memory(&memory::RAM_COOLDOWN_TICKS);
    brain.set_active_activity_if_possible(Activity::RAM);
}

/// Gives the goat the cooldowns a natural spawn starts with, so it idles.
fn settled(goat: &GoatEntity) {
    goat.finalize_goat_spawn(&mut legacy_random(0));
}

fn ram_cooldown(goat: &GoatEntity) -> Option<i32> {
    goat.living_base()
        .brain()
        .get_memory(&memory::RAM_COOLDOWN_TICKS)
}

/// Has a goat ram a pig and returns how fast the pig is knocked back horizontally.
fn rams_the_pig(screaming: bool, movement_speed: Option<f64>, key: &'static str) -> f64 {
    let fixture = field(key);
    let world = &fixture.world;
    let goat = spawn_goat(world, on_floor(4.5, 4.5));
    goat.set_screaming_goat(screaming);
    if let Some(speed) = movement_speed {
        goat.attributes()
            .lock()
            .set_base_value(vanilla_attributes::MOVEMENT_SPEED, speed);
    }
    let target = pig(world, on_floor(4.5, 12.5));
    settle_then_ready_to_ram(world, &goat);
    let health = target.get_health();
    let brain = goat.living_base().brain();

    assert!(
        tick_until(world, &[&goat], RAM_TICKS, || brain
            .has_memory_value(&memory::RAM_TARGET)),
        "the goat lines up a ram"
    );
    let ram_start = goat.position();
    assert!(
        tick_until(world, &[&goat], RAM_TICKS, || target.get_health() < health),
        "the goat rams the pig"
    );

    assert!((health - target.get_health() - RAM_DAMAGE).abs() < f32::EPSILON);
    let away = target.position() - ram_start;
    let knockback = target.velocity();
    let horizontal = DVec3::new(knockback.x, 0.0, knockback.z);
    assert!(
        horizontal.length() > MIN_RAM_KNOCKBACK_SPEED,
        "knocked back at {knockback}"
    );
    assert!(horizontal.dot(away) > 0.0, "knocked away from the goat");
    let (min, max) = if screaming {
        (MIN_SCREAMER_RAM_COOLDOWN, MAX_SCREAMER_RAM_COOLDOWN)
    } else {
        (MIN_RAM_COOLDOWN, MAX_RAM_COOLDOWN)
    };
    let cooldown = ram_cooldown(&goat).expect("a ram cooldown");
    assert!((min..=max).contains(&cooldown), "cooldown {cooldown}");
    assert!(
        !goat
            .living_base()
            .brain()
            .has_memory_value(&memory::RAM_TARGET)
    );
    horizontal.length()
}

#[test]
fn a_goat_lines_up_and_rams_a_mob_knocking_it_back() {
    let knockback = rams_the_pig(false, None, "goat_rams");
    assert!(
        knockback > MIN_RAM_KNOCKBACK_SPEED,
        "knocked back at {knockback}"
    );
}

#[test]
fn a_screaming_goat_rams_and_is_ready_to_ram_again_sooner() {
    rams_the_pig(true, None, "goat_rams_screaming");
}

#[test]
fn a_slower_goat_rams_softer() {
    let fast = rams_the_pig(false, None, "goat_rams_fast");
    let slow = rams_the_pig(false, Some(SLOW_GOAT_SPEED), "goat_rams_slow");
    assert!(
        slow < fast * SLOW_RAM_KNOCKBACK_RATIO,
        "slow {slow} against fast {fast}"
    );
}

#[test]
fn ramming_a_thorny_player_hurts_the_goat() {
    let fixture = field("goat_rams_thorns");
    let world = &fixture.world;
    let goat = spawn_goat(world, on_floor(4.5, 4.5));
    let player = spawn_player(world, "Thorny", on_floor(4.5, 12.5));
    let mut chestplate = ItemStack::new(&vanilla_items::DIAMOND_CHESTPLATE);
    // Vanilla's 15% chance per level makes this level of Thorns answer every hit.
    chestplate.set_enchantments(
        &[(
            vanilla_enchantments::THORNS.key.clone(),
            ALWAYS_THORNS_LEVEL,
        )],
        false,
    );
    let _ = player
        .inventory
        .lock()
        .set(EquipmentSlot::Chest, chestplate);
    LivingEntity::detect_equipment_updates(player.as_ref());
    settle_then_ready_to_ram(world, &goat);
    let player_health = player.get_health();

    assert!(
        tick_until(world, &[&goat], RAM_TICKS, || player.get_health()
            < player_health),
        "the goat rams the player"
    );

    assert!(
        goat.get_health() < goat.get_max_health(),
        "the thorns prick the goat"
    );
}

#[test]
fn a_target_that_moves_away_is_lined_up_again() {
    let fixture = field("goat_rams_moved_target");
    let world = &fixture.world;
    let goat = spawn_goat(world, on_floor(4.5, 4.5));
    let target = pig(world, on_floor(4.5, 12.5));
    settle_then_ready_to_ram(world, &goat);
    let brain = goat.living_base().brain();
    assert!(
        tick_until(world, &[&goat], RAM_TICKS, || brain
            .has_memory_value(&memory::WALK_TARGET)),
        "the goat heads for a spot to ram from"
    );

    // The pig steps aside while the goat lines up.
    let moved = on_floor(12.5, 4.5);
    assert!(target.try_set_position(moved).is_ok());
    assert!(
        tick_until(world, &[&goat], RAM_TICKS, || brain
            .has_memory_value(&memory::RAM_TARGET)),
        "the goat lines up a ram"
    );

    let ram_target = brain.get_memory(&memory::RAM_TARGET).expect("a ram target");
    assert!(
        ram_target.distance(moved) <= 1.0,
        "aimed at {ram_target}, the pig is at {moved}"
    );
}

#[test]
fn a_target_that_is_gone_ends_the_preparation() {
    let fixture = field("goat_rams_gone_target");
    let world = &fixture.world;
    let goat = spawn_goat(world, on_floor(4.5, 4.5));
    let target = pig(world, on_floor(4.5, 12.5));
    settle_then_ready_to_ram(world, &goat);
    let brain = goat.living_base().brain();
    assert!(
        tick_until(world, &[&goat], RAM_TICKS, || brain
            .has_memory_value(&memory::WALK_TARGET)),
        "the goat heads for a spot to ram from"
    );

    target.set_removed(RemovalReason::Discarded);
    assert!(
        tick_until(world, &[&goat], RAM_TICKS, || ram_cooldown(&goat).is_some()),
        "the preparation ends"
    );

    assert_eq!(ram_cooldown(&goat), Some(MIN_RAM_COOLDOWN));
    assert!(!brain.has_memory_value(&memory::RAM_TARGET));
}

#[test]
fn a_tempted_goat_free_to_long_jump_keeps_jumping_rather_than_idling() {
    let fixture = field("goat_activity_needs_both_cooldowns");
    let world = &fixture.world;
    let goat = spawn_goat(world, on_floor(4.5, 4.5));
    let player = spawn_player(world, "Tempter", on_floor(8.5, 4.5));
    let brain = goat.living_base().brain();
    brain.set_memory(&memory::RAM_COOLDOWN_TICKS, LASTING_COOLDOWN);
    GoatAi::update_activity(&goat);
    assert!(brain.is_active(Activity::LONG_JUMP));

    brain.set_memory(
        &memory::TEMPTING_PLAYER,
        PlayerHandle::new(Arc::clone(&player)),
    );
    GoatAi::update_activity(&goat);
    assert!(
        brain.is_active(Activity::LONG_JUMP),
        "idling needs both cooldowns, so no activity fits"
    );

    brain.set_memory(&memory::LONG_JUMP_COOLDOWN_TICKS, LASTING_COOLDOWN);
    GoatAi::update_activity(&goat);
    assert!(brain.is_active(Activity::IDLE));
}

#[test]
fn goats_leap_up_out_of_deep_pits() {
    let fixture = field("goat_long_jump_up");
    let world = &fixture.world;
    // Stone four high all around a three by three pit.
    for x in PIT_MIN - PIT_RIM..=PIT_MAX + PIT_RIM {
        for z in PIT_MIN - PIT_RIM..=PIT_MAX + PIT_RIM {
            if (PIT_MIN..=PIT_MAX).contains(&x) && (PIT_MIN..=PIT_MAX).contains(&z) {
                continue;
            }
            for y in FLOOR_Y + 1..=FLOOR_Y + PIT_DEPTH {
                set(world, BlockPos::new(x, y, z), &vanilla_blocks::STONE);
            }
        }
    }
    let goat = spawn_goat(world, on_floor(5.5, 5.5));
    goat.living_base()
        .brain()
        .set_memory(&memory::RAM_COOLDOWN_TICKS, LASTING_COOLDOWN);

    // A steep leap aimed at the near rim can still be rising as it passes the rim and
    // land beyond it, as vanilla's `LongJumpUtil` only checks the arc up to its target.
    let in_pit = || {
        let pos = goat.block_position();
        (PIT_MIN..=PIT_MAX).contains(&pos.x())
            && (PIT_MIN..=PIT_MAX).contains(&pos.z())
            && pos.y() <= FLOOR_Y + PIT_DEPTH
    };
    assert!(
        tick_until(world, &[&goat], PIT_JUMP_TICKS, || goat.on_ground()
            && !in_pit()),
        "the goat leaps out of the pit"
    );
}

#[test]
fn goats_do_not_ram_goats() {
    let fixture = field("goat_rams_no_goats");
    let world = &fixture.world;
    let goat = spawn_goat(world, on_floor(4.5, 4.5));
    grounded(&goat);
    let other = spawn_goat(world, on_floor(4.5, 12.5));
    grounded(&other);
    other
        .living_base()
        .brain()
        .set_memory(&memory::RAM_COOLDOWN_TICKS, LASTING_COOLDOWN);
    let health = other.get_health();

    assert!(
        tick_until(world, &[&goat], RAM_TICKS, || ram_cooldown(&goat).is_some()),
        "finding nothing to ram, the goat cools down"
    );
    assert_eq!(ram_cooldown(&goat), Some(MIN_RAM_COOLDOWN));
    assert!((other.get_health() - health).abs() < f32::EPSILON);
}

#[test]
fn a_goat_with_nothing_to_ram_waits_the_shortest_cooldown() {
    for (screaming, cooldown) in [(false, MIN_RAM_COOLDOWN), (true, MIN_SCREAMER_RAM_COOLDOWN)] {
        let fixture = field(if screaming {
            "goat_rams_nothing_screaming"
        } else {
            "goat_rams_nothing"
        });
        let world = &fixture.world;
        let goat = spawn_goat(world, on_floor(4.5, 4.5));
        goat.set_screaming_goat(screaming);
        grounded(&goat);
        tick(world, &[&goat]);
        assert!(goat.living_base().brain().is_active(Activity::RAM));

        assert!(tick_until(world, &[&goat], RAM_TICKS, || ram_cooldown(
            &goat
        )
        .is_some()));
        assert_eq!(ram_cooldown(&goat), Some(cooldown));
        tick(world, &[&goat]);
        assert!(!goat.living_base().brain().is_active(Activity::RAM));
    }
}

#[test]
fn a_goat_charging_into_stone_snaps_off_a_horn() {
    let fixture = field("goat_rams_stone");
    let world = &fixture.world;
    // Stone behind and beside the pig leaves only a ram from the north, which the stone
    // behind stops once the pig has gone.
    // The stone is one high, so only the block at the goat's feet stops it.
    for (x, z) in [(4, 13), (3, 12), (5, 12)] {
        set(
            world,
            BlockPos::new(x, FLOOR_Y + 1, z),
            &vanilla_blocks::STONE,
        );
    }
    let goat = spawn_goat(world, on_floor(4.5, 4.5));
    let target = pig(world, on_floor(4.5, 12.5));
    settle_then_ready_to_ram(world, &goat);
    let brain = goat.living_base().brain();
    assert!(
        tick_until(world, &[&goat], RAM_TICKS, || brain
            .has_memory_value(&memory::RAM_TARGET)),
        "the goat lines up a ram"
    );

    target.set_removed(RemovalReason::Discarded);
    assert!(
        tick_until(world, &[&goat], RAM_TICKS, || ram_cooldown(&goat).is_some()),
        "the ram ends"
    );

    assert_ne!(
        goat.has_left_horn(),
        goat.has_right_horn(),
        "one horn snapped off"
    );
    let horns: Vec<ItemStack> = items_near(world, goat.position())
        .into_iter()
        .filter(|item| item.is(&vanilla_items::GOAT_HORN))
        .collect();
    assert_eq!(horns, vec![goat.create_horn()]);
}

#[test]
fn goats_long_jump_out_of_pens_they_cannot_walk_out_of() {
    let fixture = field("goat_long_jump");
    let world = &fixture.world;
    for x in 2..=8 {
        for z in 2..=8 {
            if (3..=7).contains(&x) && (3..=7).contains(&z) {
                continue;
            }
            for y in FLOOR_Y + 1..=FLOOR_Y + PEN_HEIGHT {
                set(world, BlockPos::new(x, y, z), &vanilla_blocks::STONE);
            }
        }
    }
    let goat = spawn_goat(world, on_floor(5.5, 5.5));
    let brain = goat.living_base().brain();
    brain.set_memory(&memory::RAM_COOLDOWN_TICKS, LASTING_COOLDOWN);

    assert!(
        tick_until(world, &[&goat], LONG_JUMP_TICKS, || goat.pose()
            == EntityPose::LongJumping),
        "the goat leaps"
    );
    assert!(brain.is_active(Activity::LONG_JUMP));
    assert!(
        tick_until(world, &[&goat], LONG_JUMP_TICKS, || goat.pose()
            == EntityPose::Standing),
        "the goat lands"
    );
    let cooldown = brain
        .get_memory(&memory::LONG_JUMP_COOLDOWN_TICKS)
        .expect("landing starts the cooldown");
    assert!(
        (MIN_LONG_JUMP_COOLDOWN - 1..=MAX_LONG_JUMP_COOLDOWN).contains(&cooldown),
        "cooldown {cooldown}"
    );
}

#[test]
fn a_goat_without_cooldowns_rams_and_one_with_them_idles() {
    let fixture = field("goat_activities");
    let world = &fixture.world;
    let fresh = spawn_goat(world, on_floor(4.5, 4.5));
    let settled_goat = spawn_goat(world, on_floor(12.5, 12.5));
    settled(&settled_goat);

    tick(world, &[&fresh, &settled_goat]);

    assert!(fresh.living_base().brain().is_active(Activity::RAM));
    assert!(settled_goat.living_base().brain().is_active(Activity::IDLE));
}

#[test]
fn goats_keep_an_eye_on_the_nearest_dropped_item() {
    let fixture = field("goat_sees_items");
    let world = &fixture.world;
    let goat = spawn_goat(world, on_floor(4.5, 4.5));
    settled(&goat);
    // A goat that cannot walk keeps the items' distances fixed.
    goat.attributes()
        .lock()
        .set_base_value(vanilla_attributes::MOVEMENT_SPEED, 0.0);
    let far = Arc::new(ItemEntity::with_item(
        &vanilla_entities::ITEM,
        next_entity_id(),
        on_floor(4.5, 12.5),
        ItemStack::new(&vanilla_items::WHEAT),
        Arc::downgrade(world),
    ));
    let near = Arc::new(ItemEntity::with_item(
        &vanilla_entities::ITEM,
        next_entity_id(),
        on_floor(8.5, 4.5),
        ItemStack::new(&vanilla_items::STICK),
        Arc::downgrade(world),
    ));
    for item in [&far, &near] {
        world
            .try_add_entity(Arc::<ItemEntity>::clone(item))
            .expect("the item attaches to the loaded chunk");
    }
    let brain = goat.living_base().brain();
    let seen = || {
        brain
            .get_memory(&memory::NEAREST_VISIBLE_WANTED_ITEM)
            .and_then(|item| item.item().map(Entity::id))
    };

    assert!(
        tick_until(world, &[&goat], SENSOR_TICKS, || seen() == Some(near.id())),
        "the closest item is remembered"
    );
    near.set_removed(RemovalReason::Discarded);
    assert!(
        tick_until(world, &[&goat], SENSOR_TICKS, || seen() == Some(far.id())),
        "then the next closest"
    );
    far.set_removed(RemovalReason::Discarded);
    assert!(
        tick_until(world, &[&goat], SENSOR_TICKS, || seen().is_none()),
        "and none once they are gone"
    );
}

fn walks_to(goat: &GoatEntity, player: &Player) -> bool {
    goat.living_base()
        .brain()
        .get_memory(&memory::WALK_TARGET)
        .is_some_and(|target| target.target().current_block_position() == player.block_position())
}

#[test]
fn wheat_tempts_goats() {
    let fixture = field("goat_tempted");
    let world = &fixture.world;
    let goat = spawn_goat(world, on_floor(4.5, 4.5));
    settled(&goat);
    let player = spawn_player(world, "Tempter", on_floor(4.5, 10.5));
    hold(&player, ItemStack::new(&vanilla_items::WHEAT));

    assert!(
        tick_until(world, &[&goat], TEMPT_TICKS, || walks_to(&goat, &player)),
        "the goat follows the wheat"
    );
}

#[test]
fn goats_in_love_breed_a_kid() {
    let fixture = field("goat_breeding");
    let world = &fixture.world;
    let player = spawn_player(world, "Breeder", on_floor(12.5, 12.5));
    hold(
        &player,
        ItemStack::with_count(&vanilla_items::WHEAT, STACK_SIZE),
    );
    let first = spawn_goat(world, on_floor(3.5, 4.5));
    let second = spawn_goat(world, on_floor(6.5, 4.5));
    for goat in [&first, &second] {
        settled(goat);
        assert_eq!(
            goat.mob_interact(&player, InteractionHand::MainHand),
            InteractionResult::SuccessServer
        );
    }
    let kids = || {
        world.get_entities_in_aabb_matching(
            &WorldAabb::new(-16.0, 60.0, -16.0, 32.0, 75.0, 32.0),
            |entity| {
                entity.entity_type() == &vanilla_entities::GOAT
                    && entity.as_living_entity().is_some_and(LivingEntity::is_baby)
            },
        )
    };

    assert!(
        tick_until(world, &[&first, &second], BREEDING_TICKS, || kids().len()
            == 1),
        "the pair breeds"
    );

    let kid = kids().remove(0);
    let Some(kid) = kid.as_living_entity() else {
        panic!("the kid lives");
    };
    let brain = kid.living_base().brain();
    assert!(
        brain.has_memory_value(&memory::RAM_COOLDOWN_TICKS)
            && brain.has_memory_value(&memory::LONG_JUMP_COOLDOWN_TICKS),
        "a kid starts with cooldowns"
    );
    for goat in [&first, &second] {
        assert!(!goat.is_in_love());
        assert!(AgeableMob::get_age(goat.as_ref()) > 0);
    }
}

#[test]
fn a_hit_makes_a_goat_panic() {
    let fixture = field("goat_panics");
    let world = &fixture.world;
    let player = spawn_player(world, "Attacker", on_floor(8.5, 4.5));
    let goat = spawn_goat(world, on_floor(4.5, 4.5));
    settled(&goat);
    let attack = DamageSource::environment(&vanilla_damage_types::PLAYER_ATTACK)
        .with_causing_entity(Arc::clone(&player) as SharedEntity);

    assert!(goat.hurt_server(world, &attack, 1.0));

    assert!(
        tick_until(world, &[&goat], PANIC_TICKS, || goat.is_panicking()),
        "the goat panics"
    );
}
