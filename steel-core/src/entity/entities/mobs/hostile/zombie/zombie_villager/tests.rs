//! Zombie villagers: infection by zombies and curing with a golden apple.

use std::io::Cursor;
use std::sync::Arc;

use glam::DVec3;
use simdnbt::borrow::read_compound;
use simdnbt::owned::NbtCompound;
use steel_registry::item_stack::ItemStack;
use steel_registry::{
    init_vanilla_registry, vanilla_damage_types, vanilla_entities, vanilla_items,
    vanilla_mob_effects, vanilla_villager_professions,
};
use steel_utils::types::{Difficulty, InteractionHand};
use steel_utils::{ChunkPos, Downcast as _, Identifier};

use super::{VILLAGER_CONVERSION_WAIT_MAX, VILLAGER_CONVERSION_WAIT_MIN, ZombieVillagerEntity};
use crate::behavior::{InteractionResult, init_behaviors};
use crate::entity::ai::gossip::{GossipContainer, GossipType};
use crate::entity::damage::DamageSource;
use crate::entity::entities::mobs::npc::AbstractVillager as _;
use crate::entity::entities::mobs::npc::villager::VillagerData;
use crate::entity::entities::{VillagerEntity, ZombieEntity};
use crate::entity::{
    Entity, LivingEntity, Mob, MobEffectInstance, SharedEntity, init_entities, next_entity_id,
};
use crate::inventory::container::Container as _;
use crate::inventory::equipment::EquipmentSlot;
use crate::player::{Player, ResetReason};
use crate::test_support::{
    TestPlayerBuilder, TestWorld, fresh_test_world, insert_ready_full_chunk,
};
use crate::trading::{ItemCost, MerchantOffer, MerchantOffers};
use crate::world::World;

const MOB_POS: DVec3 = DVec3::new(8.5, 64.0, 8.5);
const VILLAGER_XP: i32 = 12;
const GOSSIP_VALUE: i32 = 10;
const SEARCH_RADIUS: f64 = 4.0;
/// Vanilla `onReputationEventFrom(ZOMBIE_VILLAGER_CURED)`: 20 major and 25 minor
/// positive gossip, weighted 5 and 1.
const CURED_REPUTATION: i32 = 20 * 5 + 25;

fn world(key: &'static str) -> TestWorld {
    init_vanilla_registry();
    init_behaviors();
    init_entities();
    let fixture = fresh_test_world(key);
    insert_ready_full_chunk(&fixture.world, ChunkPos::new(0, 0));
    fixture
}

fn add<T: Entity>(world: &Arc<World>, entity: T) -> Arc<T> {
    let entity = Arc::new(entity);
    world
        .try_add_entity(Arc::<T>::clone(&entity))
        .expect("the entity attaches to the loaded chunk");
    entity
}

fn zombie(world: &Arc<World>) -> Arc<ZombieEntity> {
    add(
        world,
        ZombieEntity::new(
            &vanilla_entities::ZOMBIE,
            next_entity_id(),
            MOB_POS,
            Arc::downgrade(world),
        ),
    )
}

fn villager(world: &Arc<World>) -> Arc<VillagerEntity> {
    add(
        world,
        VillagerEntity::new(
            &vanilla_entities::VILLAGER,
            next_entity_id(),
            MOB_POS + DVec3::X,
            Arc::downgrade(world),
        ),
    )
}

fn zombie_villager(world: &Arc<World>) -> Arc<ZombieVillagerEntity> {
    add(
        world,
        ZombieVillagerEntity::new(
            &vanilla_entities::ZOMBIE_VILLAGER,
            next_entity_id(),
            MOB_POS,
            Arc::downgrade(world),
        ),
    )
}

fn spawn_player(world: &Arc<World>) -> Arc<Player> {
    let player = TestPlayerBuilder::new(Arc::clone(world), "Healer", next_entity_id()).build();
    player.set_client_loaded(true);
    assert!(player.try_set_position(MOB_POS + DVec3::Z).is_ok());
    assert!(world.add_player(Arc::clone(&player), ResetReason::InitialJoin));
    player
}

fn farmer_data() -> VillagerData {
    VillagerData::default()
        .with_profession(&vanilla_villager_professions::FARMER)
        .with_level(2)
}

fn bread_offers() -> MerchantOffers {
    [MerchantOffer::new(
        ItemCost::of(&vanilla_items::EMERALD, 1),
        None,
        ItemStack::new(&vanilla_items::BREAD),
        12,
        2,
        0.05,
    )]
    .into_iter()
    .collect()
}

