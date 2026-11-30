//! Trade rolling from the compiled vanilla registries, and offer pricing and codecs.

use std::io::Cursor;

use simdnbt::borrow::read;
use simdnbt::owned::{BaseNbt, NbtCompound};
use steel_registry::data_components::vanilla_components::{
    ADDITIONAL_TRADE_COST, DYED_COLOR, POTION_CONTENTS, PotionContents, STORED_ENCHANTMENTS,
    SUSPICIOUS_STEW_EFFECTS,
};
use steel_registry::item_stack::ItemStack;
use steel_registry::{
    REGISTRY, TaggedRegistryExt as _, init_vanilla_registry, vanilla_enchantment_tags,
    vanilla_items, vanilla_potion_tags, vanilla_potions, vanilla_villager_types,
};
use steel_utils::Identifier;
use steel_utils::random::RandomSource;
use steel_utils::random::xoroshiro::Xoroshiro;
use steel_utils::serial::{ReadFrom as _, WriteTo as _};

use super::{
    ItemCost, MerchantOffer, MerchantOffers, VillagerTrade, vanilla_trade_sets,
    vanilla_villager_trades,
};
use crate::behavior::init_behaviors;
use crate::loot::{EntityRef, LootContext};

/// Enough seeds to cover every listing of a small trade set many times over.
const SEEDS: u64 = 256;

fn random(seed: u64) -> RandomSource {
    RandomSource::Xoroshiro(Xoroshiro::from_seed(seed))
}

/// The villager-trade loot context vanilla builds, merchant aside.
fn trade_context(rng: &mut RandomSource) -> LootContext<'_> {
    LootContext::new(rng).with_additional_cost_component_allowed()
}

fn offer(trade: &VillagerTrade, seed: u64) -> Option<MerchantOffer> {
    let mut rng = random(seed);
    let mut ctx = trade_context(&mut rng);
    trade.get_offer(&mut ctx).expect("vanilla trades evaluate")
}

#[test]
fn a_trade_set_rolls_its_amount_of_distinct_listings() {
    init_vanilla_registry();
    let set = &vanilla_trade_sets::ARMORER_LEVEL_1;
    for seed in 0..SEEDS {
        let mut rng = random(seed);
        let mut ctx = trade_context(&mut rng);
        let mut offers = MerchantOffers::new();
        set.add_offers(&mut ctx, &mut offers);

        assert_eq!(offers.len(), 2, "armorer level 1 offers two trades");
        assert_ne!(offers[0].result().item(), offers[1].result().item());
    }
}

#[test]
fn a_trade_set_draws_from_its_nested_tag() {
    init_vanilla_registry();
    let set = &vanilla_trade_sets::ARMORER_LEVEL_1;
    // `#armorer/level_1` starts with `#common_smith/level_1`: coal for an emerald.
    assert!(
        set.trades
            .iter()
            .any(|trade| trade.key.path == "smith/1/coal_emerald")
    );
    let sold_coal = (0..SEEDS).any(|seed| {
        let mut rng = random(seed);
        let mut ctx = trade_context(&mut rng);
        let mut offers = MerchantOffers::new();
        set.add_offers(&mut ctx, &mut offers);
        offers
            .iter()
            .any(|offer| offer.base_cost_a().is(&vanilla_items::COAL))
    });
    assert!(sold_coal);
}

#[test]
fn the_same_sequence_rolls_the_same_offers() {
    init_vanilla_registry();
    let roll = |seed| {
        let mut rng = random(seed);
        let mut ctx = trade_context(&mut rng);
        let mut offers = MerchantOffers::new();
        vanilla_trade_sets::WANDERING_TRADER_COMMON.add_offers(&mut ctx, &mut offers);
        offers
    };
    for seed in 0..SEEDS {
        assert_eq!(roll(seed), roll(seed));
    }
}

