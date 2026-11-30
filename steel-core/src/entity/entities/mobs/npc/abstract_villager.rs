//! Vanilla `AbstractVillager`: the shared merchant body of villagers and wandering
//! traders, with its offers, its trading partner and an eight-slot inventory
//! (vanilla `InventoryCarrier`).

use std::sync::{Arc, Weak};

use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::{NbtCompound, NbtList, NbtTag};
use steel_protocol::packets::game::CTakeItemEntity;
use steel_registry::item_stack::ItemStack;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::{sound_events, vanilla_entities};
use steel_utils::locks::{IntoShared as _, Shared, SyncMutex};
use steel_utils::{ChunkPos, Downcast as _};
use text_components::TextComponent;

use crate::entity::entities::{ExperienceOrbEntity, ItemEntity};
use crate::entity::{
    AgeableMob, Entity, LivingEntity, RemovalReason, SharedEntity, entity_loot_ref, next_entity_id,
};
use crate::inventory::container::{Container as _, SimpleContainer};
use crate::inventory::menu::kinds::{MerchantKind, merchant};
use crate::loot::LootContext;
use crate::player::Player;
use crate::trading::{Merchant, MerchantOffer, MerchantOffers, TradeSet};
use crate::world::World;

/// Vanilla `AbstractVillager.inventory` size.
pub const INVENTORY_SIZE: usize = 8;
/// Vanilla `InventoryCarrier.TAG_INVENTORY`.
const INVENTORY_TAG: &str = "Inventory";
const OFFERS_TAG: &str = "Offers";
/// Vanilla `stillValid`'s trading reach, in blocks.
const TRADING_REACH: f64 = 4.0;
/// Vanilla `notifyTradeUpdated`: the yes/no sound waits this many ticks past the last.
const TRADE_UPDATED_SOUND_DELAY: i32 = 20;
/// Vanilla `rewardTradeXp`: a trade drops `3 + nextInt(4)` experience.
pub const TRADE_XP_BASE: i32 = 3;
pub const TRADE_XP_SPREAD: i32 = 4;
/// Vanilla drops trade experience half a block above the merchant's feet.
const TRADE_XP_HEIGHT: f64 = 0.5;

/// The state every [`AbstractVillager`] keeps.
pub struct AbstractVillagerBase {
    trading_player: SyncMutex<Option<Weak<Player>>>,
    /// Vanilla `offers`: rolled on first use.
    offers: SyncMutex<Option<MerchantOffers>>,
    inventory: Shared<SimpleContainer>,
}

impl Default for AbstractVillagerBase {
    fn default() -> Self {
        Self::new()
    }
}

impl AbstractVillagerBase {
    /// No trading partner, no offers yet and an empty inventory.
    #[must_use]
    pub fn new() -> Self {
        Self {
            trading_player: SyncMutex::new(None),
            offers: SyncMutex::new(None),
            inventory: SimpleContainer::new(INVENTORY_SIZE).into_shared(),
        }
    }

    /// The merchant's inventory (vanilla `getInventory`).
    #[must_use]
    pub const fn inventory(&self) -> &Shared<SimpleContainer> {
        &self.inventory
    }

    /// Replaces the offers; `None` rerolls them on next use.
    pub fn set_offers(&self, offers: Option<MerchantOffers>) {
        *self.offers.lock() = offers;
    }

    /// Whether offers were rolled or loaded.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn has_offers(&self) -> bool {
        self.offers.lock().is_some()
    }
}

/// Vanilla `AbstractVillager`. Implementors get [`Merchant`] for free.
pub(crate) trait AbstractVillager: AgeableMob {
    /// The shared merchant state.
    fn abstract_villager_base(&self) -> &AbstractVillagerBase;

    /// Vanilla `DATA_UNHAPPY_COUNTER`: ticks left of head shaking.
    fn unhappy_counter(&self) -> i32;

    /// Sets the head-shaking ticks.
    fn set_unhappy_counter(&self, value: i32);

    /// Vanilla `updateTrades`: adds the offers of the merchant's current tier.
    fn update_trades(&self, world: &Arc<World>, offers: &mut MerchantOffers);

