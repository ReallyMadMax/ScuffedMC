//! Trading, experience, restocking, reputation, gossip, golems, types and saving.

use std::io::Cursor;
use std::sync::Arc;

use simdnbt::borrow::read_compound as read_borrowed_compound;
use simdnbt::owned::NbtCompound;
use steel_registry::item_stack::ItemStack;
use steel_registry::stat::{Stat, vanilla_stat_types};
use steel_registry::{
    vanilla_biomes, vanilla_blocks, vanilla_custom_stats, vanilla_entities, vanilla_items,
    vanilla_mob_effects, vanilla_villager_professions, vanilla_villager_types,
};
use steel_utils::types::InteractionHand;
use steel_utils::{ChunkPos, Downcast as _, Identifier};
use uuid::Uuid;

use super::super::{ReputationEventType, VillagerData, VillagerEntity};
use super::{field, on_floor, spawn_player, spawn_villager};
use crate::behavior::InteractionResult;
use crate::entity::ai::brain::memory;
use crate::entity::ai::gossip::{GossipContainer, GossipType};
use crate::entity::entities::mobs::npc::AbstractVillager as _;
use crate::entity::{
    AgeableMob, Entity, EntitySpawnReason, LivingEntity as _, Mob as _, MobEffectInstance,
    SharedEntity, next_entity_id,
};
use crate::inventory::container::Container as _;
use crate::inventory::menu::kinds::MerchantKind;
use crate::player::Player;
use crate::test_support::{
    advance_test_game_time_to, insert_ready_full_chunk_with_biome, use_block,
};
use crate::trading::{
    ItemCost, Merchant as _, MerchantOffer, MerchantOffers, VillagerTrade, vanilla_trade_sets,
};
use crate::world::World;

const BREAD_PRICE: i32 = 4;
/// Vanilla `VillagerData` level 1 ends at ten experience.
const LEVEL_ONE_MAX_XP: i32 = 10;

fn bread_offers(xp: i32) -> MerchantOffers {
    [MerchantOffer::new(
        ItemCost::of(&vanilla_items::EMERALD, BREAD_PRICE),
        None,
        ItemStack::new(&vanilla_items::BREAD),
        12,
        xp,
        0.05,
    )]
    .into_iter()
    .collect()
}

fn interact(player: &Player, villager: &VillagerEntity) -> InteractionResult {
    player.interact_on(villager, InteractionHand::MainHand, glam::DVec3::ZERO)
}

fn custom_stat(player: &Player, stat: Stat) -> i32 {
    player
        .stats()
        .into_iter()
        .find_map(|(awarded, count)| (awarded == stat).then_some(count))
        .unwrap_or(0)
}

fn shared<E: Entity + 'static>(entity: &Arc<E>) -> SharedEntity {
    Arc::<E>::clone(entity)
}

#[test]
fn a_jobless_villager_shakes_its_head() {
    let fixture = field("villager_no_offers");
    let world = &fixture.world;
    let villager = spawn_villager(world, on_floor(8.5, 8.5));
    let player = spawn_player(world, on_floor(9.5, 8.5));

    assert_eq!(interact(&player, &villager), InteractionResult::Consume);
    assert_eq!(villager.unhappy_counter(), 40);
    let talked = vanilla_stat_types::CUSTOM.get(&vanilla_custom_stats::TALKED_TO_VILLAGER);
    assert_eq!(custom_stat(&player, talked), 1);
}

#[test]
fn a_baby_shakes_its_head_without_trading() {
    let fixture = field("villager_baby_interact");
    let world = &fixture.world;
    let villager = spawn_villager(world, on_floor(8.5, 8.5));
    villager.set_age(villager.get_baby_start_age());
    villager
        .abstract_villager_base()
        .set_offers(Some(bread_offers(2)));
    let player = spawn_player(world, on_floor(9.5, 8.5));

    assert_eq!(interact(&player, &villager), InteractionResult::Success);
    assert_eq!(villager.unhappy_counter(), 40);
    assert!(villager.trading_player().is_none());
}