/// The entities of type `T` around `near`.
fn find<T: Entity + steel_utils::DowncastType>(
    world: &World,
    near: &dyn Entity,
) -> Vec<SharedEntity> {
    let area = near.bounding_box().inflate(SEARCH_RADIUS);
    world.get_entities_in_aabb_matching(&area, |entity| entity.downcast_ref::<T>().is_some())
}

/// Lets `zombie` kill `villager` as `LivingEntity.die` would.
fn kill(world: &World, zombie: &ZombieEntity, villager: &VillagerEntity) -> bool {
    let source = DamageSource::environment(&vanilla_damage_types::MOB_ATTACK);
    zombie.killed_entity(world, villager, &source)
}

#[test]
fn hard_zombies_turn_killed_villagers_into_zombie_villagers() {
    let fixture = world("zombie_villager_infection");
    let world = &fixture.world;
    world.set_difficulty(Difficulty::Hard);
    let zombie = zombie(world);
    let villager = villager(world);
    let gossiper = uuid::Uuid::new_v4();
    villager.set_villager_data(farmer_data());
    villager.set_villager_data_finalized(true);
    villager.set_villager_xp(VILLAGER_XP);
    villager.with_gossips(|gossips| gossips.add(gossiper, GossipType::MinorPositive, GOSSIP_VALUE));
    villager
        .abstract_villager_base()
        .set_offers(Some(bread_offers()));

    assert!(
        !kill(world, &zombie, &villager),
        "the villager does not perish"
    );

    assert!(villager.is_removed());
    let converted = find::<ZombieVillagerEntity>(world, villager.as_ref());
    let [converted] = converted.as_slice() else {
        panic!(
            "one zombie villager replaces the villager, found {}",
            converted.len()
        );
    };
    let converted = converted
        .downcast_ref::<ZombieVillagerEntity>()
        .expect("checked above");
    assert_eq!(converted.villager_data(), farmer_data());
    assert!(converted.villager_data_finalized());
    assert_eq!(converted.villager_xp(), VILLAGER_XP);
    assert_eq!(converted.trade_offers(), Some(bread_offers()));
    let gossips = converted
        .gossips()
        .expect("the villager's gossip is copied");
    assert_eq!(gossips.get_reputation(&gossiper, |_| true), GOSSIP_VALUE);
}

#[test]
fn easy_zombies_let_villagers_die() {
    let fixture = world("zombie_villager_no_infection_on_easy");
    let world = &fixture.world;
    world.set_difficulty(Difficulty::Easy);
    let zombie = zombie(world);
    let villager = villager(world);

    assert!(kill(world, &zombie, &villager), "the villager perishes");

    assert!(!villager.is_removed());
    assert!(find::<ZombieVillagerEntity>(world, villager.as_ref()).is_empty());
}

#[test]
fn baby_villagers_become_baby_zombie_villagers() {
    let fixture = world("zombie_villager_baby_infection");
    let world = &fixture.world;
    world.set_difficulty(Difficulty::Hard);
    let zombie = zombie(world);
    let villager = villager(world);
    Mob::set_baby(villager.as_ref(), true);

    assert!(!kill(world, &zombie, &villager));

    let converted = find::<ZombieVillagerEntity>(world, villager.as_ref());
    let [converted] = converted.as_slice() else {
        panic!(
            "one zombie villager replaces the villager, found {}",
            converted.len()
        );
    };
    assert!(
        converted
            .as_living_entity()
            .is_some_and(LivingEntity::is_baby)
    );
}

fn hold_golden_apples(player: &Player, count: i32) {
    player.inventory.lock().set_item_in_hand(
        InteractionHand::MainHand,
        ItemStack::with_count(&vanilla_items::GOLDEN_APPLE, count),
    );
}

fn held_count(player: &Player) -> i32 {
    player
        .inventory
        .lock()
        .get_item_in_hand(InteractionHand::MainHand)
        .count()
}

