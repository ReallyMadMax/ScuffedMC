//! The wolf's goals: following and fighting for its owner, sitting, hunting, begging,
//! shaking dry, and how rabbits and foxes react to wolves.

use std::sync::Arc;

use steel_registry::{
    RabbitVariant, vanilla_biomes, vanilla_blocks, vanilla_damage_types, vanilla_entities,
    vanilla_items,
};
use steel_utils::BlockPos;

use super::super::WolfAvoidEntityGoal;
use super::{
    FLOOR_Y, hold, meadow, on_floor, set, shared, spawn_player, tamed_wolf, tick_until, wolf,
};
use crate::entity::ai::goal::{FollowOwnerGoal, Goal as _, SitWhenOrderedToGoal};
use crate::entity::damage::DamageSource;
use crate::entity::entities::{
    FoxEntity, Llama as _, LlamaEntity, RabbitEntity, SheepEntity, WolfEntity,
};
use crate::entity::{
    Entity, LivingEntity, Mob, PathfinderMob as _, SharedEntity, TamableAnimal, next_entity_id,
};
use crate::world::World;

const FOLLOW_TICKS: usize = 1200;
const TARGET_TICKS: usize = 400;
const SHAKE_TICKS: usize = 400;
const BEG_TICKS: usize = 400;
const FLEE_TICKS: usize = 600;
/// A goal that should not run gets this many ticks to prove it.
const QUIET_TICKS: usize = 200;