#[test]
fn a_fixed_trade_copies_its_listing() {
    init_vanilla_registry();
    let offer = offer(&vanilla_villager_trades::ARMORER_1_EMERALD_IRON_LEGGINGS, 0)
        .expect("the leggings trade has no predicate");

    assert!(offer.base_cost_a().is(&vanilla_items::EMERALD));
    assert_eq!(offer.base_cost_a().count(), 7);
    assert!(offer.cost_b().is_empty());
    assert!(offer.result().is(&vanilla_items::IRON_LEGGINGS));
    assert_eq!(offer.max_uses(), 12);
    // Absent `xp` defaults to one.
    assert_eq!(offer.xp(), 1);
    assert!((offer.price_multiplier() - 0.2).abs() < f32::EPSILON);
}

#[test]
fn an_enchanted_book_costs_its_rolled_trade_cost_doubled_for_treasure() {
    init_vanilla_registry();
    let trade = &vanilla_villager_trades::LIBRARIAN_1_EMERALD_AND_BOOK_ENCHANTED_BOOK;
    let treasure = REGISTRY
        .enchantments
        .get_tag(&vanilla_enchantment_tags::EnchantmentTag::TREASURE)
        .unwrap_or_default();
    let (mut doubled, mut plain) = (false, false);
    for seed in 0..SEEDS {
        let offer = offer(trade, seed).expect("a book always enchants");
        assert!(offer.result().is(&vanilla_items::ENCHANTED_BOOK));
        assert!(
            !offer.result().has(ADDITIONAL_TRADE_COST),
            "the cost component is moved into the price"
        );
        let enchantments = offer
            .result()
            .get(STORED_ENCHANTMENTS)
            .expect("an enchanted book stores its enchantment");
        let (key, level) = enchantments.iter().next().expect("one enchantment");
        let level = *level as i32;
        // Vanilla `EnchantRandomlyFunction`: 2 + nextInt(5 + 10 * level) + 3 * level,
        // on top of the listing's zero emeralds.
        let min = 2 + 3 * level;
        let max = min + 4 + 10 * level;
        let is_treasure = treasure.iter().any(|enchantment| &enchantment.key == key);
        let (min, max) = if is_treasure {
            doubled = true;
            (min * 2, max * 2)
        } else {
            plain = true;
            (min, max)
        };
        let price = offer.base_cost_a().count();
        assert!(
            (min.min(64)..=max.min(64)).contains(&price),
            "{key} {level} costs {price}"
        );
        assert!(offer.cost_b().is(&vanilla_items::BOOK));
    }
    assert!(doubled && plain);
}

#[test]
fn a_merchant_predicate_checks_the_villager_type() {
    init_vanilla_registry();
    let trade = &vanilla_villager_trades::CARTOGRAPHER_4_EMERALD_BROWN_BANNER;
    let roll = |variant: &Identifier| {
        let mut rng = random(0);
        let entity = EntityRef {
            villager_variant: Some(variant),
            ..EntityRef::default()
        };
        let mut ctx = trade_context(&mut rng).with_this_entity(entity);
        trade.get_offer(&mut ctx).expect("predicates evaluate")
    };

    assert!(roll(&vanilla_villager_types::PLAINS.key).is_some());
    assert!(roll(&vanilla_villager_types::JUNGLE.key).is_some());
    assert!(roll(&vanilla_villager_types::DESERT.key).is_none());
}

#[test]
fn a_water_bottle_cost_requires_water() {
    init_vanilla_registry();
    let offer = offer(
        &vanilla_villager_trades::WANDERING_TRADER_WATER_BOTTLE_EMERALD,
        0,
    )
    .expect("no predicate");
    let mut water = ItemStack::new(&vanilla_items::POTION);
    water.set(
        POTION_CONTENTS,
        PotionContents::empty().with_potion(&vanilla_potions::WATER),
    );
    let mut awkward = ItemStack::new(&vanilla_items::POTION);
    awkward.set(
        POTION_CONTENTS,
        PotionContents::empty().with_potion(&vanilla_potions::AWKWARD),
    );

    assert!(offer.satisfied_by(&water, &ItemStack::empty()));
    assert!(!offer.satisfied_by(&awkward, &ItemStack::empty()));
    assert!(!offer.satisfied_by(&ItemStack::new(&vanilla_items::POTION), &ItemStack::empty()));
}

