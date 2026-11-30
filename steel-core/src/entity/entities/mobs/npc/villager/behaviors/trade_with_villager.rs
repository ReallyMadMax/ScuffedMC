//! Vanilla `TradeWithVillager`.

use std::ptr;
use std::sync::Arc;

use steel_registry::data_components::vanilla_components::VILLAGER_FOOD;
use steel_registry::item_stack::ItemStack;
use steel_registry::items::ItemRef;
use steel_registry::{vanilla_entities, vanilla_items, vanilla_villager_professions};
use steel_utils::Downcast as _;

use super::super::VillagerEntity;
use super::super::ai::VillagerAi;
use crate::entity::ai::brain::behavior::{Behavior, BehaviorContext, BehaviorHooks, BehaviorUtils};
use crate::entity::ai::brain::memory::{self, MemoryStatus};
use crate::entity::entities::mobs::npc::AbstractVillager as _;
use crate::entity::{Entity as _, LivingEntity as _, SharedEntity};
use crate::inventory::container::Container as _;

/// Vanilla `lockGazeAndWalkToEachOther` arguments.
const SPEED_MODIFIER: f32 = 0.5;
const CLOSE_ENOUGH_DISTANCE: i32 = 2;
/// Vanilla `tick`: villagers trade within this squared distance, in blocks.
const TRADING_DISTANCE_SQR: f64 = 5.0;
/// Vanilla `throwHalfStack`: of a stack at most half full, a villager keeps this many.
const KEPT_STACK_COUNT: i32 = 24;

/// Gossips with a nearby villager and throws it food, wheat and the items its
/// profession wants (vanilla `TradeWithVillager`).
pub struct TradeWithVillager {
    /// Vanilla `trades`: what the partner wants and this villager does not.
    trades: Vec<ItemRef>,
}

impl TradeWithVillager {
    /// The behavior, which runs at most [`Behavior::DEFAULT_DURATION`] ticks.
    #[must_use]
    pub fn new() -> Behavior<Self> {
        Behavior::new(
            vec![
                (memory::INTERACTION_TARGET.key(), MemoryStatus::ValuePresent),
                (
                    memory::NEAREST_VISIBLE_LIVING_ENTITIES.key(),
                    MemoryStatus::ValuePresent,
                ),
            ],
            Self { trades: Vec::new() },
        )
    }

    /// The remembered partner, if it is a villager.
    fn target(body: &VillagerEntity) -> Option<SharedEntity> {
        let target = body
            .living_base()
            .brain()
            .get_memory(&memory::INTERACTION_TARGET)?;
        let target = Arc::clone(target.entity());
        target
            .downcast_ref::<VillagerEntity>()
            .is_some()
            .then_some(target)
    }

    fn figure_out_what_i_am_willing_to_trade(
        body: &VillagerEntity,
        target: &VillagerEntity,
    ) -> Vec<ItemRef> {
        let self_items: Vec<ItemRef> =
            VillagerAi::requested_items(body.villager_data().profession()).collect();
        VillagerAi::requested_items(target.villager_data().profession())
            .filter(|item| !self_items.iter().any(|own| ptr::eq(*own, *item)))
            .collect()
    }

    /// Throws `target` part of the first stack matching `predicate` that is big enough:
    /// half of a stack over half full, else whatever exceeds [`KEPT_STACK_COUNT`].
    fn throw_half_stack(
        villager: &VillagerEntity,
        predicate: impl Fn(&ItemStack) -> bool,
        target: &VillagerEntity,
    ) {
        let to_throw = {
            let mut inventory = villager.abstract_villager_base().inventory().lock();
            inventory
                .items_mut()
                .iter_mut()
                .filter(|stack| !stack.is_empty() && predicate(stack))
                .find_map(|stack| {
                    let count = if stack.count() > stack.max_stack_size() / 2 {
                        stack.count() / 2
                    } else if stack.count() > KEPT_STACK_COUNT {
                        stack.count() - KEPT_STACK_COUNT
                    } else {
                        return None;
                    };
                    Some(stack.split(count))
                })
        };
        if let Some(to_throw) = to_throw.filter(|stack| !stack.is_empty()) {
            BehaviorUtils::throw_item(villager, to_throw, target.position());
        }
    }

    fn count_item(villager: &VillagerEntity, item: ItemRef) -> i32 {
        villager
            .abstract_villager_base()
            .inventory()
            .lock()
            .items()
            .iter()
            .filter(|stack| stack.is(item))
            .map(ItemStack::count)
            .sum()
    }