#[test]
fn trading_opens_the_menu_with_reputation_prices() {
    let fixture = field("villager_trade_menu");
    let world = &fixture.world;
    let villager = spawn_villager(world, on_floor(8.5, 8.5));
    villager
        .abstract_villager_base()
        .set_offers(Some(bread_offers(2)));
    let player = spawn_player(world, on_floor(9.5, 8.5));
    villager.with_gossips(|gossips| gossips.add(player.uuid(), GossipType::MajorPositive, 20));

    assert_eq!(interact(&player, &villager), InteractionResult::Success);

    assert!(
        player
            .with_open_menu(|menu| menu.kind().downcast_ref::<MerchantKind>().is_some())
            .unwrap_or(false)
    );
    let mut special_price = 0;
    villager.with_offers(&mut |offers| special_price = offers[0].special_price_diff());
    // 100 reputation at a 0.05 multiplier takes five emeralds off.
    assert_eq!(special_price, -5);

    player.close_container();
    let mut special_price = 0;
    villager.with_offers(&mut |offers| special_price = offers[0].special_price_diff());
    assert_eq!(
        special_price, 0,
        "ending the trade resets the special price"
    );
}

#[test]
fn hero_of_the_village_discounts_every_offer() {
    let fixture = field("villager_hero_discount");
    let world = &fixture.world;
    let villager = spawn_villager(world, on_floor(8.5, 8.5));
    villager
        .abstract_villager_base()
        .set_offers(Some(bread_offers(2)));
    let player = spawn_player(world, on_floor(9.5, 8.5));
    player.add_mob_effect(MobEffectInstance::with_duration(
        vanilla_mob_effects::HERO_OF_THE_VILLAGE,
        1000,
        0,
    ));

    villager.update_special_prices(&player);
    let mut special_price = 0;
    villager.with_offers(&mut |offers| special_price = offers[0].special_price_diff());
    // floor(0.3 * 4) is 1.
    assert_eq!(special_price, -1);
}

#[test]
fn trading_earns_experience_and_levels_up() {
    let fixture = field("villager_level_up");
    let world = &fixture.world;
    let villager = spawn_villager(world, on_floor(8.5, 8.5));
    villager
        .abstract_villager_base()
        .set_offers(Some(bread_offers(LEVEL_ONE_MAX_XP / 2)));
    let player = spawn_player(world, on_floor(9.5, 8.5));
    assert_eq!(interact(&player, &villager), InteractionResult::Success);

    villager.notify_trade(0);
    assert_eq!(villager.villager_xp(), LEVEL_ONE_MAX_XP / 2);
    assert_eq!(villager.villager_data().level(), 1);
    villager.notify_trade(0);
    assert_eq!(villager.villager_data().level(), 2);
    assert!(villager.has_mob_effect(vanilla_mob_effects::REGENERATION));
    let mut uses = 0;
    villager.with_offers(&mut |offers| uses = offers[0].uses());
    assert_eq!(uses, 2);
}

#[test]
fn a_trade_earns_reputation_on_the_next_ai_step() {
    let fixture = field("villager_trade_gossip");
    let world = &fixture.world;
    let villager = spawn_villager(world, on_floor(8.5, 8.5));
    villager
        .abstract_villager_base()
        .set_offers(Some(bread_offers(1)));
    let player = spawn_player(world, on_floor(9.5, 8.5));
    assert_eq!(interact(&player, &villager), InteractionResult::Success);
    villager.notify_trade(0);
    assert_eq!(villager.player_reputation(&player.uuid()), 0);

    villager.custom_server_ai_step(&shared(&villager));
    assert_eq!(villager.player_reputation(&player.uuid()), 2);
}