#[test]
fn golden_apples_start_curing_only_weakened_zombie_villagers() {
    let fixture = world("zombie_villager_golden_apple");
    let world = &fixture.world;
    let zombie_villager = zombie_villager(world);
    let player = spawn_player(world);
    hold_golden_apples(&player, 2);

    assert_eq!(
        zombie_villager.mob_interact(&player, InteractionHand::MainHand),
        InteractionResult::Consume
    );
    assert!(!zombie_villager.is_converting());
    assert_eq!(
        held_count(&player),
        2,
        "an unweakened zombie villager eats nothing"
    );

    let _ = zombie_villager.add_mob_effect(MobEffectInstance::with_duration(
        vanilla_mob_effects::WEAKNESS,
        600,
        0,
    ));
    assert_eq!(
        zombie_villager.mob_interact(&player, InteractionHand::MainHand),
        InteractionResult::SuccessServer
    );

    assert_eq!(held_count(&player), 1, "the golden apple is eaten");
    assert!(zombie_villager.is_converting());
    assert!(!zombie_villager.has_mob_effect(vanilla_mob_effects::WEAKNESS));
    assert!(zombie_villager.has_mob_effect(vanilla_mob_effects::STRENGTH));
    assert!(
        (VILLAGER_CONVERSION_WAIT_MIN..=VILLAGER_CONVERSION_WAIT_MAX)
            .contains(&zombie_villager.villager_conversion_time())
    );
    assert_eq!(zombie_villager.conversion_starter(), Some(player.uuid()));
    assert!(!zombie_villager.remove_when_far_away(f64::MAX));
}

#[test]
fn finished_cures_bring_back_the_villager_with_its_memories() {
    let fixture = world("zombie_villager_cure");
    let world = &fixture.world;
    let zombie_villager = zombie_villager(world);
    let player = spawn_player(world);
    let gossiper = uuid::Uuid::new_v4();
    zombie_villager.set_villager_data(farmer_data());
    zombie_villager.set_villager_xp(VILLAGER_XP);
    let mut gossips = GossipContainer::new();
    gossips.add(gossiper, GossipType::MinorPositive, GOSSIP_VALUE);
    zombie_villager.set_gossips(gossips);
    zombie_villager.set_trade_offers(bread_offers());
    let mut bound_helmet = ItemStack::new(&vanilla_items::IRON_HELMET);
    bound_helmet.set_enchantments(&[(Identifier::vanilla_static("binding_curse"), 1)], false);
    zombie_villager
        .living_base()
        .equipment()
        .lock()
        .set(EquipmentSlot::Head, bound_helmet);
    zombie_villager.start_converting(Some(player.uuid()), 1);

    zombie_villager.tick_cure();

    assert!(zombie_villager.is_removed());
    let cured = find::<VillagerEntity>(world, zombie_villager.as_ref());
    let [cured] = cured.as_slice() else {
        panic!(
            "one villager replaces the zombie villager, found {}",
            cured.len()
        );
    };
    let cured = cured
        .downcast_ref::<VillagerEntity>()
        .expect("checked above");
    assert_eq!(cured.villager_data(), farmer_data());
    assert_eq!(cured.villager_xp(), VILLAGER_XP);
    assert!(cured.has_mob_effect(vanilla_mob_effects::NAUSEA));
    assert_eq!(cured.player_reputation(&gossiper), GOSSIP_VALUE);
    assert_eq!(cured.player_reputation(&player.uuid()), CURED_REPUTATION);
    assert!(
        cured
            .with_villager_offers(|offers| offers.clone())
            .is_some_and(|offers| offers == bread_offers())
    );
    assert!(
        cured
            .abstract_villager_base()
            .inventory()
            .lock()
            .get_item(EquipmentSlot::Head.index_in_type())
            .is(&vanilla_items::IRON_HELMET),
        "the bound helmet is kept in the inventory slot of its index"
    );
}

#[test]
fn cure_state_survives_saving() {
    let fixture = world("zombie_villager_save");
    let world = &fixture.world;
    let saved = zombie_villager(world);
    let starter = uuid::Uuid::new_v4();
    saved.set_villager_data(farmer_data());
    saved.set_villager_xp(VILLAGER_XP);
    saved.start_converting(Some(starter), VILLAGER_CONVERSION_WAIT_MIN);
    let mut nbt = NbtCompound::new();
    saved.save_additional(&mut nbt);
    let mut bytes = Vec::new();
    nbt.write(&mut bytes);

    let loaded = zombie_villager(world);
    let borrowed = read_compound(&mut Cursor::new(&bytes)).expect("saved NBT reads back");
    loaded.load_additional((&borrowed).into());

    assert!(loaded.is_converting());
    assert_eq!(
        loaded.villager_conversion_time(),
        VILLAGER_CONVERSION_WAIT_MIN
    );
    assert_eq!(loaded.conversion_starter(), Some(starter));
    assert_eq!(loaded.villager_data(), farmer_data());
    assert!(loaded.villager_data_finalized());
    assert_eq!(loaded.villager_xp(), VILLAGER_XP);
}
