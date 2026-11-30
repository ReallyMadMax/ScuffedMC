//! Vanilla `WorkAtComposter`.

use std::sync::Arc;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;

use steel_registry::item_stack::ItemStack;
use steel_registry::items::ItemRef;
use steel_registry::{vanilla_blocks, vanilla_items};

use super::super::VillagerEntity;
use super::WorkAtPoi;
use crate::entity::ai::brain::behavior::Behavior;
use crate::entity::ai::brain::memory;
use crate::entity::entities::mobs::npc::AbstractVillager as _;
use crate::entity::{Entity as _, LivingEntity as _};
use crate::inventory::container::{Container, SimpleContainer};
use crate::world::World;

/// Vanilla `makeBread`: a villager carrying more bread than this bakes none.
const MAX_BREAD_CARRIED: i32 = 36;
/// Vanilla `makeBread`'s `maxAmountOfBreadToMake`.
const MAX_AMOUNT_OF_BREAD_TO_MAKE: i32 = 3;
/// Vanilla `makeBread`'s `amountOfWheatNeededToCraftOneBread`.
const AMOUNT_OF_WHEAT_NEEDED_TO_CRAFT_ONE_BREAD: i32 = 3;
/// Vanilla `makeBread`: bread that does not fit drops this far above the feet, in blocks.
const DROPPED_BREAD_HEIGHT: f64 = 0.5;

/// A farmer's work at its composter: baking bread from wheat, then composting seeds
/// (vanilla `WorkAtComposter`, a `WorkAtPoi`).
pub struct WorkAtComposter;

impl WorkAtComposter {
    /// Works at a composter job site.
    #[must_use]
    #[expect(
        clippy::new_ret_no_self,
        reason = "vanilla `WorkAtComposter` is a `WorkAtPoi` with its own workstation use"
    )]
    pub fn new() -> Behavior<WorkAtPoi> {
        WorkAtPoi::with_workstation(Self::use_workstation)
    }

    fn use_workstation(world: &Arc<World>, body: &VillagerEntity) {
        let Some(job_site) = body.living_base().brain().get_memory(&memory::JOB_SITE) else {
            return;
        };
        let block_state = world.get_block_state(job_site.pos);
        if block_state.get_block() != &vanilla_blocks::COMPOSTER {
            return;
        }
        Self::make_bread(body);
        // TODO(composter): vanilla `compostItems` then empties a full composter and
        // composts the villager's spare wheat and beetroot seeds through
        // `ComposterBlock.extractProduce` and `insertItem`. Steel's composter has no
        // interactions yet, and the `compostable/` context providers that decide how
        // many layers an item adds are not compiled (see
        // `steel-core/build/loot_tables/context_providers.rs`).
    }

    fn make_bread(body: &VillagerEntity) {
        let bread_i_cant_carry = {
            let mut inventory = body.abstract_villager_base().inventory().lock();
            if count_item(&inventory, &vanilla_items::BREAD) > MAX_BREAD_CARRIED {
                return;
            }
            let how_much_wheat_i_have = count_item(&inventory, &vanilla_items::WHEAT);
            let how_much_bread_to_make = MAX_AMOUNT_OF_BREAD_TO_MAKE
                .min(how_much_wheat_i_have / AMOUNT_OF_WHEAT_NEEDED_TO_CRAFT_ONE_BREAD);
            if how_much_bread_to_make == 0 {
                return;
            }
            let how_much_wheat_to_use =
                how_much_bread_to_make * AMOUNT_OF_WHEAT_NEEDED_TO_CRAFT_ONE_BREAD;
            remove_item_type(&mut inventory, &vanilla_items::WHEAT, how_much_wheat_to_use);
            let mut bread = ItemStack::with_count(&vanilla_items::BREAD, how_much_bread_to_make);
            inventory.add(&mut bread);
            bread
        };
        if !bread_i_cant_carry.is_empty() {
            let _ = body.spawn_at_location(bread_i_cant_carry, DROPPED_BREAD_HEIGHT);
        }
    }
}