#[test]
fn a_restock_resets_uses_and_shifts_demand_twice_a_day_at_most() {
    let fixture = field("villager_restock");
    let world = &fixture.world;
    let villager = spawn_villager(world, on_floor(8.5, 8.5));
    villager
        .abstract_villager_base()
        .set_offers(Some(bread_offers(1)));
    assert!(!villager.should_restock(world), "nothing to restock");

    villager.with_offers(&mut |offers| {
        for _ in 0..12 {
            offers[0].increase_uses();
        }
    });
    assert!(villager.should_restock(world));
    villager.restock();
    let (mut uses, mut demand) = (1, 0);
    villager.with_offers(&mut |offers| {
        uses = offers[0].uses();
        demand = offers[0].demand();
    });
    assert_eq!((uses, demand), (0, 12));

    villager.with_offers(&mut |offers| offers[0].increase_uses());
    assert!(
        !villager.should_restock(world),
        "the second restock waits two minutes"
    );
    advance_test_game_time_to(world, world.game_time() + 2401);
    assert!(villager.should_restock(world));
    villager.restock();
    villager.with_offers(&mut |offers| offers[0].increase_uses());
    advance_test_game_time_to(world, world.game_time() + 2401);
    assert!(
        !villager.should_restock(world),
        "two restocks a day at most"
    );
}

#[test]
fn hurting_a_villager_costs_reputation_and_killing_one_tells_witnesses() {
    let fixture = field("villager_reputation");
    let world = &fixture.world;
    let villager = spawn_villager(world, on_floor(8.5, 8.5));
    let player = spawn_player(world, on_floor(9.5, 8.5));

    villager.set_last_hurt_by_mob(Some(&shared(&player)));
    assert_eq!(villager.player_reputation(&player.uuid()), -25);

    villager.on_reputation_event_from(ReputationEventType::VillagerKilled, player.uuid());
    assert_eq!(villager.player_reputation(&player.uuid()), -25 - 25 * 5);

    villager.on_reputation_event_from(ReputationEventType::ZombieVillagerCured, player.uuid());
    assert_eq!(
        villager.player_reputation(&player.uuid()),
        -150 + 20 * 5 + 25
    );
}

#[test]
fn villagers_gossip_once_a_minute() {
    let fixture = field("villager_gossip");
    let world = &fixture.world;
    let teller = spawn_villager(world, on_floor(8.5, 8.5));
    let listener = spawn_villager(world, on_floor(9.5, 8.5));
    let player = Uuid::from_u128(7);
    teller.with_gossips(|gossips| gossips.add(player, GossipType::MajorNegative, 25));

    listener.gossip(world, &teller, 2000);
    assert_eq!(listener.player_reputation(&player), (25 - 10) * -5);

    listener.with_gossips(GossipContainer::clear);
    listener.gossip(world, &teller, 2000 + 1199);
    assert_eq!(listener.player_reputation(&player), 0, "still on cooldown");
    listener.gossip(world, &teller, 2000 + 1200);
    assert_eq!(listener.player_reputation(&player), -75);
}

#[test]
fn five_villagers_who_slept_and_saw_no_golem_summon_one() {
    let fixture = field("villager_golem");
    let world = &fixture.world;
    let villagers = (0..5)
        .map(|index| spawn_villager(world, on_floor(4.5 + f64::from(index), 8.5)))
        .collect::<Vec<_>>();
    let now = world.game_time();
    for villager in &villagers {
        villager
            .living_base()
            .brain()
            .set_memory(&memory::LAST_SLEPT, now);
    }
    villagers[1]
        .living_base()
        .brain()
        .set_memory(&memory::GOLEM_DETECTED_RECENTLY, true);
    villagers[0].spawn_golem_if_needed(world, now, 5);
    assert!(golems(world).is_empty(), "only four want a golem");

    villagers[1]
        .living_base()
        .brain()
        .erase_memory(&memory::GOLEM_DETECTED_RECENTLY);
    villagers[0].spawn_golem_if_needed(world, now, 5);
    assert_eq!(golems(world).len(), 1);
    for villager in &villagers {
        assert!(
            villager
                .living_base()
                .brain()
                .has_memory_value(&memory::GOLEM_DETECTED_RECENTLY)
        );
    }
}