    /// Vanilla `rewardTradeXp`.
    fn reward_trade_xp(&self, offer: &MerchantOffer);

    /// Vanilla `getVillagerXp`.
    fn villager_xp(&self) -> i32 {
        0
    }

    /// The level vanilla passes to `openTradingScreen`.
    fn merchant_level(&self) -> i32;

    /// Vanilla `showProgressBar`.
    fn show_progress_bar(&self) -> bool {
        true
    }

    /// Vanilla `canRestock`.
    fn can_restock(&self) -> bool {
        false
    }

    /// Vanilla `getNotifyTradeSound`.
    fn notify_trade_sound(&self) -> SoundEventRef {
        &sound_events::ENTITY_VILLAGER_YES
    }

    /// Vanilla `getTradeUpdatedSound`.
    fn trade_updated_sound(&self, valid_trade: bool) -> SoundEventRef {
        if valid_trade {
            &sound_events::ENTITY_VILLAGER_YES
        } else {
            &sound_events::ENTITY_VILLAGER_NO
        }
    }

    /// Runs when a trading session ends (vanilla `stopTrading` overrides).
    fn on_stop_trading(&self) {}

    /// The player currently trading, if still online.
    fn villager_trading_player(&self) -> Option<Arc<Player>> {
        self.abstract_villager_base()
            .trading_player
            .lock()
            .as_ref()
            .and_then(Weak::upgrade)
    }

    /// Vanilla `isTrading`.
    fn is_trading(&self) -> bool {
        self.villager_trading_player().is_some()
    }

    /// Vanilla `stopTrading`.
    fn stop_trading(&self) {
        set_trading_player(self, None);
    }

    /// Runs `f` on the offers, rolling them first (vanilla `getOffers`). `None` when
    /// the merchant is not in a world.
    fn with_villager_offers<R>(&self, f: impl FnOnce(&mut MerchantOffers) -> R) -> Option<R>
    where
        Self: Sized,
    {
        let world = self.level()?;
        let mut offers = self.abstract_villager_base().offers.lock();
        let offers = offers.get_or_insert_with(|| {
            let mut offers = MerchantOffers::new();
            self.update_trades(&world, &mut offers);
            offers
        });
        Some(f(offers))
    }

    /// Vanilla `addOffersFromTradeSet`: rolls `set` from its world random sequence.
    fn add_offers_from_trade_set(&self, world: &World, offers: &mut MerchantOffers, set: &TradeSet)
    where
        Self: Sized,
    {
        let entity = entity_loot_ref(self, None);
        let result = world.with_random_sequence(set.random_sequence.as_ref(), |rng| {
            let mut ctx = LootContext::new(rng)
                .with_world(world)
                .with_origin(self.position())
                .with_this_entity(entity)
                .with_additional_cost_component_allowed();
            set.add_offers(&mut ctx, offers);
            Ok(())
        });
        if let Err(error) = result {
            log::debug!("could not roll trade set {}: {error}", set.key);
        }
    }

    /// Vanilla `rewardTradeXp`'s orb: `value` experience half a block up.
    fn drop_trade_experience(&self, value: i32) {
        let Some(world) = self.level() else {
            return;
        };
        let position = self.position();
        let orb = ExperienceOrbEntity::with_value(
            &vanilla_entities::EXPERIENCE_ORB,
            next_entity_id(),
            glam::DVec3::new(position.x, position.y + TRADE_XP_HEIGHT, position.z),
            value,
            Arc::downgrade(&world),
        );
        if let Err(error) = world.try_add_entity(Arc::new(orb)) {
            log::debug!("failed to add trade experience: {error}");
        }
    }

    /// Vanilla `Merchant.openTradingScreen`: opens the merchant menu, which sends the
    /// offers once open.
    fn open_trading_screen(&self, player: &Player, title: TextComponent) {
        let Some(world) = self.level() else {
            return;
        };
        let Some(entity) = world.get_entity_by_id(self.id()) else {
            return;
        };
        let Some(handle) = EntityMerchant::new(entity) else {
            return;
        };
        let inventory = Arc::clone(&player.inventory);
        let handle: Arc<dyn Merchant> = Arc::new(handle);
        player.open_menu(title, move |context| {
            merchant(inventory, context.container_id, handle)
        });
    }

