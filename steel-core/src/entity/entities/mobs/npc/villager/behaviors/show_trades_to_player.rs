//! Vanilla `ShowTradesToPlayer`.

use std::sync::Arc;

use steel_registry::item_stack::ItemStack;
use steel_registry::vanilla_entities;

use super::super::VillagerEntity;
use crate::entity::ai::brain::behavior::{Behavior, BehaviorContext, BehaviorHooks, EntityTracker};
use crate::entity::ai::brain::memory::{self, LivingEntityHandle, MemoryStatus};
use crate::entity::entities::mobs::npc::AbstractVillager as _;
use crate::entity::{AgeableMob, Entity as _, LivingEntity, Mob as _};
use crate::inventory::equipment::EquipmentSlot;
use crate::trading::MerchantOffer;

/// Vanilla `MAX_LOOK_TIME`: ticks the villager keeps showing trades.
const MAX_LOOK_TIME: i32 = 900;
/// Vanilla `STARTING_LOOK_TIME`: ticks the villager looks while showing nothing.
const STARTING_LOOK_TIME: i32 = 40;
/// Vanilla `displayCyclingItems`: ticks each shown item is held.
const DISPLAY_CYCLE_TICKS: i32 = 40;
/// Vanilla `checkExtraStartConditions`: the player must be within this squared
/// distance, in blocks.
const MAX_DISTANCE_SQR: f64 = 17.0;
/// Vanilla `clearHeldItem`: the main hand's drop chance once it holds nothing shown
/// (`Mob.DEFAULT_EQUIPMENT_DROP_CHANCE`).
const DEFAULT_EQUIPMENT_DROP_CHANCE: f32 = 0.085;
/// Vanilla `displayAsHeldItem`: a shown item never drops.
const DISPLAY_DROP_CHANCE: f32 = 0.0;

/// Holds up the results of the trades the interacting player can pay for with the item
/// in their hand, one after another (vanilla `ShowTradesToPlayer`).
///
/// Vanilla keeps the player's held stack itself and notices a change of item; Steel keeps
/// a copy, so a held stack used up in place also counts as a change.
pub struct ShowTradesToPlayer {
    player_item_stack: Option<ItemStack>,
    display_items: Vec<ItemStack>,
    cycle_counter: i32,
    display_index: usize,
    look_time: i32,
}

impl ShowTradesToPlayer {
    /// The behavior, which runs at most `min_duration..=max_duration` ticks.
    #[must_use]
    pub fn new(min_duration: i32, max_duration: i32) -> Behavior<Self> {
        Behavior::with_duration_range(
            vec![(memory::INTERACTION_TARGET.key(), MemoryStatus::ValuePresent)],
            min_duration,
            max_duration,
            Self {
                player_item_stack: None,
                display_items: Vec::new(),
                cycle_counter: 0,
                display_index: 0,
                look_time: 0,
            },
        )
    }

    fn find_items_to_display(&mut self, player: &dyn LivingEntity, villager: &VillagerEntity) {
        let mut current_player_item_stack = ItemStack::empty();
        player.with_equipment_slot(EquipmentSlot::MainHand, &mut |stack| {
            current_player_item_stack = stack.clone();
        });
        let changed = self
            .player_item_stack
            .as_ref()
            .is_none_or(|stack| !ItemStack::is_same_item(stack, &current_player_item_stack));
        if !changed {
            return;
        }
        self.display_items.clear();
        if !current_player_item_stack.is_empty() {
            self.update_display_items(villager, &current_player_item_stack);
            if let Some(first) = self.display_items.first() {
                self.look_time = MAX_LOOK_TIME;
                Self::display_as_held_item(villager, first.clone());
            }
        }
        self.player_item_stack = Some(current_player_item_stack);
    }

    fn update_display_items(&mut self, villager: &VillagerEntity, player_item_stack: &ItemStack) {
        let display_items = &mut self.display_items;
        let _ = villager.with_villager_offers(|offers| {
            display_items.extend(
                offers
                    .iter()
                    .filter(|offer| {
                        !offer.is_out_of_stock()
                            && Self::player_item_stack_matches_cost_of_offer(
                                player_item_stack,
                                offer,
                            )
                    })
                    .map(MerchantOffer::assemble),
            );
        });
    }

    fn player_item_stack_matches_cost_of_offer(
        player_item_stack: &ItemStack,
        offer: &MerchantOffer,
    ) -> bool {
        ItemStack::is_same_item(player_item_stack, &offer.cost_a())
            || ItemStack::is_same_item(player_item_stack, &offer.cost_b())
    }

    fn clear_held_item(body: &VillagerEntity) {
        Self::set_main_hand(body, ItemStack::empty());
        body.set_equipment_drop_chance(EquipmentSlot::MainHand, DEFAULT_EQUIPMENT_DROP_CHANCE);
    }

    fn display_as_held_item(body: &VillagerEntity, item_stack: ItemStack) {
        Self::set_main_hand(body, item_stack);
        body.set_equipment_drop_chance(EquipmentSlot::MainHand, DISPLAY_DROP_CHANCE);
    }