#[test]
fn dyed_leather_comes_dyed() {
    init_vanilla_registry();
    for seed in 0..SEEDS {
        let offer = offer(
            &vanilla_villager_trades::LEATHERWORKER_1_EMERALD_DYED_LEATHER_CHESTPLATE,
            seed,
        )
        .expect("leather always dyes");
        assert!(offer.result().has(DYED_COLOR));
    }
}

#[test]
fn tipped_arrows_carry_a_tradeable_potion() {
    init_vanilla_registry();
    let tradeable = REGISTRY
        .potions
        .get_tag(&vanilla_potion_tags::PotionTag::TRADEABLE)
        .unwrap_or_default();
    for seed in 0..SEEDS {
        let offer = offer(
            &vanilla_villager_trades::FLETCHER_5_ARROW_AND_EMERALD_TIPPED_ARROW,
            seed,
        )
        .expect("no predicate");
        let contents = offer
            .result()
            .get(POTION_CONTENTS)
            .expect("a potion is set");
        let potion = contents.potion().expect("a registered potion");
        assert!(
            tradeable
                .iter()
                .any(|candidate| candidate.key == potion.value().key)
        );
        assert_eq!(offer.result().count(), 5);
    }
}

#[test]
fn suspicious_stew_carries_one_effect_in_seconds() {
    init_vanilla_registry();
    init_behaviors();
    for seed in 0..SEEDS {
        let offer = offer(
            &vanilla_villager_trades::FARMER_4_EMERALD_SUSPICIOUS_STEW,
            seed,
        )
        .expect("no predicate");
        let effects = offer
            .result()
            .get(SUSPICIOUS_STEW_EFFECTS)
            .expect("an effect is set");
        assert_eq!(effects.effects().len(), 1);
        let duration = effects.effects()[0].duration();
        // Every listed effect lasts 5 to 14 seconds; saturation is instantaneous.
        assert!(
            duration == 7 || (100..=280).contains(&duration),
            "{duration}"
        );
    }
}

fn emerald_offer() -> MerchantOffer {
    MerchantOffer::new(
        ItemCost::of(&vanilla_items::EMERALD, 10),
        None,
        ItemStack::new(&vanilla_items::BREAD),
        12,
        2,
        0.05,
    )
}

#[test]
fn demand_raises_the_price_and_unused_stock_lowers_it() {
    init_vanilla_registry();
    let mut offer = emerald_offer();
    for _ in 0..12 {
        offer.increase_uses();
    }
    offer.update_demand();
    assert_eq!(offer.demand(), 12);
    // 10 + floor(10 * 12 * 0.05).
    assert_eq!(offer.cost_a().count(), 16);

    offer.reset_uses();
    offer.update_demand();
    offer.update_demand();
    assert_eq!(offer.demand(), -12);
    assert_eq!(
        offer.cost_a().count(),
        10,
        "negative demand never discounts"
    );
}

#[test]
fn a_special_price_never_drops_below_one() {
    init_vanilla_registry();
    let mut offer = emerald_offer();
    offer.add_to_special_price_diff(-50);
    assert_eq!(offer.cost_a().count(), 1);
    assert!(offer.satisfied_by(
        &ItemStack::with_count(&vanilla_items::EMERALD, 1),
        &ItemStack::empty()
    ));
}

#[test]
fn taking_an_offer_charges_the_current_price() {
    init_vanilla_registry();
    let mut offer = emerald_offer();
    offer.add_to_special_price_diff(-3);
    let mut buy_a = ItemStack::with_count(&vanilla_items::EMERALD, 20);
    let mut buy_b = ItemStack::empty();
    assert!(offer.take(&mut buy_a, &mut buy_b));
    assert_eq!(buy_a.count(), 13);

    let mut short = ItemStack::with_count(&vanilla_items::EMERALD, 6);
    assert!(!offer.take(&mut short, &mut buy_b));
    assert_eq!(short.count(), 6);
}