    /// Vanilla `addAdditionalSaveData`'s merchant part: rolled offers and inventory.
    fn save_abstract_villager(&self, nbt: &mut NbtCompound) {
        if let Some(offers) = self.abstract_villager_base().offers.lock().as_ref() {
            nbt.insert(OFFERS_TAG, offers.to_nbt());
        }
        let items = self
            .abstract_villager_base()
            .inventory
            .lock()
            .items()
            .iter()
            .filter(|stack| !stack.is_empty())
            .map(|stack| match stack.to_nbt_tag_ref() {
                NbtTag::Compound(compound) => compound,
                _ => NbtCompound::new(),
            })
            .collect::<Vec<_>>();
        nbt.insert(INVENTORY_TAG, NbtList::Compound(items));
    }

    /// Vanilla `readAdditionalSaveData`'s merchant part.
    fn load_abstract_villager(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        let offers = nbt
            .compound(OFFERS_TAG)
            .and_then(|offers| MerchantOffers::from_nbt(&offers));
        self.abstract_villager_base().set_offers(offers);
        let Some(items) = nbt.list(INVENTORY_TAG).and_then(|list| list.compounds()) else {
            return;
        };
        let mut inventory = self.abstract_villager_base().inventory.lock();
        inventory.clear_content();
        for item in items {
            if let Some(mut stack) = ItemStack::from_borrowed_compound(&item) {
                inventory.add(&mut stack);
            }
        }
    }

    /// Vanilla `SimpleContainer.canAddItem`.
    fn can_add_to_inventory(&self, stack: &ItemStack) -> bool {
        self.abstract_villager_base()
            .inventory
            .lock()
            .items()
            .iter()
            .any(|target| {
                target.is_empty()
                    || (ItemStack::is_same_item_same_components(target, stack)
                        && target.count() < target.max_stack_size())
            })
    }

    /// Vanilla `InventoryCarrier.pickUpItem` once `wantsToPickUp` passed: moves as much
    /// of the item as fits.
    // TODO(advancements): vanilla calls `onItemPickup` first, which fires the
    // `thrown_item_picked_up_by_entity` criterion.
    fn pick_up_into_inventory(&self, world: &World, item_entity: &ItemEntity) {
        let stack = item_entity.get_item();
        if !self.can_add_to_inventory(&stack) {
            return;
        }
        let count = stack.count();
        let mut remainder = stack;
        self.abstract_villager_base()
            .inventory
            .lock()
            .add(&mut remainder);
        world.broadcast_to_nearby(
            ChunkPos::from_entity_pos(item_entity.position()),
            CTakeItemEntity::new(item_entity.id(), self.id(), count - remainder.count()),
            None,
        );
        if remainder.is_empty() {
            item_entity.set_removed(RemovalReason::Discarded);
        } else {
            item_entity.set_item(remainder);
        }
    }
}

/// Vanilla `AbstractVillager.setTradingPlayer`; ending a session runs
/// [`AbstractVillager::on_stop_trading`].
fn set_trading_player<V: AbstractVillager + ?Sized>(villager: &V, player: Option<&Arc<Player>>) {
    let was_trading = villager.villager_trading_player().is_some();
    *villager.abstract_villager_base().trading_player.lock() = player.map(Arc::downgrade);
    if was_trading && player.is_none() {
        villager.on_stop_trading();
    }
}

impl<V: AbstractVillager + Sized> Merchant for V {
    fn trading_player(&self) -> Option<Arc<Player>> {
        self.villager_trading_player()
    }

    fn set_trading_player(&self, player: Option<&Arc<Player>>) {
        set_trading_player(self, player);
    }

    fn with_offers(&self, f: &mut dyn FnMut(&mut MerchantOffers)) {
        let _ = self.with_villager_offers(|offers| f(offers));
    }

