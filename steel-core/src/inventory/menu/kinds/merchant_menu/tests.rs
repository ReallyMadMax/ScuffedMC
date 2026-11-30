//! Trading through the merchant menu against a stand-in merchant.

use std::sync::{Arc, Weak};

use glam::DVec3;
use steel_registry::item_stack::ItemStack;
use steel_registry::items::Item;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::stat::{Stat, vanilla_stat_types};
use steel_registry::{init_vanilla_registry, sound_events, vanilla_custom_stats, vanilla_items};
use steel_utils::Downcast as _;
use steel_utils::locks::SyncMutex;

use super::{MerchantKind, merchant};
use crate::behavior::init_behaviors;
use crate::entity::Entity as _;
use crate::inventory::click::{Click, MouseButton};
use crate::inventory::container::Container as _;
use crate::inventory::menu::Menu;
use crate::player::Player;
use crate::test_support::{TestPlayerBuilder, TestWorld, fresh_test_world};
use crate::trading::{ItemCost, Merchant, MerchantOffer, MerchantOffers};

const PAYMENT1: usize = 0;
const PAYMENT2: usize = 1;
const RESULT: usize = 2;
/// Menu index of the first main-inventory slot (player inventory index 9).
const FIRST_MAIN_SLOT: usize = 3;
const FIRST_MAIN_INVENTORY_INDEX: usize = 9;
/// Menu index of the first hotbar slot.
const FIRST_HOTBAR_SLOT: usize = 30;
const BREAD_PRICE: i32 = 10;

/// A merchant with fixed offers that records its trades.
struct TestMerchant {
    offers: SyncMutex<MerchantOffers>,
    trading_player: SyncMutex<Option<Weak<Player>>>,
    trades: SyncMutex<Vec<usize>>,
}

impl TestMerchant {
    fn new(offers: impl IntoIterator<Item = MerchantOffer>) -> Arc<Self> {
        Arc::new(Self {
            offers: SyncMutex::new(offers.into_iter().collect()),
            trading_player: SyncMutex::new(None),
            trades: SyncMutex::new(Vec::new()),
        })
    }
}

impl Merchant for TestMerchant {
    fn trading_player(&self) -> Option<Arc<Player>> {
        self.trading_player.lock().as_ref().and_then(Weak::upgrade)
    }

    fn set_trading_player(&self, player: Option<&Arc<Player>>) {
        *self.trading_player.lock() = player.map(Arc::downgrade);
    }

    fn with_offers(&self, f: &mut dyn FnMut(&mut MerchantOffers)) {
        f(&mut self.offers.lock());
    }

    fn notify_trade(&self, offer_index: usize) {
        if let Some(offer) = self.offers.lock().get_mut(offer_index) {
            offer.increase_uses();
        }
        self.trades.lock().push(offer_index);
    }

    fn notify_trade_updated(&self, _item: &ItemStack) {}

    fn merchant_level(&self) -> i32 {
        1
    }

    fn villager_xp(&self) -> i32 {
        0
    }

    fn show_progress_bar(&self) -> bool {
        true
    }

    fn notify_trade_sound(&self) -> SoundEventRef {
        &sound_events::ENTITY_VILLAGER_YES
    }

    fn still_valid(&self, player: &Player) -> bool {
        self.trading_player()
            .is_some_and(|trading| trading.id() == player.id())
    }
}

fn offer(cost: &'static Item, price: i32, result: &'static Item) -> MerchantOffer {
    MerchantOffer::new(
        ItemCost::of(cost, price),
        None,
        ItemStack::new(result),
        12,
        2,
        0.05,
    )
}

fn bread_offer() -> MerchantOffer {
    offer(&vanilla_items::EMERALD, BREAD_PRICE, &vanilla_items::BREAD)
}

struct Fixture {
    _world: TestWorld,
    player: Arc<Player>,
    merchant: Arc<TestMerchant>,
    menu: Menu,
}

