//! Llamas and trader llamas: strength, carpets, caravans, spitting and despawning.

use std::sync::Arc;

use glam::DVec3;
use steel_registry::item_stack::ItemStack;
use steel_registry::{
    LlamaVariant, vanilla_attributes, vanilla_damage_types, vanilla_entities, vanilla_items,
};
use steel_utils::Downcast as _;
use steel_utils::random::Random;
use steel_utils::random::legacy_random::LegacyRandom;

use super::super::{LlamaEntity, TraderLlamaEntity};
use super::{
    field, held, hold, interact, on_floor, reload, ride, save, shared, spawn, spawn_player, tame,
    tick, tick_until,
};
use crate::entity::abstract_horse::{
    JUMP_STRENGTH_RANGE, MOVEMENT_SPEED_RANGE, create_offspring_attribute,
};
use crate::entity::damage::DamageSource;
use crate::entity::entities::{
    CowEntity, Llama, LlamaSpitEntity, WanderingTraderEntity, WolfEntity,
};
use crate::entity::leash::Leashable as _;
use crate::entity::{
    AbstractChestedHorse, AbstractHorse, Animal, Entity, LivingEntity, Mob, Projectile,
    SharedEntity,
};
use crate::entity::{PathfinderMob as _, TamableAnimal as _};
use crate::inventory::container::Container;
use crate::inventory::equipment::EquipmentSlot;
use crate::world::World;

fn llama(world: &Arc<World>, x: i32, z: i32) -> Arc<LlamaEntity> {
    spawn(
        world,
        LlamaEntity::new,
        &vanilla_entities::LLAMA,
        on_floor(x, z),
    )
}

fn spits(world: &World) -> Vec<SharedEntity> {
    world.get_entities_in_aabb_matching(
        &steel_utils::WorldAabb::new(-32.0, -64.0, -32.0, 48.0, 320.0, 48.0),
        |entity| entity.entity_type() == &vanilla_entities::LLAMA_SPIT && !entity.is_removed(),
    )
}

#[test]
fn a_llamas_chest_is_three_rows_of_its_strength() {
    let fixture = field("llama_strength");
    let world = &fixture.world;
    let llama = llama(world, 0, 0);
    tame(llama.as_ref());

    llama.set_strength(9);
    assert_eq!(llama.strength(), 5, "strength stops at five");
    llama.set_strength(-2);
    assert_eq!(llama.strength(), 1, "and starts at one");
    llama.set_strength(4);
    assert_eq!(llama.inventory_size(), 0, "no chest, no columns");
    llama.set_chest(true);
    llama.create_inventory();
    assert_eq!(llama.inventory_columns(), 4);
    assert_eq!(llama.inventory_size(), 12);
}

#[test]
fn tamed_llamas_wear_carpets_but_neither_armor_nor_saddles() {
    let fixture = field("llama_carpet");
    let world = &fixture.world;
    let llama = llama(world, 0, 0);
    let (player, _) = spawn_player(world, "Keeper", on_floor(0, 2));
    tame(llama.as_ref());

    for refused in [&vanilla_items::SADDLE, &vanilla_items::IRON_HORSE_ARMOR] {
        hold(&player, ItemStack::new(refused));
        interact(&player, llama.as_ref());
        assert!(held(&player).is(refused));
        player.stop_riding();
    }
    hold(&player, ItemStack::new(&vanilla_items::RED_CARPET));
    assert!(interact(&player, llama.as_ref()).consumes_action());
    assert!(
        llama
            .living_base()
            .equipment()
            .lock()
            .get_ref(EquipmentSlot::Body)
            .is(&vanilla_items::RED_CARPET)
    );
    assert!(!llama.is_saddled());
}

#[test]
fn untamed_llamas_refuse_carpets_without_rearing() {
    let fixture = field("llama_refuse");
    let world = &fixture.world;
    let llama = llama(world, 0, 0);
    let (player, _) = spawn_player(world, "Keeper", on_floor(0, 2));
    hold(&player, ItemStack::new(&vanilla_items::RED_CARPET));

    assert!(interact(&player, llama.as_ref()).consumes_action());

    assert!(held(&player).is(&vanilla_items::RED_CARPET));
    assert!(!llama.is_standing(), "llamas never rear");
}