/// Vanilla `Container.countItem`.
fn count_item(inventory: &SimpleContainer, item: ItemRef) -> i32 {
    inventory
        .items()
        .iter()
        .filter(|stack| stack.is(item))
        .map(ItemStack::count)
        .sum()
}

/// Vanilla `SimpleContainer.removeItemType`: takes up to `count` of `item`, last slot
/// first.
fn remove_item_type(inventory: &mut SimpleContainer, item: ItemRef, count: i32) {
    let mut removed = 0;
    for stack in inventory.items_mut().iter_mut().rev() {
        if !stack.is(item) {
            continue;
        }
        removed += stack.split(count - removed).count();
        if removed == count {
            break;
        }
    }
    if removed > 0 {
        inventory.set_changed();
    }
}

#[cfg(test)]
mod tests {
    use steel_registry::item_stack::ItemStack;
    use steel_registry::{vanilla_blocks, vanilla_items};
    use steel_utils::BlockPos;

    use super::super::test_fixture::{FLOOR_Y, Fixture, TestVillager, on_floor};
    use super::WorkAtComposter;
    use crate::entity::ai::brain::memory;
    use crate::entity::entities::mobs::npc::abstract_villager::INVENTORY_SIZE;

    const COMPOSTER: BlockPos = BlockPos::new(8, FLOOR_Y + 1, 8);

    fn farmer_at_composter(key: &'static str) -> (Fixture, TestVillager) {
        let fixture = Fixture::new(key);
        fixture.set_block(COMPOSTER, vanilla_blocks::COMPOSTER.default_state());
        let villager = fixture.spawn_villager(on_floor(9.5, 8.5));
        villager
            .brain()
            .set_memory(&memory::JOB_SITE, fixture.here(COMPOSTER));
        (fixture, villager)
    }

    #[test]
    fn three_wheat_make_a_bread_up_to_three_breads_a_visit() {
        let (fixture, villager) = farmer_at_composter("work_at_composter_bread");
        villager.give(ItemStack::with_count(&vanilla_items::WHEAT, 10));

        fixture.run_until_started(&villager, &mut WorkAtComposter::new());

        assert_eq!(villager.count(&vanilla_items::BREAD), 3);
        assert_eq!(villager.count(&vanilla_items::WHEAT), 1);
    }

    #[test]
    fn a_villager_carrying_over_thirty_six_breads_bakes_no_more() {
        let (fixture, villager) = farmer_at_composter("work_at_composter_enough_bread");
        villager.give(ItemStack::with_count(&vanilla_items::WHEAT, 10));
        villager.give(ItemStack::with_count(&vanilla_items::BREAD, 37));

        fixture.run_until_started(&villager, &mut WorkAtComposter::new());

        assert_eq!(villager.count(&vanilla_items::BREAD), 37);
        assert_eq!(villager.count(&vanilla_items::WHEAT), 10);
    }

    #[test]
    fn bread_that_does_not_fit_is_dropped() {
        let (fixture, villager) = farmer_at_composter("work_at_composter_full");
        villager.give(ItemStack::with_count(&vanilla_items::WHEAT, 4));
        for _ in 1..INVENTORY_SIZE {
            villager.give(ItemStack::with_count(&vanilla_items::STICK, 64));
        }

        fixture.run_until_started(&villager, &mut WorkAtComposter::new());

        assert_eq!(villager.count(&vanilla_items::BREAD), 0);
        let dropped = fixture.dropped_items();
        assert_eq!(dropped.len(), 1);
        assert!(dropped[0].is(&vanilla_items::BREAD));
    }

    #[test]
    fn only_a_composter_job_site_is_worked_at() {
        let (fixture, villager) = farmer_at_composter("work_at_composter_not_composter");
        fixture.set_block(COMPOSTER, vanilla_blocks::LECTERN.default_state());
        villager.give(ItemStack::with_count(&vanilla_items::WHEAT, 10));

        fixture.run_until_started(&villager, &mut WorkAtComposter::new());

        assert_eq!(villager.count(&vanilla_items::WHEAT), 10);
    }
}