    /// Vanilla `AbstractVillager.notifyTrade`.
    // TODO: Trigger the `minecraft:villager_trade` advancement criterion once Steel
    // has criteria triggers.
    fn notify_trade(&self, offer_index: usize) {
        let offer = self.with_villager_offers(|offers| {
            offers.get_mut(offer_index).map(|offer| {
                offer.increase_uses();
                offer.clone()
            })
        });
        let Some(Some(offer)) = offer else {
            return;
        };
        self.reset_ambient_sound_time();
        self.reward_trade_xp(&offer);
    }

    fn notify_trade_updated(&self, item: &ItemStack) {
        let interval = self.ambient_sound_interval();
        if self.mob_base().ambient_sound_time() > -interval + TRADE_UPDATED_SOUND_DELAY {
            self.reset_ambient_sound_time();
            self.make_sound(Some(self.trade_updated_sound(!item.is_empty())));
        }
    }

    fn merchant_level(&self) -> i32 {
        AbstractVillager::merchant_level(self)
    }

    fn villager_xp(&self) -> i32 {
        AbstractVillager::villager_xp(self)
    }

    fn show_progress_bar(&self) -> bool {
        AbstractVillager::show_progress_bar(self)
    }

    fn notify_trade_sound(&self) -> SoundEventRef {
        AbstractVillager::notify_trade_sound(self)
    }

    fn can_restock(&self) -> bool {
        AbstractVillager::can_restock(self)
    }

    /// Vanilla `AbstractVillager.stillValid`.
    fn still_valid(&self, player: &Player) -> bool {
        self.villager_trading_player()
            .is_some_and(|trading| trading.id() == player.id())
            && LivingEntity::is_alive(self)
            && player.is_within_entity_interaction_range(self.bounding_box(), TRADING_REACH)
    }
}

/// A shared merchant entity, the `'static` handle the merchant menu holds.
pub struct EntityMerchant(SharedEntity);

impl EntityMerchant {
    /// Wraps `entity` when it is a merchant.
    #[must_use]
    pub fn new(entity: SharedEntity) -> Option<Self> {
        entity.as_merchant().is_some().then_some(Self(entity))
    }

    fn merchant(&self) -> &dyn Merchant {
        match self.0.as_merchant() {
            Some(merchant) => merchant,
            None => unreachable!("EntityMerchant only wraps merchants"),
        }
    }
}

impl Merchant for EntityMerchant {
    fn trading_player(&self) -> Option<Arc<Player>> {
        self.merchant().trading_player()
    }

    fn set_trading_player(&self, player: Option<&Arc<Player>>) {
        self.merchant().set_trading_player(player);
    }

    fn with_offers(&self, f: &mut dyn FnMut(&mut MerchantOffers)) {
        self.merchant().with_offers(f);
    }

    fn notify_trade(&self, offer_index: usize) {
        self.merchant().notify_trade(offer_index);
    }

    fn notify_trade_updated(&self, item: &ItemStack) {
        self.merchant().notify_trade_updated(item);
    }

    fn merchant_level(&self) -> i32 {
        self.merchant().merchant_level()
    }

    fn villager_xp(&self) -> i32 {
        self.merchant().villager_xp()
    }

    fn show_progress_bar(&self) -> bool {
        self.merchant().show_progress_bar()
    }

    fn notify_trade_sound(&self) -> SoundEventRef {
        self.merchant().notify_trade_sound()
    }

    fn can_restock(&self) -> bool {
        self.merchant().can_restock()
    }

    fn still_valid(&self, player: &Player) -> bool {
        self.merchant().still_valid(player)
    }
}

/// Vanilla `Villager.updateSpecialPrices`' menu half: refreshes the result of the
/// trading player's open merchant menu and resends the offers.
pub(crate) fn refresh_trading_menu(player: &Player) {
    player.with_open_menu(|menu| {
        let container_id = menu.container_id();
        menu.with_locked_kind(player, |kind, _behavior, guard| {
            if let Some(kind) = kind.downcast_mut::<MerchantKind>() {
                kind.update_sell_item(guard);
                kind.send_offers(container_id, player);
            }
        });
    });
}