fn sheep(world: &Arc<World>, x: i32, z: i32) -> Arc<SheepEntity> {
    let sheep = Arc::new(SheepEntity::new(
        &vanilla_entities::SHEEP,
        next_entity_id(),
        on_floor(x, z),
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<SheepEntity>::clone(&sheep))
        .expect("the sheep attaches to the loaded chunk");
    sheep
}

/// Vanilla's hurt timestamps are tick counts, and goals start out remembering zero; an
/// entity one tick old is hurt at a new time.
fn age(entity: &dyn Entity) {
    entity.advance_tick_count();
}

fn targets(mob: &dyn Mob, target: &dyn Entity) -> bool {
    mob.target()
        .is_some_and(|current| current.id() == target.id())
}

#[test]
fn a_tame_wolf_walks_to_its_owner() {
    let fixture = meadow("wolf_follow_owner", &vanilla_biomes::FOREST);
    let world = &fixture.world;
    let owner = spawn_player(world, "Owner", on_floor(0, 0));
    let wolf = tamed_wolf(world, on_floor(11, 0), &owner);

    assert!(
        tick_until(world, &[shared(&wolf)], FOLLOW_TICKS, || {
            wolf.position().distance(owner.position()) < 3.0
        }),
        "the wolf came to heel, ending at {}",
        wolf.position()
    );
}

#[test]
fn a_tame_wolf_far_from_its_owner_teleports_beside_it() {
    let fixture = meadow("wolf_teleport_owner", &vanilla_biomes::FOREST);
    let world = &fixture.world;
    let owner = spawn_player(world, "Owner", on_floor(0, 0));
    let wolf = tamed_wolf(world, on_floor(26, 0), &owner);

    assert!(
        tick_until(world, &[shared(&wolf)], FOLLOW_TICKS, || {
            wolf.position().distance(owner.position()) < 5.0
        }),
        "the wolf teleported to its owner, ending at {}",
        wolf.position()
    );
}

#[test]
fn a_wolf_told_to_sit_stays_seated() {
    let fixture = meadow("wolf_stays_seated", &vanilla_biomes::FOREST);
    let world = &fixture.world;
    let owner = spawn_player(world, "Owner", on_floor(0, 0));
    let wolf = tamed_wolf(world, on_floor(20, 0), &owner);
    wolf.set_ordered_to_sit(true);
    let start = wolf.position();

    assert!(tick_until(world, &[shared(&wolf)], QUIET_TICKS, || {
        wolf.is_in_sitting_pose()
    }));
    assert!(!tick_until(world, &[shared(&wolf)], QUIET_TICKS, || {
        wolf.position().distance(start) > 0.5 || !wolf.is_in_sitting_pose()
    }));
}

#[test]
fn a_tame_wolf_turns_on_whatever_hurts_its_owner() {
    let fixture = meadow("wolf_owner_hurt_by", &vanilla_biomes::FOREST);
    let world = &fixture.world;
    let owner = spawn_player(world, "Owner", on_floor(0, 0));
    let wolf = tamed_wolf(world, on_floor(3, 0), &owner);
    let attacker = sheep(world, 0, 4);
    let attacker_entity: SharedEntity = Arc::<SheepEntity>::clone(&attacker);
    age(owner.as_ref());
    assert!(owner.hurt_server(
        world,
        &DamageSource::direct(&vanilla_damage_types::MOB_ATTACK, attacker_entity),
        1.0
    ));

    assert!(tick_until(world, &[shared(&wolf)], TARGET_TICKS, || {
        targets(wolf.as_ref(), attacker.as_ref())
    }));
}

#[test]
fn a_tame_wolf_joins_in_on_what_its_owner_attacks() {
    let fixture = meadow("wolf_owner_hurt", &vanilla_biomes::FOREST);
    let world = &fixture.world;
    let owner = spawn_player(world, "Owner", on_floor(0, 0));
    let wolf = tamed_wolf(world, on_floor(3, 0), &owner);
    let prey = sheep(world, 0, 4);
    let prey_entity: SharedEntity = Arc::<SheepEntity>::clone(&prey);
    age(owner.as_ref());
    owner.set_last_hurt_mob(Some(&prey_entity));

    assert!(tick_until(world, &[shared(&wolf)], TARGET_TICKS, || {
        targets(wolf.as_ref(), prey.as_ref())
    }));
}

#[test]
fn a_tame_wolf_sitting_down_ignores_its_owners_fights() {
    let fixture = meadow("wolf_sitting_ignores_fights", &vanilla_biomes::FOREST);
    let world = &fixture.world;
    let owner = spawn_player(world, "Owner", on_floor(0, 0));
    let wolf = tamed_wolf(world, on_floor(3, 0), &owner);
    wolf.set_ordered_to_sit(true);
    let prey = sheep(world, 0, 4);
    let prey_entity: SharedEntity = Arc::<SheepEntity>::clone(&prey);
    age(owner.as_ref());
    owner.set_last_hurt_mob(Some(&prey_entity));

    assert!(!tick_until(world, &[shared(&wolf)], QUIET_TICKS, || {
        wolf.target().is_some()
    }));
}

#[test]
fn a_wild_wolf_hunts_sheep_but_a_tame_one_leaves_them() {
    let fixture = meadow("wolf_hunts_sheep", &vanilla_biomes::FOREST);
    let world = &fixture.world;
    let owner = spawn_player(world, "Owner", on_floor(-20, -20));
    let wild = wolf(world, on_floor(0, 0));
    let tame = tamed_wolf(world, on_floor(0, 6), &owner);
    tame.set_ordered_to_sit(true);
    let prey = sheep(world, 4, 3);

    assert!(tick_until(world, &[shared(&wild)], TARGET_TICKS, || {
        targets(wild.as_ref(), prey.as_ref())
    }));
    assert!(!tick_until(world, &[shared(&tame)], QUIET_TICKS, || {
        tame.target().is_some()
    }));
}

#[test]
fn hurting_a_tame_wolf_rallies_its_packmates_but_not_a_strangers_wolf() {
    let fixture = meadow("wolf_alert_pack", &vanilla_biomes::FOREST);
    let world = &fixture.world;
    let owner = spawn_player(world, "Owner", on_floor(-20, -20));
    let stranger = spawn_player(world, "Stranger", on_floor(-20, 20));
    let hurt = tamed_wolf(world, on_floor(0, 0), &owner);
    let packmate = tamed_wolf(world, on_floor(2, 0), &owner);
    let strangers = tamed_wolf(world, on_floor(0, 2), &stranger);
    for wolf in [&hurt, &packmate, &strangers] {
        wolf.set_ordered_to_sit(true);
    }
    let attacker = sheep(world, 4, 4);
    let attacker_entity: SharedEntity = Arc::<SheepEntity>::clone(&attacker);
    age(hurt.as_ref());
    assert!(hurt.hurt_server(
        world,
        &DamageSource::direct(&vanilla_damage_types::MOB_ATTACK, attacker_entity),
        1.0
    ));

    assert!(tick_until(world, &[shared(&hurt)], TARGET_TICKS, || {
        targets(hurt.as_ref(), attacker.as_ref())
    }));
    assert!(targets(packmate.as_ref(), attacker.as_ref()));
    assert!(strangers.target().is_none());
}

#[test]
fn a_soaked_wolf_shakes_itself_dry_once_out_of_the_water() {
    let fixture = meadow("wolf_shakes_dry", &vanilla_biomes::FOREST);
    let world = &fixture.world;
    let pool = BlockPos::new(0, FLOOR_Y + 1, 0);
    set(world, pool, &vanilla_blocks::WATER);
    let wolf = wolf(world, on_floor(0, 0));
    wolf.remove_free_will();

    assert!(tick_until(world, &[shared(&wolf)], SHAKE_TICKS, || wolf.is_wet()));
    set(world, pool, &vanilla_blocks::AIR);
    assert!(tick_until(world, &[shared(&wolf)], SHAKE_TICKS, || {
        wolf.is_shaking()
    }));
    assert!(tick_until(world, &[shared(&wolf)], SHAKE_TICKS, || {
        !wolf.is_wet() && !wolf.is_shaking()
    }));
}

#[test]
fn a_wolf_tilts_its_head_at_a_player_holding_a_bone() {
    let fixture = meadow("wolf_begs", &vanilla_biomes::FOREST);
    let world = &fixture.world;
    let player = spawn_player(world, "Beggar", on_floor(0, 0));
    let wolf = wolf(world, on_floor(3, 0));
    hold(&player, &vanilla_items::BONE, 1);

    assert!(tick_until(world, &[shared(&wolf)], BEG_TICKS, || {
        wolf.is_interested()
    }));
    hold(&player, &vanilla_items::STICK, 1);
    assert!(tick_until(world, &[shared(&wolf)], BEG_TICKS, || {
        !wolf.is_interested()
    }));
}

#[test]
fn rabbits_flee_wolves() {
    let fixture = meadow("wolf_rabbit_flees", &vanilla_biomes::FOREST);
    let world = &fixture.world;
    let wolf = wolf(world, on_floor(0, 0));
    wolf.remove_free_will();
    let rabbit = Arc::new(RabbitEntity::new(
        &vanilla_entities::RABBIT,
        next_entity_id(),
        on_floor(4, 0),
        Arc::downgrade(world),
    ));
    rabbit.set_variant(RabbitVariant::Brown);
    world
        .try_add_entity(Arc::<RabbitEntity>::clone(&rabbit))
        .expect("the rabbit attaches to the loaded chunk");

    assert!(tick_until(world, &[shared(&rabbit)], FLEE_TICKS, || {
        rabbit.position().distance(wolf.position()) > 10.0
    }));
}

#[test]
fn the_killer_bunny_hunts_wolves() {
    let fixture = meadow("wolf_killer_bunny", &vanilla_biomes::FOREST);
    let world = &fixture.world;
    let wolf = wolf(world, on_floor(0, 0));
    wolf.remove_free_will();
    let rabbit = Arc::new(RabbitEntity::new(
        &vanilla_entities::RABBIT,
        next_entity_id(),
        on_floor(4, 0),
        Arc::downgrade(world),
    ));
    rabbit.set_variant(RabbitVariant::Evil);
    world
        .try_add_entity(Arc::<RabbitEntity>::clone(&rabbit))
        .expect("the rabbit attaches to the loaded chunk");

    assert!(tick_until(world, &[shared(&rabbit)], TARGET_TICKS, || {
        targets(rabbit.as_ref(), wolf.as_ref())
    }));
}

fn fox(world: &Arc<World>, x: i32, z: i32) -> Arc<FoxEntity> {
    let fox = Arc::new(FoxEntity::new(
        &vanilla_entities::FOX,
        next_entity_id(),
        on_floor(x, z),
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<FoxEntity>::clone(&fox))
        .expect("the fox attaches to the loaded chunk");
    fox
}

#[test]
fn foxes_flee_wild_wolves() {
    let fixture = meadow("wolf_fox_flees", &vanilla_biomes::FOREST);
    let world = &fixture.world;
    let wild = wolf(world, on_floor(0, 0));
    wild.remove_free_will();
    let wary = fox(world, 3, 0);

    assert!(tick_until(world, &[shared(&wary)], FLEE_TICKS, || {
        wary.position().distance(wild.position()) > 8.0
    }));
}

#[test]
fn a_tame_wolf_walks_to_an_owner_ten_blocks_off_and_teleports_beyond_twelve() {
    let fixture = meadow("wolf_follow_thresholds", &vanilla_biomes::FOREST);
    let world = &fixture.world;
    let owner = spawn_player(world, "Owner", on_floor(0, 0));
    let near = tamed_wolf(world, on_floor(9, 0), &owner);
    let walking = tamed_wolf(world, on_floor(0, 11), &owner);
    let far = tamed_wolf(world, on_floor(-13, 0), &owner);
    let follow = || FollowOwnerGoal::new(1.0, 10.0, 2.0);

    assert!(!follow().can_use(near.as_ref()), "close enough");
    assert!(follow().can_use(walking.as_ref()));
    assert!(
        !walking.should_try_teleport_to_owner(),
        "within reach on foot"
    );
    assert!(far.should_try_teleport_to_owner());
}

#[test]
fn a_wolf_told_to_sit_stands_by_its_owner_under_attack() {
    let fixture = meadow("wolf_sits_unless_owner_attacked", &vanilla_biomes::FOREST);
    let world = &fixture.world;
    let owner = spawn_player(world, "Owner", on_floor(0, 0));
    let wolf = tamed_wolf(world, on_floor(2, 0), &owner);
    wolf.set_ordered_to_sit(true);
    wolf.set_on_ground(true);
    let mut sit = SitWhenOrderedToGoal::new();
    assert!(sit.can_use(wolf.as_ref()));

    let attacker = sheep(world, 0, 4);
    let attacker_entity: SharedEntity = Arc::<SheepEntity>::clone(&attacker);
    owner.set_last_hurt_by_mob(Some(&attacker_entity));
    assert!(
        !sit.can_use(wolf.as_ref()),
        "it will not sit down while its owner fights"
    );
}

#[test]
fn a_seated_wolf_ignores_whatever_hurts_its_owner() {
    let fixture = meadow("wolf_seated_ignores_attackers", &vanilla_biomes::FOREST);
    let world = &fixture.world;
    let owner = spawn_player(world, "Owner", on_floor(0, 0));
    let wolf = tamed_wolf(world, on_floor(3, 0), &owner);
    wolf.set_ordered_to_sit(true);
    let attacker = sheep(world, 0, 4);
    let attacker_entity: SharedEntity = Arc::<SheepEntity>::clone(&attacker);
    age(owner.as_ref());
    assert!(owner.hurt(
        world,
        &DamageSource::direct(&vanilla_damage_types::MOB_ATTACK, attacker_entity),
        1.0
    ));

    assert!(!tick_until(world, &[shared(&wolf)], QUIET_TICKS, || {
        wolf.target().is_some()
    }));
}

#[test]
fn a_tame_wolf_leaves_alone_what_hurts_its_owner_without_retaliation() {
    let fixture = meadow("wolf_no_retaliation", &vanilla_biomes::FOREST);
    let world = &fixture.world;
    let owner = spawn_player(world, "Owner", on_floor(0, 0));
    let wolf = tamed_wolf(world, on_floor(3, 0), &owner);
    let attacker = sheep(world, 0, 4);
    let attacker_entity: SharedEntity = Arc::<SheepEntity>::clone(&attacker);
    age(owner.as_ref());
    assert!(owner.hurt(
        world,
        &DamageSource::direct(&vanilla_damage_types::SULFUR_CUBE_HOT, attacker_entity),
        1.0
    ));

    assert!(!tick_until(world, &[shared(&wolf)], QUIET_TICKS, || {
        wolf.target().is_some()
    }));
}

#[test]
fn a_tame_wolf_will_not_join_its_owner_against_a_packmate() {
    let fixture = meadow("wolf_spares_packmate", &vanilla_biomes::FOREST);
    let world = &fixture.world;
    let owner = spawn_player(world, "Owner", on_floor(0, 0));
    let wolf = tamed_wolf(world, on_floor(3, 0), &owner);
    let packmate = tamed_wolf(world, on_floor(0, 4), &owner);
    packmate.set_ordered_to_sit(true);
    let packmate_entity: SharedEntity = Arc::<WolfEntity>::clone(&packmate);
    age(owner.as_ref());
    owner.set_last_hurt_mob(Some(&packmate_entity));

    assert!(!tick_until(world, &[shared(&wolf)], QUIET_TICKS, || {
        wolf.target().is_some()
    }));
}

/// Ticks a wolf gets to land on the meadow.
const SETTLE_TICKS: usize = 20;
/// Attempts the avoid goal gets to find somewhere to flee.
const AVOID_TRIES: usize = 50;
/// Vanilla `Llama.MAX_STRENGTH`: a llama this strong always scares a wild wolf.
const STRONGEST_LLAMA: i32 = 5;

fn llama(world: &Arc<World>, x: i32, z: i32, strength: i32) -> Arc<LlamaEntity> {
    let llama = Arc::new(LlamaEntity::new(
        &vanilla_entities::LLAMA,
        next_entity_id(),
        on_floor(x, z),
        Arc::downgrade(world),
    ));
    llama.set_strength(strength);
    world
        .try_add_entity(Arc::<LlamaEntity>::clone(&llama))
        .expect("the llama attaches to the loaded chunk");
    llama.remove_free_will();
    llama
}

#[test]
fn wild_wolves_flee_a_strong_llama() {
    let fixture = meadow("wolf_flees_llama", &vanilla_biomes::FOREST);
    let world = &fixture.world;
    let strong = llama(world, 0, 0, STRONGEST_LLAMA);
    let wild = wolf(world, on_floor(4, 0));

    assert!(tick_until(world, &[shared(&wild)], FLEE_TICKS, || {
        wild.position().distance(strong.position()) > 10.0
    }));
}

#[test]
fn only_wild_wolves_avoid_llamas() {
    let fixture = meadow("wolf_avoid_llama_goal", &vanilla_biomes::FOREST);
    let world = &fixture.world;
    let owner = spawn_player(world, "Owner", on_floor(0, -6));
    llama(world, 0, 0, STRONGEST_LLAMA);
    let wild = wolf(world, on_floor(4, 0));
    let tame = tamed_wolf(world, on_floor(-4, 0), &owner);
    for settling in [&wild, &tame] {
        settling.remove_free_will();
    }
    assert!(
        tick_until(world, &[shared(&wild), shared(&tame)], SETTLE_TICKS, || {
            wild.on_ground() && tame.on_ground()
        }),
        "a path only starts on the ground"
    );

    // Each try picks a random spot away from the llama, which may not be found.
    let tries =
        |wolf: &WolfEntity| (0..AVOID_TRIES).any(|_| WolfAvoidEntityGoal::llamas().can_use(wolf));
    assert!(tries(wild.as_ref()));
    assert!(!tries(tame.as_ref()));
}