    /// Vanilla `setItemSlot(EquipmentSlot.MAINHAND, stack)`.
    fn set_main_hand(body: &VillagerEntity, item_stack: ItemStack) {
        let previous = body.equipment_in_slot(EquipmentSlot::MainHand);
        body.on_equip_item(EquipmentSlot::MainHand, &previous, &item_stack);
        body.living_base()
            .equipment()
            .lock()
            .set(EquipmentSlot::MainHand, item_stack);
    }

    fn look_at_target(body: &VillagerEntity) -> Option<LivingEntityHandle> {
        let brain = body.living_base().brain();
        let target = brain.get_memory(&memory::INTERACTION_TARGET)?;
        brain.set_memory(
            &memory::LOOK_TARGET,
            EntityTracker::new(Arc::clone(target.entity()), true).into(),
        );
        Some(target)
    }

    fn display_cycling_items(&mut self, villager: &VillagerEntity) {
        if self.display_items.len() < 2 {
            return;
        }
        self.cycle_counter += 1;
        if self.cycle_counter < DISPLAY_CYCLE_TICKS {
            return;
        }
        self.display_index += 1;
        self.cycle_counter = 0;
        if self.display_index > self.display_items.len() - 1 {
            self.display_index = 0;
        }
        Self::display_as_held_item(villager, self.display_items[self.display_index].clone());
    }
}

impl BehaviorHooks<VillagerEntity> for ShowTradesToPlayer {
    fn check_extra_start_conditions(&mut self, ctx: &BehaviorContext<'_, VillagerEntity>) -> bool {
        let body = ctx.body;
        let Some(target) = ctx.brain().get_memory(&memory::INTERACTION_TARGET) else {
            return false;
        };
        target.entity_type() == &vanilla_entities::PLAYER
            && LivingEntity::is_alive(body)
            && target.living().is_some_and(LivingEntity::is_alive)
            && !AgeableMob::is_baby(body)
            && body.distance_to_sqr(target.position()) <= MAX_DISTANCE_SQR
    }

    fn can_still_use(&mut self, ctx: &BehaviorContext<'_, VillagerEntity>) -> bool {
        self.check_extra_start_conditions(ctx)
            && self.look_time > 0
            && ctx.brain().has_memory_value(&memory::INTERACTION_TARGET)
    }

    fn start(&mut self, ctx: &BehaviorContext<'_, VillagerEntity>) {
        let _ = Self::look_at_target(ctx.body);
        self.cycle_counter = 0;
        self.display_index = 0;
        self.look_time = STARTING_LOOK_TIME;
    }

    fn tick(&mut self, ctx: &BehaviorContext<'_, VillagerEntity>) {
        let Some(target) = Self::look_at_target(ctx.body) else {
            return;
        };
        if let Some(player) = target.living() {
            self.find_items_to_display(player, ctx.body);
        }
        if self.display_items.is_empty() {
            Self::clear_held_item(ctx.body);
            self.look_time = self.look_time.min(STARTING_LOOK_TIME);
        } else {
            self.display_cycling_items(ctx.body);
        }
        self.look_time -= 1;
    }