    fn has_any_of(villager: &VillagerEntity, items: &[ItemRef]) -> bool {
        villager
            .abstract_villager_base()
            .inventory()
            .lock()
            .items()
            .iter()
            .any(|stack| !stack.is_empty() && items.iter().any(|item| stack.is(item)))
    }
}

impl BehaviorHooks<VillagerEntity> for TradeWithVillager {
    fn check_extra_start_conditions(&mut self, ctx: &BehaviorContext<'_, VillagerEntity>) -> bool {
        BehaviorUtils::target_is_valid(
            ctx.body,
            &memory::INTERACTION_TARGET,
            &vanilla_entities::VILLAGER,
        )
    }

    fn can_still_use(&mut self, ctx: &BehaviorContext<'_, VillagerEntity>) -> bool {
        self.check_extra_start_conditions(ctx)
    }

    fn start(&mut self, ctx: &BehaviorContext<'_, VillagerEntity>) {
        let Some(target_entity) = Self::target(ctx.body) else {
            return;
        };
        let Some(target) = target_entity.downcast_ref::<VillagerEntity>() else {
            return;
        };
        BehaviorUtils::lock_gaze_and_walk_to_each_other(
            ctx.entity,
            &target_entity,
            SPEED_MODIFIER,
            CLOSE_ENOUGH_DISTANCE,
        );
        self.trades = Self::figure_out_what_i_am_willing_to_trade(ctx.body, target);
    }

    fn tick(&mut self, ctx: &BehaviorContext<'_, VillagerEntity>) {
        let Some(target_entity) = Self::target(ctx.body) else {
            return;
        };
        let Some(target) = target_entity.downcast_ref::<VillagerEntity>() else {
            return;
        };
        let body = ctx.body;
        if body.distance_to_sqr(target.position()) > TRADING_DISTANCE_SQR {
            return;
        }
        BehaviorUtils::lock_gaze_and_walk_to_each_other(
            ctx.entity,
            &target_entity,
            SPEED_MODIFIER,
            CLOSE_ENOUGH_DISTANCE,
        );
        body.gossip(ctx.world, target, ctx.game_time);
        let is_farmer =
            body.villager_data().profession().key == vanilla_villager_professions::FARMER.key;
        if body.has_excess_food() && (is_farmer || target.wants_more_food()) {
            Self::throw_half_stack(body, |stack| stack.has(VILLAGER_FOOD), target);
        }
        let half_a_stack_of_wheat = ItemStack::new(&vanilla_items::WHEAT).max_stack_size() / 2;
        if is_farmer && Self::count_item(body, &vanilla_items::WHEAT) > half_a_stack_of_wheat {
            Self::throw_half_stack(body, |stack| stack.is(&vanilla_items::WHEAT), target);
        }
        if !self.trades.is_empty() && Self::has_any_of(body, &self.trades) {
            let trades = &self.trades;
            Self::throw_half_stack(
                body,
                |stack| trades.iter().any(|item| stack.is(item)),
                target,
            );
        }
    }

    fn stop(&mut self, ctx: &BehaviorContext<'_, VillagerEntity>) {
        ctx.brain().erase_memory(&memory::INTERACTION_TARGET);
    }
}

#[cfg(test)]
mod tests {
    use steel_registry::item_stack::ItemStack;
    use steel_registry::items::ItemRef;
    use steel_registry::{vanilla_items, vanilla_villager_professions};

    use super::super::test_fixture::{Fixture, TestVillager, on_floor};
    use super::TradeWithVillager;
    use crate::entity::ai::brain::behavior::BehaviorControl as _;
    use crate::entity::ai::brain::memory;

    struct Pair {
        fixture: Fixture,
        body: TestVillager,
        target: TestVillager,
    }

    fn pair(key: &'static str) -> Pair {
        let fixture = Fixture::new(key);
        let body = fixture.spawn_villager(on_floor(4.5, 8.5));
        let target = fixture.spawn_villager(on_floor(5.5, 8.5));
        body.brain()
            .set_memory(&memory::INTERACTION_TARGET, target.handle());
        body.sees(&[&target.entity]);
        Pair {
            fixture,
            body,
            target,
        }
    }