#[test]
fn llamas_eat_wheat_and_hay_and_hay_breeds_them() {
    let fixture = field("llama_feed");
    let world = &fixture.world;
    let hungry = llama(world, 0, 0);
    let tamed = llama(world, 4, 0);
    let (player, _) = spawn_player(world, "Keeper", on_floor(0, 2));
    hungry.set_health(10.0);
    tame(tamed.as_ref());

    hold(&player, ItemStack::new(&vanilla_items::WHEAT));
    interact(&player, hungry.as_ref());
    assert_eq!(hungry.get_health(), 12.0);
    assert_eq!(hungry.temper(), 3);

    hold(&player, ItemStack::with_count(&vanilla_items::HAY_BLOCK, 2));
    interact(&player, tamed.as_ref());
    assert!(tamed.is_in_love());
    assert_eq!(tamed.temper(), 6);
    assert_eq!(held(&player).count(), 1);
}

#[test]
fn a_llama_with_thirty_temper_takes_its_rider() {
    let fixture = field("llama_tame");
    let world = &fixture.world;
    let llama = llama(world, 0, 0);
    let (player, _) = spawn_player(world, "Rider", on_floor(0, 2));
    assert_eq!(llama.max_temper(), 30);
    llama.set_temper(30);
    ride(&player, &shared(&llama));

    assert!(tick_until(world, &[shared(&llama)], 4000, || llama.is_tamed()));
}

#[test]
fn llama_crias_take_a_parents_coat_and_up_to_the_stronger_strength() {
    let fixture = field("llama_breed_seeded");
    let world = &fixture.world;
    let mother = llama(world, 0, 0);
    let father = llama(world, 3, 0);
    mother.set_strength(2);
    father.set_strength(5);
    mother.set_variant(LlamaVariant::Brown);
    father.set_variant(LlamaVariant::Gray);

    let (mut saw_mother, mut saw_father) = (false, false);
    for seed in 0..64 {
        let cria = mother
            .breed_offspring_with(world, father.as_ref(), &mut LegacyRandom::from_seed(seed))
            .expect("llamas breed llamas");
        let cria = cria.downcast_ref::<LlamaEntity>().expect("a llama cria");

        let mut replay = LegacyRandom::from_seed(seed);
        let health = create_offspring_attribute(53.0, 53.0, 15.0, 30.0, &mut replay);
        let jump = create_offspring_attribute(
            0.5,
            0.5,
            JUMP_STRENGTH_RANGE.min,
            JUMP_STRENGTH_RANGE.max,
            &mut replay,
        );
        let speed = create_offspring_attribute(
            f64::from(0.175_f32),
            f64::from(0.175_f32),
            MOVEMENT_SPEED_RANGE.min,
            MOVEMENT_SPEED_RANGE.max,
            &mut replay,
        );
        let mut strength = replay.next_i32_bounded(5) + 1;
        if replay.next_f32() < 0.03 {
            strength += 1;
        }
        let from_mother = replay.next_bool();
        assert_eq!(cria.strength(), strength.min(5), "seed {seed}");
        assert_eq!(
            cria.variant(),
            if from_mother {
                LlamaVariant::Brown
            } else {
                LlamaVariant::Gray
            }
        );
        let attributes = cria.attributes().lock();
        assert_eq!(
            attributes.get_base_value(vanilla_attributes::MAX_HEALTH),
            health
        );
        assert_eq!(
            attributes.get_base_value(vanilla_attributes::JUMP_STRENGTH),
            jump
        );
        assert_eq!(
            attributes.get_base_value(vanilla_attributes::MOVEMENT_SPEED),
            speed
        );
        saw_mother |= from_mother;
        saw_father |= !from_mother;
    }
    assert!(saw_mother && saw_father);
}