fn fixture(key: &'static str, offers: impl IntoIterator<Item = MerchantOffer>) -> Fixture {
    init_vanilla_registry();
    init_behaviors();
    let world = fresh_test_world(key);
    let player = TestPlayerBuilder::new(Arc::clone(&world.world), "Trader", 1).build();
    player.base().set_position_local(DVec3::new(0.5, 64.0, 0.5));
    let test_merchant = TestMerchant::new(offers);
    test_merchant.set_trading_player(Some(&player));
    let shared: Arc<dyn Merchant> = Arc::<TestMerchant>::clone(&test_merchant);
    let menu = merchant(Arc::clone(&player.inventory), 1, shared);
    Fixture {
        _world: world,
        player,
        merchant: test_merchant,
        menu,
    }
}

fn kind(menu: &Menu) -> &MerchantKind {
    menu.kind()
        .downcast_ref::<MerchantKind>()
        .expect("the merchant builder creates a merchant menu")
}

fn payment(menu: &Menu, slot: usize) -> ItemStack {
    kind(menu).payment_container.lock().get_item(slot).clone()
}

fn result(menu: &Menu) -> ItemStack {
    kind(menu).result_container.lock().get_item(0).clone()
}

/// Puts `stack` into the first payment slot with the cursor.
fn pay(fixture: &mut Fixture, stack: ItemStack) {
    fixture.menu.behavior_mut().carried_mut().clone_from(&stack);
    pick_up(fixture, PAYMENT1);
}

fn pick_up(fixture: &mut Fixture, slot: usize) {
    fixture.menu.clicked(
        Click::Pickup {
            slot,
            button: MouseButton::Left,
        },
        &fixture.player,
    );
}

fn custom_stat(player: &Player, stat: Stat) -> i32 {
    player
        .stats()
        .into_iter()
        .find_map(|(awarded, count)| (awarded == stat).then_some(count))
        .unwrap_or(0)
}

fn inventory_count(player: &Player, item: &'static Item) -> i32 {
    let inventory = player.inventory.lock();
    (0..inventory.get_container_size())
        .map(|slot| inventory.get_item(slot))
        .filter(|stack| stack.is(item))
        .map(ItemStack::count)
        .sum()
}

#[test]
fn a_payment_shows_the_result_it_buys() {
    let mut fixture = fixture("merchant_menu_result", [bread_offer()]);
    pick_up(&mut fixture, PAYMENT1);
    fixture
        .menu
        .behavior_mut()
        .carried_mut()
        .clone_from(&ItemStack::with_count(
            &vanilla_items::EMERALD,
            BREAD_PRICE - 1,
        ));
    pick_up(&mut fixture, PAYMENT1);
    assert!(
        result(&fixture.menu).is_empty(),
        "nine emeralds buy nothing"
    );

    fixture
        .menu
        .behavior_mut()
        .carried_mut()
        .clone_from(&ItemStack::new(&vanilla_items::EMERALD));
    pick_up(&mut fixture, PAYMENT1);
    assert!(result(&fixture.menu).is(&vanilla_items::BREAD));
    assert_eq!(kind(&fixture.menu).future_xp(), 2);
}

#[test]
fn taking_the_result_pays_and_records_the_trade() {
    let mut fixture = fixture("merchant_menu_take", [bread_offer()]);
    pay(
        &mut fixture,
        ItemStack::with_count(&vanilla_items::EMERALD, BREAD_PRICE + 5),
    );
    assert_eq!(payment(&fixture.menu, PAYMENT1).count(), BREAD_PRICE + 5);

    pick_up(&mut fixture, RESULT);

    assert!(fixture.menu.behavior().carried().is(&vanilla_items::BREAD));
    assert_eq!(payment(&fixture.menu, PAYMENT1).count(), 5);
    assert_eq!(*fixture.merchant.trades.lock(), vec![0]);
    assert_eq!(fixture.merchant.offers.lock()[0].uses(), 1);
    let traded = vanilla_stat_types::CUSTOM.get(&vanilla_custom_stats::TRADED_WITH_VILLAGER);
    assert_eq!(custom_stat(&fixture.player, traded), 1);
    assert!(
        result(&fixture.menu).is_empty(),
        "five emeralds cannot buy another loaf"
    );
}