    impl Pair {
        /// Starts the behavior and ticks it once.
        fn trade(&self) {
            let mut behavior = TradeWithVillager::new();
            assert!(self.fixture.try_start(&self.body, &mut behavior));
            self.fixture.tick(&self.body, &mut behavior);
        }

        fn thrown(&self, item: ItemRef) -> i32 {
            self.fixture
                .dropped_items()
                .iter()
                .filter(|stack| stack.is(item))
                .map(ItemStack::count)
                .sum()
        }
    }

    #[test]
    fn a_villager_with_food_to_spare_throws_half_a_big_stack_to_a_hungry_one() {
        let pair = pair("trade_with_villager_half_stack");
        pair.body
            .give(ItemStack::with_count(&vanilla_items::BREAD, 40));

        pair.trade();

        assert_eq!(pair.thrown(&vanilla_items::BREAD), 20);
        assert_eq!(pair.body.count(&vanilla_items::BREAD), 20);
    }

    #[test]
    fn of_a_smaller_stack_everything_beyond_twenty_four_is_thrown() {
        let pair = pair("trade_with_villager_beyond_24");
        pair.body
            .give(ItemStack::with_count(&vanilla_items::BREAD, 30));

        pair.trade();

        assert_eq!(pair.thrown(&vanilla_items::BREAD), 6);
        assert_eq!(pair.body.count(&vanilla_items::BREAD), 24);
    }

    #[test]
    fn food_is_only_shared_with_villagers_who_want_more() {
        let pair = pair("trade_with_villager_fed_target");
        pair.body
            .give(ItemStack::with_count(&vanilla_items::BREAD, 40));
        pair.target
            .give(ItemStack::with_count(&vanilla_items::BREAD, 3));

        pair.trade();

        assert_eq!(pair.thrown(&vanilla_items::BREAD), 0);
    }

    #[test]
    fn farmers_share_food_with_anyone_and_wheat_beyond_half_a_stack() {
        let pair = pair("trade_with_villager_farmer");
        let data = pair.body.villager.villager_data();
        pair.body
            .villager
            .set_villager_data(data.with_profession(&vanilla_villager_professions::FARMER));
        pair.body
            .give(ItemStack::with_count(&vanilla_items::BREAD, 40));
        pair.body
            .give(ItemStack::with_count(&vanilla_items::WHEAT, 40));
        pair.target
            .give(ItemStack::with_count(&vanilla_items::BREAD, 3));

        pair.trade();

        assert_eq!(pair.thrown(&vanilla_items::BREAD), 20);
        assert_eq!(pair.thrown(&vanilla_items::WHEAT), 20);
    }

    #[test]
    fn a_farmer_is_handed_half_a_stack_of_the_seeds_it_requests() {
        let pair = pair("trade_with_villager_requested_items");
        let data = pair.target.villager.villager_data();
        pair.target
            .villager
            .set_villager_data(data.with_profession(&vanilla_villager_professions::FARMER));
        pair.body
            .give(ItemStack::with_count(&vanilla_items::WHEAT_SEEDS, 40));

        pair.trade();

        assert_eq!(pair.thrown(&vanilla_items::WHEAT_SEEDS), 20);
        assert_eq!(pair.body.count(&vanilla_items::WHEAT_SEEDS), 20);
    }

    #[test]
    fn farmers_keep_the_seeds_they_request_themselves() {
        let pair = pair("trade_with_villager_both_farmers");
        for villager in [&pair.body, &pair.target] {
            let data = villager.villager.villager_data();
            villager
                .villager
                .set_villager_data(data.with_profession(&vanilla_villager_professions::FARMER));
        }
        pair.body
            .give(ItemStack::with_count(&vanilla_items::WHEAT_SEEDS, 40));

        pair.trade();

        assert_eq!(pair.thrown(&vanilla_items::WHEAT_SEEDS), 0);
    }

    #[test]
    fn only_visible_villagers_are_traded_with_and_the_target_is_forgotten_after() {
        let pair = pair("trade_with_villager_visible");
        pair.body.sees(&[]);
        let mut behavior = TradeWithVillager::new();
        assert!(!pair.fixture.try_start(&pair.body, &mut behavior));

        pair.body.sees(&[&pair.target.entity]);
        assert!(pair.fixture.try_start(&pair.body, &mut behavior));
        behavior.do_stop(&pair.fixture.ctx(&pair.body));

        assert!(
            !pair
                .body
                .brain()
                .has_memory_value(&memory::INTERACTION_TARGET)
        );
    }
}