#[test]
fn llamas_and_trader_llamas_breed_together_into_their_own_kind() {
    let fixture = field("llama_trader_cross");
    let world = &fixture.world;
    let llama = llama(world, 0, 0);
    let trader = spawn(
        world,
        TraderLlamaEntity::new,
        &vanilla_entities::TRADER_LLAMA,
        on_floor(3, 0),
    );
    for parent in [llama.as_ref() as &dyn AbstractHorse, trader.as_ref()] {
        tame(parent);
        parent.set_in_love_time(600);
    }
    assert!(llama.can_mate(trader.as_ref()) && trader.can_mate(llama.as_ref()));

    let cria = trader
        .breed_offspring_with(world, llama.as_ref(), &mut LegacyRandom::from_seed(3))
        .expect("trader llamas breed");
    let cria = cria
        .downcast_ref::<TraderLlamaEntity>()
        .expect("a trader llama's cria is a trader llama");
    assert!(cria.is_persistence_required(), "bred trader llamas stay");
}

#[test]
fn a_llama_near_a_leashed_llama_follows_it_in_a_caravan() {
    let fixture = field("llama_caravan");
    let world = &fixture.world;
    let leader = llama(world, 0, 0);
    let follower = llama(world, 5, 0);
    // Out of the leader's reach but within the follower's, so it lines up behind it.
    let last = llama(world, 11, 0);
    let (player, _) = spawn_player(world, "Drover", on_floor(-2, 0));
    let player_entity: SharedEntity = Arc::clone(&player) as SharedEntity;
    assert!(leader.set_leashed_to(&player_entity));
    let mobs = [shared(&leader), shared(&follower), shared(&last)];

    assert!(tick_until(world, &mobs, 400, || follower.in_caravan()
        && last.in_caravan()));
    assert_eq!(
        follower.caravan_head().map(|head| head.id()),
        Some(leader.id())
    );
    assert_eq!(
        last.caravan_head().map(|head| head.id()),
        Some(follower.id())
    );
    assert!(leader.has_caravan_tail() && follower.has_caravan_tail());
    assert!(!leader.in_caravan(), "the leashed leader heads the caravan");
    assert!(
        !tick_until(world, &mobs, 40, || !last.in_caravan()),
        "the line holds while a leashed llama heads it, however far back"
    );

    // A newcomer nearer the middle of the line still joins its free end.
    for (mob, x) in [(&leader, 0), (&follower, 3), (&last, 6)] {
        assert!(mob.teleport_to(on_floor(x, 0)).is_ok());
    }
    let newcomer = llama(world, 3, 3);
    let mobs = [
        shared(&leader),
        shared(&follower),
        shared(&last),
        shared(&newcomer),
    ];
    assert!(tick_until(world, &mobs, 400, || newcomer.in_caravan()));
    assert_eq!(
        newcomer.caravan_head().map(|head| head.id()),
        Some(last.id()),
        "only a llama without a follower takes a new one"
    );
    assert_eq!(
        last.caravan_head().map(|head| head.id()),
        Some(follower.id())
    );

    leader.drop_leash();
    assert!(
        tick_until(world, &mobs, 40, || !follower.in_caravan()
            && !last.in_caravan()
            && !newcomer.in_caravan()),
        "without a leashed head the caravan breaks up"
    );
    assert!(!leader.has_caravan_tail());
}

#[test]
fn a_hurt_llama_spits_once_at_its_attacker() {
    let fixture = field("llama_spit_back");
    let world = &fixture.world;
    let llama = llama(world, 0, 0);
    let (player, _) = spawn_player(world, "Bully", on_floor(0, 6));
    // The hurt timestamp is the tick count, which must differ from the goal's unset one.
    tick(world, &[shared(&llama)]);
    let source = DamageSource::direct(&vanilla_damage_types::PLAYER_ATTACK, shared(&player));
    assert!(llama.hurt_server(world, &source, 1.0));

    let mobs = vec![shared(&llama)];
    assert!(
        tick_until(world, &mobs, 400, || !spits(world).is_empty()),
        "the llama spits at whoever hurt it"
    );
    let spit = &spits(world)[0];
    let spit = spit
        .downcast_ref::<LlamaSpitEntity>()
        .expect("a llama spit");
    assert_eq!(spit.get_owner().map(|owner| owner.id()), Some(llama.id()));
    let toward_player = (player.position() - spit.position()).normalize();
    assert!(
        spit.velocity().normalize().dot(toward_player) > 0.8,
        "it flies at the attacker, give or take the aim spread"
    );
    assert!(
        (spit.velocity().length() - 1.5).abs() < 0.5,
        "at about 1.5 blocks a tick"
    );

    let first: Vec<i32> = spits(world).iter().map(|spit| spit.id()).collect();
    assert!(
        !tick_until(world, &mobs, 200, || {
            spits(world).iter().any(|spit| !first.contains(&spit.id()))
        }),
        "one spit settles the grudge"
    );
    assert!(llama.target().is_none());
}