fn golems(world: &World) -> Vec<SharedEntity> {
    world.get_entities_in_aabb_matching(
        &steel_utils::WorldAabb::new(-32.0, 0.0, -32.0, 48.0, 128.0, 48.0),
        |entity| entity.entity_type() == &vanilla_entities::IRON_GOLEM,
    )
}

#[test]
fn a_villager_spawned_in_a_desert_dresses_for_it_once() {
    let fixture = field("villager_desert");
    let world = &fixture.world;
    insert_ready_full_chunk_with_biome(world, ChunkPos::new(3, 3), &vanilla_biomes::DESERT);
    let villager = VillagerEntity::new(
        &vanilla_entities::VILLAGER,
        next_entity_id(),
        glam::DVec3::new(56.5, 64.0, 56.5),
        Arc::downgrade(world),
    );
    let difficulty = world.get_current_difficulty_at(villager.block_position());
    let _ = villager.finalize_spawn(world, difficulty, EntitySpawnReason::Natural, None);

    assert_eq!(
        villager.villager_data().villager_type().key,
        vanilla_villager_types::DESERT.key
    );
    assert!(villager.villager_data_finalized());
    assert!(
        !AgeableMob::is_baby(&villager),
        "villagers do not spawn as babies"
    );
}

#[test]
fn a_bred_villager_is_jobless() {
    let fixture = field("villager_bred");
    let world = &fixture.world;
    let villager = VillagerEntity::new(
        &vanilla_entities::VILLAGER,
        next_entity_id(),
        on_floor(8.5, 8.5),
        Arc::downgrade(world),
    );
    villager.set_villager_data(
        villager
            .villager_data()
            .with_profession(&vanilla_villager_professions::LIBRARIAN),
    );
    let difficulty = world.get_current_difficulty_at(villager.block_position());
    let _ = villager.finalize_spawn(world, difficulty, EntitySpawnReason::Breeding, None);
    assert_eq!(
        villager.villager_data().profession().key,
        vanilla_villager_professions::NONE.key
    );
}

#[test]
fn a_villager_stops_eating_once_full() {
    let fixture = field("villager_eats_until_full");
    let world = &fixture.world;
    let villager = spawn_villager(world, on_floor(8.5, 8.5));
    // Three of the five breads, at four food points each, fill the villager.
    villager
        .abstract_villager_base()
        .inventory()
        .lock()
        .set_item(0, ItemStack::with_count(&vanilla_items::BREAD, 5));

    villager.eat_and_digest_food();

    assert_eq!(villager.food_level(), 0);
    assert_eq!(
        villager
            .abstract_villager_base()
            .inventory()
            .lock()
            .get_item(0)
            .count(),
        2
    );
}

#[test]
fn food_in_the_inventory_counts_towards_breeding() {
    let fixture = field("villager_food");
    let world = &fixture.world;
    let villager = spawn_villager(world, on_floor(8.5, 8.5));
    assert!(!villager.villager_can_breed());
    // Bread is worth four food points.
    villager
        .abstract_villager_base()
        .inventory()
        .lock()
        .set_item(0, ItemStack::with_count(&vanilla_items::BREAD, 3));
    assert!(villager.villager_can_breed());
    assert!(!villager.has_excess_food());

    villager.eat_and_digest_food();
    assert_eq!(villager.food_level(), 0);
    assert!(
        villager
            .abstract_villager_base()
            .inventory()
            .lock()
            .get_item(0)
            .is_empty()
    );
}