    fn stop(&mut self, ctx: &BehaviorContext<'_, VillagerEntity>) {
        ctx.brain().erase_memory(&memory::INTERACTION_TARGET);
        Self::clear_held_item(ctx.body);
        self.player_item_stack = None;
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use steel_registry::item_stack::ItemStack;
    use steel_registry::items::ItemRef;
    use steel_registry::vanilla_items;
    use steel_utils::types::InteractionHand;

    use super::super::super::VillagerEntity;
    use super::super::test_fixture::{Fixture, TestVillager, handle, on_floor};
    use super::ShowTradesToPlayer;
    use crate::entity::ai::brain::behavior::{BehaviorControl, BehaviorStatus};
    use crate::entity::ai::brain::memory;
    use crate::entity::entities::mobs::npc::AbstractVillager as _;
    use crate::entity::{AgeableMob as _, Entity as _, Mob as _, SharedEntity};
    use crate::inventory::equipment::EquipmentSlot;
    use crate::player::Player;
    use crate::trading::{ItemCost, MerchantOffer, MerchantOffers};

    const MIN_DURATION: i32 = 400;
    const MAX_DURATION: i32 = 1600;
    /// Vanilla `ShowTradesToPlayer`: each item shows this long.
    const CYCLE_TICKS: usize = 40;

    struct Customer {
        fixture: Fixture,
        villager: TestVillager,
        player: Arc<Player>,
    }

    fn offer(cost: ItemRef, result: ItemRef) -> MerchantOffer {
        MerchantOffer::new(
            ItemCost::of(cost, 1),
            None,
            ItemStack::new(result),
            12,
            1,
            0.05,
        )
    }

    fn customer(key: &'static str, offers: Vec<MerchantOffer>) -> Customer {
        let fixture = Fixture::new(key);
        let villager = fixture.spawn_villager(on_floor(4.5, 8.5));
        let player = fixture.spawn_player(on_floor(6.5, 8.5));
        let mut merchant_offers = MerchantOffers::new();
        merchant_offers.extend(offers);
        villager
            .villager
            .abstract_villager_base()
            .set_offers(Some(merchant_offers));
        let player_entity: SharedEntity = Arc::<Player>::clone(&player);
        villager
            .brain()
            .set_memory(&memory::INTERACTION_TARGET, handle(&player_entity));
        Customer {
            fixture,
            villager,
            player,
        }
    }

    impl Customer {
        fn hold(&self, item: ItemRef) {
            self.player
                .inventory
                .lock()
                .set_item_in_hand(InteractionHand::MainHand, ItemStack::new(item));
        }

        fn shown(&self) -> ItemStack {
            self.villager
                .villager
                .equipment_in_slot(EquipmentSlot::MainHand)
        }

        fn tick(&self, behavior: &mut impl BehaviorControl<VillagerEntity>, ticks: usize) {
            for _ in 0..ticks {
                self.fixture.tick(&self.villager, behavior);
            }
        }
    }

    #[test]
    fn what_the_player_can_pay_for_is_shown_in_turn() {
        let customer = customer(
            "show_trades_cycle",
            vec![
                offer(&vanilla_items::EMERALD, &vanilla_items::BREAD),
                offer(&vanilla_items::WHEAT, &vanilla_items::EMERALD),
                offer(&vanilla_items::EMERALD, &vanilla_items::APPLE),
            ],
        );
        customer.hold(&vanilla_items::EMERALD);
        let mut behavior = ShowTradesToPlayer::new(MIN_DURATION, MAX_DURATION);

        assert!(
            customer
                .fixture
                .try_start(&customer.villager, &mut behavior)
        );
        assert!(
            customer
                .villager
                .brain()
                .has_memory_value(&memory::LOOK_TARGET)
        );
        customer.tick(&mut behavior, 1);
        assert!(customer.shown().is(&vanilla_items::BREAD));
        assert!(
            customer
                .villager
                .villager
                .equipment_drop_chance(EquipmentSlot::MainHand)
                <= 0.0
        );

        customer.tick(&mut behavior, CYCLE_TICKS);
        assert!(customer.shown().is(&vanilla_items::APPLE));
        customer.tick(&mut behavior, CYCLE_TICKS);
        assert!(
            customer.shown().is(&vanilla_items::BREAD),
            "the display wraps around"
        );
    }

    #[test]
    fn without_anything_to_show_the_villager_looks_away_after_two_seconds() {
        let customer = customer(
            "show_trades_nothing",
            vec![offer(&vanilla_items::EMERALD, &vanilla_items::BREAD)],
        );
        customer.hold(&vanilla_items::EMERALD);
        let mut behavior = ShowTradesToPlayer::new(MIN_DURATION, MAX_DURATION);
        assert!(
            customer
                .fixture
                .try_start(&customer.villager, &mut behavior)
        );
        customer.tick(&mut behavior, 1);
        assert!(customer.shown().is(&vanilla_items::BREAD));

        customer.hold(&vanilla_items::STICK);
        customer.tick(&mut behavior, 1);
        assert!(customer.shown().is_empty());
        assert!(
            customer
                .villager
                .villager
                .equipment_drop_chance(EquipmentSlot::MainHand)
                > 0.0
        );
        customer.tick(&mut behavior, CYCLE_TICKS);

        assert_eq!(behavior.status(), BehaviorStatus::Stopped);
        assert!(
            !customer
                .villager
                .brain()
                .has_memory_value(&memory::INTERACTION_TARGET)
        );
    }

    #[test]
    fn only_adults_show_trades_to_players_within_reach() {
        let customer = customer(
            "show_trades_reach",
            vec![offer(&vanilla_items::EMERALD, &vanilla_items::BREAD)],
        );
        let mut behavior = ShowTradesToPlayer::new(MIN_DURATION, MAX_DURATION);
        assert!(customer.player.try_set_position(on_floor(9.0, 8.5)).is_ok());
        assert!(
            !customer
                .fixture
                .try_start(&customer.villager, &mut behavior),
            "4.5 blocks away"
        );
        assert!(customer.player.try_set_position(on_floor(8.5, 8.5)).is_ok());
        assert!(
            customer
                .fixture
                .try_start(&customer.villager, &mut behavior)
        );
        behavior.do_stop(&customer.fixture.ctx(&customer.villager));

        let villager = &customer.villager.villager;
        villager.set_age(villager.get_baby_start_age());
        let player_entity: SharedEntity = Arc::<Player>::clone(&customer.player);
        customer
            .villager
            .brain()
            .set_memory(&memory::INTERACTION_TARGET, handle(&player_entity));
        assert!(
            !customer
                .fixture
                .try_start(&customer.villager, &mut behavior),
            "a baby"
        );
    }
}