#[test]
fn spit_hurts_what_it_hits_then_dries_on_blocks() {
    let fixture = field("llama_spit_entity");
    let world = &fixture.world;
    let llama = llama(world, 0, 0);
    let cow = spawn(
        world,
        CowEntity::new,
        &vanilla_entities::COW,
        on_floor(4, 0),
    );
    let spit = Arc::new(LlamaSpitEntity::from_llama(
        world,
        llama.as_ref(),
        &shared(&llama),
    ));
    let to_cow = cow.position() + DVec3::new(0.0, 0.5, 0.0) - spit.position();
    spit.shoot(to_cow, 1.5, 0.0);
    world
        .try_add_entity(Arc::<LlamaSpitEntity>::clone(&spit))
        .expect("the spit attaches");
    let health = cow.get_health();

    assert!(tick_until(world, &[shared(&spit)], 40, || cow.get_health() < health));
    assert_eq!(cow.get_health(), health - 1.0);
    let blow = cow.last_damage_source().expect("the cow was hurt");
    assert_eq!(blow.damage_type.key, vanilla_damage_types::SPIT.key);
    assert_eq!(
        blow.causing_entity().map(|owner| owner.id()),
        Some(llama.id()),
        "the llama is credited"
    );

    let ground_spit = Arc::new(LlamaSpitEntity::from_llama(
        world,
        llama.as_ref(),
        &shared(&llama),
    ));
    ground_spit.shoot(DVec3::new(0.0, -1.0, 0.0), 1.5, 0.0);
    world
        .try_add_entity(Arc::<LlamaSpitEntity>::clone(&ground_spit))
        .expect("the spit attaches");
    assert!(
        tick_until(world, &[shared(&ground_spit)], 40, || ground_spit
            .is_removed()),
        "spit is gone once it hits the ground"
    );
}

#[test]
fn llamas_keep_their_strength_coat_and_cargo() {
    let fixture = field("llama_save");
    let world = &fixture.world;
    let llama = llama(world, 0, 0);
    llama.set_strength(3);
    llama.set_variant(LlamaVariant::White);
    llama.set_tamed(true);
    llama.set_chest(true);
    llama.create_inventory();
    llama
        .inventory()
        .lock()
        .set_item(8, ItemStack::new(&vanilla_items::LEAD));

    let nbt = save(llama.as_ref());
    assert_eq!(
        nbt.int("Variant"),
        Some(1),
        "the coat saves as its legacy id"
    );
    let loaded = reload(world, LlamaEntity::new, &vanilla_entities::LLAMA, &nbt);

    assert_eq!(
        (loaded.strength(), loaded.variant()),
        (3, LlamaVariant::White)
    );
    assert_eq!(
        loaded.inventory_size(),
        9,
        "the strength loads before the chest"
    );
    assert!(
        loaded
            .inventory()
            .lock()
            .get_item(8)
            .is(&vanilla_items::LEAD)
    );
}

#[test]
fn trader_llamas_leave_when_their_delay_runs_out_unless_kept() {
    let fixture = field("trader_llama_despawn");
    let world = &fixture.world;
    let wanderer = spawn(
        world,
        TraderLlamaEntity::new,
        &vanilla_entities::TRADER_LLAMA,
        on_floor(0, 0),
    );
    let tamed = spawn(
        world,
        TraderLlamaEntity::new,
        &vanilla_entities::TRADER_LLAMA,
        on_floor(4, 0),
    );
    let kept = spawn(
        world,
        TraderLlamaEntity::new,
        &vanilla_entities::TRADER_LLAMA,
        on_floor(8, 0),
    );
    assert_eq!(wanderer.despawn_delay(), 47_999);
    for trader in [&wanderer, &tamed, &kept] {
        trader.set_despawn_delay(2);
    }
    tamed.set_tamed(true);
    kept.set_persistence_required();
    let mobs = [shared(&wanderer), shared(&tamed), shared(&kept)];

    tick(world, &mobs);
    assert!(!wanderer.is_removed());
    tick(world, &mobs);
    assert!(wanderer.is_removed(), "the delay ran out");
    assert!(!tamed.is_removed() && !kept.is_removed());

    let loaded = reload(
        world,
        TraderLlamaEntity::new,
        &vanilla_entities::TRADER_LLAMA,
        &save(kept.as_ref()),
    );
    assert_eq!(loaded.despawn_delay(), 2);
}