#[test]
fn a_payment_in_the_second_slot_still_pays() {
    let mut fixture = fixture("merchant_menu_swapped", [bread_offer()]);
    fixture
        .menu
        .behavior_mut()
        .carried_mut()
        .clone_from(&ItemStack::with_count(&vanilla_items::EMERALD, BREAD_PRICE));
    pick_up(&mut fixture, PAYMENT2);
    assert!(result(&fixture.menu).is(&vanilla_items::BREAD));

    pick_up(&mut fixture, RESULT);
    assert!(fixture.menu.behavior().carried().is(&vanilla_items::BREAD));
    assert!(payment(&fixture.menu, PAYMENT2).is_empty());
}

#[test]
fn an_out_of_stock_offer_shows_nothing() {
    let mut sold_out = bread_offer();
    sold_out.set_to_out_of_stock();
    let mut fixture = fixture("merchant_menu_out_of_stock", [sold_out]);
    pay(
        &mut fixture,
        ItemStack::with_count(&vanilla_items::EMERALD, BREAD_PRICE),
    );
    assert!(result(&fixture.menu).is_empty());
}

#[test]
fn shift_clicking_the_result_trades_until_the_payment_runs_out() {
    let mut fixture = fixture("merchant_menu_shift", [bread_offer()]);
    pay(
        &mut fixture,
        ItemStack::with_count(&vanilla_items::EMERALD, 3 * BREAD_PRICE + 4),
    );
    fixture
        .menu
        .clicked(Click::QuickMove { slot: RESULT }, &fixture.player);

    assert_eq!(inventory_count(&fixture.player, &vanilla_items::BREAD), 3);
    assert_eq!(payment(&fixture.menu, PAYMENT1).count(), 4);
    assert_eq!(fixture.merchant.trades.lock().len(), 3);
}

#[test]
fn selecting_a_trade_moves_its_payment_in_and_the_old_one_out() {
    let mut fixture = fixture(
        "merchant_menu_select",
        [
            bread_offer(),
            offer(&vanilla_items::WHEAT, 20, &vanilla_items::EMERALD),
        ],
    );
    pay(
        &mut fixture,
        ItemStack::with_count(&vanilla_items::EMERALD, BREAD_PRICE),
    );
    fixture.player.inventory.lock().set_item(
        FIRST_MAIN_INVENTORY_INDEX + 1,
        ItemStack::with_count(&vanilla_items::WHEAT, 30),
    );

    let player = Arc::clone(&fixture.player);
    fixture
        .menu
        .with_locked_kind(&player, |kind, behavior, guard| {
            kind.downcast_mut::<MerchantKind>()
                .expect("merchant menu")
                .select_trade(behavior, guard, 1);
        });

    let wheat = payment(&fixture.menu, PAYMENT1);
    assert!(wheat.is(&vanilla_items::WHEAT));
    assert_eq!(wheat.count(), 30);
    assert_eq!(
        inventory_count(&fixture.player, &vanilla_items::EMERALD),
        BREAD_PRICE
    );
    assert!(result(&fixture.menu).is(&vanilla_items::EMERALD));
}

#[test]
fn shift_clicking_from_the_inventory_skips_the_payment_slots() {
    let mut fixture = fixture("merchant_menu_inventory_shift", [bread_offer()]);
    fixture.player.inventory.lock().set_item(
        FIRST_MAIN_INVENTORY_INDEX,
        ItemStack::with_count(&vanilla_items::EMERALD, BREAD_PRICE),
    );
    fixture.menu.clicked(
        Click::QuickMove {
            slot: FIRST_MAIN_SLOT,
        },
        &fixture.player,
    );

    assert!(payment(&fixture.menu, PAYMENT1).is_empty());
    let hotbar = fixture.menu.behavior().slots()[FIRST_HOTBAR_SLOT]
        .get_item(
            &fixture
                .menu
                .behavior()
                .lock_all_containers()
                .expect("lockable"),
        )
        .clone();
    assert!(hotbar.is(&vanilla_items::EMERALD));
}

#[test]
fn closing_returns_the_payments_and_ends_the_session() {
    let mut fixture = fixture("merchant_menu_close", [bread_offer()]);
    pay(
        &mut fixture,
        ItemStack::with_count(&vanilla_items::EMERALD, 7),
    );
    let player = Arc::clone(&fixture.player);
    fixture.menu.removed(&player);

    assert_eq!(inventory_count(&fixture.player, &vanilla_items::EMERALD), 7);
    assert!(fixture.merchant.trading_player().is_none());
}
