//! Trading, despawning, drinking, wandering and saving.

use std::io::Cursor;
use std::sync::Arc;

use simdnbt::borrow::read_compound as read_borrowed_compound;
use simdnbt::owned::NbtCompound;
use steel_registry::item_stack::ItemStack;
use steel_registry::{vanilla_entities, vanilla_items, vanilla_mob_effects, vanilla_world_clocks};
use steel_utils::{BlockPos, Downcast as _};

use super::{field, hold, interact, on_floor, spawn_player, spawn_trader, tick, tick_until};
use crate::behavior::InteractionResult;
use crate::entity::entities::WanderingTraderEntity;
use crate::entity::entities::mobs::npc::AbstractVillager as _;
use crate::entity::{AgeableMob as _, Entity as _, LivingEntity as _, next_entity_id};
use crate::inventory::menu::kinds::MerchantKind;
use crate::player::Player;
use crate::trading::Merchant as _;

/// Vanilla `updateTrades`: two buying, two uncommon and five common offers.
const OFFER_COUNT: usize = 9;
/// Overworld clock ticks at midnight and noon.
const MIDNIGHT_TICKS: i64 = 18_000;
const NOON_TICKS: i64 = 6_000;
/// A potion takes 32 ticks to drink; many times that for the goal to start.
const DRINK_TICKS: usize = 400;
const WANDER_TICKS: usize = 1_200;

fn has_merchant_menu(player: &Player) -> bool {
    player
        .with_open_menu(|menu| menu.kind().downcast_ref::<MerchantKind>().is_some())
        .unwrap_or(false)
}

#[test]
fn right_clicking_opens_the_rolled_offers() {
    let fixture = field("wandering_trader_trade");
    let world = &fixture.world;
    let trader = spawn_trader(world, on_floor(8.5, 8.5));
    let player = spawn_player(world, on_floor(9.5, 8.5));

    assert_eq!(interact(&player, &trader), InteractionResult::SuccessServer);

    assert!(has_merchant_menu(&player));
    assert!(
        trader
            .trading_player()
            .is_some_and(|trading| trading.id() == player.id())
    );
    let mut offers = 0;
    trader.with_offers(&mut |rolled| offers = rolled.len());
    assert_eq!(offers, OFFER_COUNT);
    // The first two buy goods for emeralds.
    trader.with_offers(&mut |rolled| {
        assert!(rolled[0].result().is(&vanilla_items::EMERALD));
        assert!(rolled[1].result().is(&vanilla_items::EMERALD));
    });
}

#[test]
fn a_villager_spawn_egg_does_not_trade() {
    let fixture = field("wandering_trader_spawn_egg");
    let world = &fixture.world;
    let trader = spawn_trader(world, on_floor(8.5, 8.5));
    let player = spawn_player(world, on_floor(9.5, 8.5));
    hold(&player, ItemStack::new(&vanilla_items::VILLAGER_SPAWN_EGG));

    let _ = interact(&player, &trader);

    assert!(!has_merchant_menu(&player));
    assert!(trader.trading_player().is_none());
}

#[test]
fn the_despawn_delay_counts_down_while_not_trading() {
    let fixture = field("wandering_trader_despawn");
    let world = &fixture.world;
    let trader = spawn_trader(world, on_floor(8.5, 8.5));
    trader.set_despawn_delay(3);

    tick(world, &trader);
    assert_eq!(trader.despawn_delay(), 2);
    let player = spawn_player(world, on_floor(9.5, 8.5));
    assert_eq!(interact(&player, &trader), InteractionResult::SuccessServer);
    for _ in 0..5 {
        tick(world, &trader);
    }
    assert_eq!(trader.despawn_delay(), 2, "a trading trader stays");
    assert!(!trader.is_removed());

    player.close_container();
    assert!(trader.trading_player().is_none());
    tick(world, &trader);
    tick(world, &trader);
    assert!(trader.is_removed());
}

#[test]
fn a_zero_despawn_delay_never_despawns() {
    let fixture = field("wandering_trader_no_despawn");
    let world = &fixture.world;
    let trader = spawn_trader(world, on_floor(8.5, 8.5));
    for _ in 0..20 {
        tick(world, &trader);
    }
    assert!(!trader.is_removed());
    assert_eq!(trader.despawn_delay(), 0);
}

#[test]
fn it_drinks_invisibility_at_night_and_milk_by_day() {
    let fixture = field("wandering_trader_drinks");
    let world = &fixture.world;
    world.set_clock_total_ticks(&vanilla_world_clocks::OVERWORLD, MIDNIGHT_TICKS);
    let trader = spawn_trader(world, on_floor(8.5, 8.5));
    assert!(world.is_dark_outside());

    assert!(
        tick_until(world, &trader, DRINK_TICKS, || trader
            .has_mob_effect(vanilla_mob_effects::INVISIBILITY)),
        "the trader drinks invisibility in the dark"
    );
    assert!(tick_until(world, &trader, DRINK_TICKS, || trader.is_invisible()));

    world.set_clock_total_ticks(&vanilla_world_clocks::OVERWORLD, NOON_TICKS);
    assert!(world.is_bright_outside());
    assert!(
        tick_until(world, &trader, DRINK_TICKS, || !trader
            .has_mob_effect(vanilla_mob_effects::INVISIBILITY)),
        "milk clears invisibility by day"
    );
}

#[test]
fn it_wanders_towards_its_target() {
    let fixture = field("wandering_trader_wander");
    let world = &fixture.world;
    let trader = spawn_trader(world, on_floor(-8.5, -8.5));
    let target = BlockPos::new(20, 64, 20);
    trader.set_wander_target(Some(target));

    assert!(
        tick_until(world, &trader, WANDER_TICKS, || trader
            .position()
            .distance(target.get_bottom_center())
            <= 3.0),
        "the trader walks to its wander target"
    );
    assert!(
        tick_until(world, &trader, WANDER_TICKS, || trader
            .wander_target()
            .is_none()),
        "arriving clears the target"
    );
}

#[test]
fn a_wandering_trader_saves_its_offers_delay_and_target() {
    let fixture = field("wandering_trader_saving");
    let world = &fixture.world;
    let trader = spawn_trader(world, on_floor(8.5, 8.5));
    trader.set_despawn_delay(1234);
    trader.set_wander_target(Some(BlockPos::new(3, 64, -7)));
    let mut rolled = None;
    trader.with_offers(&mut |offers| rolled = Some(offers.clone()));
    trader.set_age(-500);

    let mut nbt = NbtCompound::new();
    trader.save_persistent_living_data(&mut nbt);
    trader.save_additional(&mut nbt);
    let mut bytes = Vec::new();
    nbt.write(&mut bytes);
    let borrowed = read_borrowed_compound(&mut Cursor::new(&bytes))
        .unwrap_or_else(|error| panic!("test nbt should reborrow: {error}"));
    let loaded = WanderingTraderEntity::new(
        &vanilla_entities::WANDERING_TRADER,
        next_entity_id(),
        trader.position(),
        Arc::downgrade(world),
    );
    loaded.load_persistent_living_data((&borrowed).into());
    loaded.load_additional((&borrowed).into());

    assert_eq!(loaded.despawn_delay(), 1234);
    assert_eq!(loaded.wander_target(), Some(BlockPos::new(3, 64, -7)));
    assert!(loaded.abstract_villager_base().has_offers());
    let mut reloaded = None;
    loaded.with_offers(&mut |offers| reloaded = Some(offers.clone()));
    assert_eq!(reloaded, rolled);
    assert_eq!(loaded.get_age(), 0, "a loaded trader is never a baby");
}