/// Ticks a llama gets to pick a wolf as its target.
const LLAMA_TARGET_TICKS: usize = 400;
/// Ticks a llama gets to prove it leaves a tame wolf alone.
const LLAMA_QUIET_TICKS: usize = 200;

fn still_wolf(world: &Arc<World>, x: i32, z: i32) -> Arc<WolfEntity> {
    let wolf = spawn(
        world,
        WolfEntity::new,
        &vanilla_entities::WOLF,
        on_floor(x, z),
    );
    wolf.remove_free_will();
    wolf
}

#[test]
fn llamas_go_after_wild_wolves() {
    let fixture = field("llama_attacks_wild_wolf");
    let world = &fixture.world;
    let hunter = llama(world, 0, 0);
    // Well inside the four blocks a llama hunts within: a quarter of its follow range 16.
    let wild = still_wolf(world, 2, 0);

    assert!(tick_until(
        world,
        &[shared(&hunter)],
        LLAMA_TARGET_TICKS,
        || {
            hunter
                .target()
                .is_some_and(|target| target.id() == wild.id())
        }
    ));
}

#[test]
fn llamas_leave_tame_wolves_alone() {
    let fixture = field("llama_spares_tame_wolf");
    let world = &fixture.world;
    let hunter = llama(world, 0, 0);
    let tame = still_wolf(world, 4, 0);
    tame.set_tame(true, false);

    assert!(!tick_until(
        world,
        &[shared(&hunter)],
        LLAMA_QUIET_TICKS,
        || { hunter.target().is_some() }
    ));
}

/// Ticks a trader llama gets to take on whoever hurt its trader.
const DEFEND_TICKS: usize = 200;

fn trader_llama_led_by_a_trader(
    world: &Arc<World>,
) -> (Arc<TraderLlamaEntity>, Arc<WanderingTraderEntity>) {
    let llama = spawn(
        world,
        TraderLlamaEntity::new,
        &vanilla_entities::TRADER_LLAMA,
        on_floor(0, 0),
    );
    let trader = spawn(
        world,
        WanderingTraderEntity::new,
        &vanilla_entities::WANDERING_TRADER,
        on_floor(2, 0),
    );
    trader.remove_free_will();
    assert!(llama.set_leashed_to(&shared(&trader)));
    (llama, trader)
}

#[test]
fn a_trader_llama_leaves_with_its_trader() {
    let fixture = field("trader_llama_follows_trader_delay");
    let world = &fixture.world;
    let (llama, trader) = trader_llama_led_by_a_trader(world);
    trader.set_despawn_delay(100);

    tick(world, &[shared(&llama)]);

    assert_eq!(llama.despawn_delay(), 99, "it takes its trader's delay");
    assert!(!llama.is_removed(), "a trader's lead does not keep it");
}

#[test]
fn a_trader_llama_on_a_traders_lead_refuses_riders() {
    let fixture = field("trader_llama_refuses_riders");
    let world = &fixture.world;
    let (llama, _trader) = trader_llama_led_by_a_trader(world);
    let (player, _) = spawn_player(world, "Rider", on_floor(0, 2));

    interact(&player, llama.as_ref());

    assert!(!llama.has_passenger(player.as_ref()));
}

#[test]
fn a_trader_llama_defends_its_trader() {
    let fixture = field("trader_llama_defends_trader");
    let world = &fixture.world;
    let (llama, trader) = trader_llama_led_by_a_trader(world);
    let attacker = spawn(
        world,
        CowEntity::new,
        &vanilla_entities::COW,
        on_floor(0, 3),
    );
    trader.advance_tick_count();
    trader.set_last_hurt_by_mob(Some(&shared(&attacker)));

    assert!(tick_until(world, &[shared(&llama)], DEFEND_TICKS, || {
        llama
            .target()
            .is_some_and(|target| target.id() == attacker.id())
    }));
}