#[test]
fn a_villager_saves_its_data_gossip_and_restock_state() {
    let fixture = field("villager_saving");
    let world = &fixture.world;
    let villager = spawn_villager(world, on_floor(8.5, 8.5));
    villager.set_villager_data(VillagerData::new(
        &vanilla_villager_types::SNOW,
        &vanilla_villager_professions::NITWIT,
        3,
    ));
    villager.set_villager_xp(77);
    villager
        .abstract_villager_base()
        .set_offers(Some(bread_offers(1)));
    villager.with_gossips(|gossips| gossips.add(Uuid::from_u128(3), GossipType::Trading, 9));
    villager
        .abstract_villager_base()
        .inventory()
        .lock()
        .set_item(2, ItemStack::with_count(&vanilla_items::WHEAT, 5));
    villager
        .living_base()
        .brain()
        .set_memory(&memory::LAST_SLEPT, 1234);

    let mut nbt = NbtCompound::new();
    villager.save_persistent_living_data(&mut nbt);
    villager.save_additional(&mut nbt);
    let mut bytes = Vec::new();
    nbt.write(&mut bytes);
    let borrowed = read_borrowed_compound(&mut Cursor::new(&bytes))
        .unwrap_or_else(|error| panic!("test nbt should reborrow: {error}"));
    let loaded = VillagerEntity::new(
        &vanilla_entities::VILLAGER,
        next_entity_id(),
        villager.position(),
        Arc::downgrade(world),
    );
    loaded.load_persistent_living_data((&borrowed).into());
    loaded.load_additional((&borrowed).into());

    assert_eq!(loaded.villager_data(), villager.villager_data());
    assert!(loaded.villager_data_finalized());
    assert_eq!(loaded.villager_xp(), 77);
    assert_eq!(loaded.player_reputation(&Uuid::from_u128(3)), 9);
    let mut offers = None;
    loaded.with_offers(&mut |rolled| offers = Some(rolled.clone()));
    assert_eq!(offers, Some(bread_offers(1)));
    assert!(
        loaded
            .abstract_villager_base()
            .inventory()
            .lock()
            .get_item(0)
            .is(&vanilla_items::WHEAT),
        "the inventory is packed on load"
    );
    assert_eq!(
        loaded.living_base().brain().get_memory(&memory::LAST_SLEPT),
        Some(1234)
    );
}

/// Village structure templates carry villagers as NBT that the entity registry loads,
/// as `village/plains/villagers/unemployed` does.
#[test]
fn a_village_template_villager_loads_as_a_villager() {
    use crate::entity::{ENTITIES, EntityBaseSaveData, EntityFireFreezeState, EntityLoadRequest};
    let fixture = field("villager_template");
    let world = &fixture.world;
    let mut data = NbtCompound::new();
    data.insert("type", "minecraft:plains");
    data.insert("profession", "minecraft:none");
    data.insert("level", 1);
    let mut nbt = NbtCompound::new();
    nbt.insert("VillagerData", data);
    let mut bytes = Vec::new();
    nbt.write(&mut bytes);
    let borrowed = read_borrowed_compound(&mut Cursor::new(&bytes))
        .unwrap_or_else(|error| panic!("test nbt should reborrow: {error}"));

    let entity = ENTITIES
        .create_and_load(
            EntityLoadRequest {
                entity_type: &vanilla_entities::VILLAGER,
                position: on_floor(8.5, 8.5),
                uuid: Uuid::from_u128(11),
                velocity: glam::DVec3::ZERO,
                rotation: (0.0, 0.0),
                fall_distance: 0.0,
                fire_freeze: EntityFireFreezeState::new(),
                on_ground: true,
                save_data: EntityBaseSaveData::new(),
                world: Arc::downgrade(world),
            },
            &borrowed,
        )
        .expect("villagers are registered");
    let villager = entity.downcast_ref::<VillagerEntity>().expect("a villager");
    assert_eq!(
        villager.villager_data().villager_type().key,
        vanilla_villager_types::PLAINS.key
    );
    assert!(villager.villager_data_finalized());
}