#[test]
fn taking_an_offer_charges_both_payments() {
    init_vanilla_registry();
    let offer = MerchantOffer::new(
        ItemCost::of(&vanilla_items::EMERALD, 3),
        Some(ItemCost::of(&vanilla_items::BOOK, 1)),
        ItemStack::new(&vanilla_items::ENCHANTED_BOOK),
        12,
        2,
        0.05,
    );
    let mut buy_a = ItemStack::with_count(&vanilla_items::EMERALD, 5);
    let mut buy_b = ItemStack::with_count(&vanilla_items::BOOK, 4);

    assert!(offer.take(&mut buy_a, &mut buy_b));

    assert_eq!(buy_a.count(), 2);
    assert_eq!(buy_b.count(), 3, "the second payment is paid too");
}

#[test]
fn an_unwanted_second_payment_blocks_the_offer() {
    init_vanilla_registry();
    let offer = emerald_offer();
    assert!(!offer.satisfied_by(
        &ItemStack::with_count(&vanilla_items::EMERALD, 10),
        &ItemStack::new(&vanilla_items::DIRT)
    ));
}

#[test]
fn the_hinted_offer_wins_only_when_paid_for() {
    init_vanilla_registry();
    let offers = [
        emerald_offer(),
        MerchantOffer::new(
            ItemCost::of(&vanilla_items::EMERALD, 1),
            None,
            ItemStack::new(&vanilla_items::APPLE),
            12,
            1,
            0.05,
        ),
    ]
    .into_iter()
    .collect::<MerchantOffers>();
    let ten = ItemStack::with_count(&vanilla_items::EMERALD, 10);
    let one = ItemStack::with_count(&vanilla_items::EMERALD, 1);

    assert_eq!(offers.get_recipe_for(&ten, &ItemStack::empty(), 1), Some(1));
    assert_eq!(offers.get_recipe_for(&ten, &ItemStack::empty(), 0), Some(0));
    assert_eq!(offers.get_recipe_for(&one, &ItemStack::empty(), 0), Some(1));
    // Vanilla ignores a hint of zero, so a payment for nothing else finds the first.
    assert_eq!(offers.get_recipe_for(&one, &ItemStack::empty(), 1), Some(1));
}

#[test]
fn offers_survive_saving() {
    init_vanilla_registry();
    let mut offer = MerchantOffer::new(
        ItemCost::of(&vanilla_items::EMERALD, 5),
        Some(ItemCost::of(&vanilla_items::BOOK, 1)),
        ItemStack::new(&vanilla_items::ENCHANTED_BOOK),
        12,
        3,
        0.2,
    );
    offer.increase_uses();
    offer.update_demand();
    offer.set_special_price_diff(-2);
    let offers = [offer, emerald_offer()]
        .into_iter()
        .collect::<MerchantOffers>();

    let mut bytes = Vec::new();
    BaseNbt::new("", offers.to_nbt()).write(&mut bytes);
    let nbt = read(&mut Cursor::new(&bytes[..]))
        .expect("valid nbt")
        .unwrap();
    let loaded = MerchantOffers::from_nbt(&nbt.as_compound()).expect("decodes");
    assert_eq!(loaded, offers);
}

#[test]
fn a_missing_offer_list_loads_empty() {
    init_vanilla_registry();
    let mut bytes = Vec::new();
    BaseNbt::new("", NbtCompound::new()).write(&mut bytes);
    let nbt = read(&mut Cursor::new(&bytes[..]))
        .expect("valid nbt")
        .unwrap();
    assert_eq!(
        MerchantOffers::from_nbt(&nbt.as_compound()),
        Some(MerchantOffers::new())
    );
}

#[test]
fn an_offer_round_trips_through_the_network_codec() {
    init_vanilla_registry();
    let mut offer = emerald_offer();
    offer.set_to_out_of_stock();
    offer.set_special_price_diff(4);
    let mut bytes = Vec::new();
    offer.write(&mut bytes).expect("encodes");
    let decoded = MerchantOffer::read(&mut Cursor::new(&bytes[..])).expect("decodes");
    assert_eq!(decoded, offer);
}