#[test]
fn using_an_occupied_bed_wakes_the_villager_in_it() {
    use steel_registry::blocks::block_state_ext::BlockStateExt as _;
    use steel_registry::blocks::properties::{BedPart, BlockStateProperties};
    use steel_utils::types::UpdateFlags;
    use steel_utils::{BlockPos, Direction};
    let fixture = field("villager_bed_kick");
    let world = &fixture.world;
    let foot = BlockPos::new(8, 64, 8);
    let head = BlockPos::new(8, 64, 9);
    let bed = vanilla_blocks::RED_BED
        .default_state()
        .set_value(&BlockStateProperties::HORIZONTAL_FACING, Direction::South);
    assert!(world.set_block(
        foot,
        bed.set_value(&BlockStateProperties::BED_PART, BedPart::Foot),
        UpdateFlags::UPDATE_ALL
    ));
    assert!(world.set_block(
        head,
        bed.set_value(&BlockStateProperties::BED_PART, BedPart::Head),
        UpdateFlags::UPDATE_ALL
    ));
    let villager = spawn_villager(world, on_floor(8.5, 9.5));
    assert!(villager.start_sleeping(head).is_ok());
    assert!(villager.is_sleeping());
    let player = spawn_player(world, on_floor(10.5, 9.5));

    use_block(world, head, &player);

    assert!(!villager.is_sleeping(), "the player wakes the villager");
    assert!(
        villager
            .living_base()
            .brain()
            .has_memory_value(&memory::LAST_WOKEN),
        "a woken villager remembers when"
    );
}

#[test]
fn a_spawn_egg_with_a_variant_sets_the_type_for_good() {
    use steel_registry::RegistryReference;
    use steel_registry::data_components::vanilla_components::VILLAGER_VARIANT;
    let fixture = field("villager_egg_variant");
    let world = &fixture.world;
    let villager = spawn_villager(world, on_floor(8.5, 8.5));
    let mut egg = ItemStack::new(&vanilla_items::VILLAGER_SPAWN_EGG);
    egg.set(
        VILLAGER_VARIANT,
        RegistryReference::new(&vanilla_villager_types::SWAMP),
    );

    villager.apply_implicit_item_components(&egg);

    assert_eq!(
        villager.villager_data().villager_type().key,
        vanilla_villager_types::SWAMP.key
    );
    assert!(villager.villager_data_finalized());
}

#[test]
fn a_level_one_villager_offers_two_trades_from_its_level_one_trade_set() {
    let fixture = field("villager_level_one_trades");
    let world = &fixture.world;
    let villager = spawn_villager(world, on_floor(8.5, 8.5));
    let armorer = &vanilla_villager_professions::ARMORER;
    villager.set_villager_data(villager.villager_data().with_profession(armorer));
    let level_one = Identifier::vanilla_static("armorer/level_1");
    assert!(armorer.trade_sets.contains(&(1, level_one.clone())));
    let trade_set = vanilla_trade_sets::by_key(&level_one).expect("vanilla has the set");
    let trades: Vec<&VillagerTrade> = trade_set.trades.to_vec();

    let mut offers = Vec::new();
    villager.with_offers(&mut |rolled| offers = rolled.to_vec());

    // The set's amount, without duplicates.
    assert_eq!(offers.len(), 2);
    assert_ne!(offers[0].result().item(), offers[1].result().item());
    for offer in &offers {
        assert!(
            trades.iter().any(|trade| {
                offer.result().is(trade.gives.item)
                    && offer.result().count() == trade.gives.count
                    && offer.base_cost_a().is(trade.wants.item)
            }),
            "{:?} comes from the level-one set",
            offer.result()
        );
    }
}

#[test]
fn only_farmers_want_the_items_farmers_request() {
    let fixture = field("villager_requested_items");
    let world = &fixture.world;
    let farmer = spawn_villager(world, on_floor(6.5, 8.5));
    farmer.set_villager_data(
        farmer
            .villager_data()
            .with_profession(&vanilla_villager_professions::FARMER),
    );
    let librarian = spawn_villager(world, on_floor(10.5, 8.5));
    librarian.set_villager_data(
        librarian
            .villager_data()
            .with_profession(&vanilla_villager_professions::LIBRARIAN),
    );
    let bone_meal = ItemStack::new(&vanilla_items::BONE_MEAL);
    let bread = ItemStack::new(&vanilla_items::BREAD);

    assert!(farmer.wants_to_pick_up(&bone_meal));
    assert!(!librarian.wants_to_pick_up(&bone_meal));
    assert!(farmer.wants_to_pick_up(&bread));
    assert!(
        librarian.wants_to_pick_up(&bread),
        "every villager wants food"
    );
}
