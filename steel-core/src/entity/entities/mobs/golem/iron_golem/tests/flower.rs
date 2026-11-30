//! Offering a poppy (vanilla `OfferFlowerGoal`).

use std::sync::Arc;

use steel_registry::item_stack::ItemStack;
use steel_registry::{vanilla_entities, vanilla_items};

use super::super::OFFER_FLOWER_TICKS;
use super::{IronGolemEntity, field, on_floor, shared, spawn_golem};
use crate::entity::ai::goal::{Goal, OfferFlowerGoal};
use crate::entity::entities::CopperGolemEntity;
use crate::entity::{Mob, next_entity_id};
use crate::world::World;

/// Many times the one-in-8000 roll, so the offer starts all but surely.
const MAX_OFFER_ROLLS: usize = 400_000;

fn spawn_copper_golem(world: &Arc<World>) -> Arc<CopperGolemEntity> {
    let golem = Arc::new(CopperGolemEntity::new(
        &vanilla_entities::COPPER_GOLEM,
        next_entity_id(),
        on_floor(11.5, 8.5),
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(shared(&golem))
        .expect("the copper golem attaches to the loaded chunk");
    golem
}

fn start_offer(golem: &IronGolemEntity) -> OfferFlowerGoal {
    let mut goal = OfferFlowerGoal::new();
    assert!(
        (0..MAX_OFFER_ROLLS).any(|_| goal.can_use(golem)),
        "the golem offers its poppy to the copper golem"
    );
    goal.start(golem);
    assert_eq!(golem.offer_flower_tick(), OFFER_FLOWER_TICKS);
    goal
}

fn antenna(golem: &CopperGolemEntity) -> ItemStack {
    golem.equipment_in_slot(CopperGolemEntity::EQUIPMENT_SLOT_ANTENNA)
}

#[test]
fn a_copper_golem_that_waits_out_the_offer_gets_the_poppy() {
    let fixture = field("iron_golem_offers_flower");
    let world = &fixture.world;
    let iron_golem = spawn_golem(world, on_floor(8.5, 8.5));
    let copper_golem = spawn_copper_golem(world);
    let mut goal = start_offer(&iron_golem);

    let entity = shared(&iron_golem);
    let mut ticks = 0;
    while goal.can_continue_to_use(iron_golem.as_ref()) {
        assert!(ticks < OFFER_FLOWER_TICKS, "the offer ends");
        goal.tick(iron_golem.as_ref(), &entity);
        ticks += 1;
    }
    goal.stop(iron_golem.as_ref());

    assert_eq!(iron_golem.offer_flower_tick(), 0);
    assert!(antenna(&copper_golem).is(&vanilla_items::POPPY));
}

#[test]
fn an_offer_cut_short_gives_nothing() {
    let fixture = field("iron_golem_offer_cut_short");
    let world = &fixture.world;
    let iron_golem = spawn_golem(world, on_floor(8.5, 8.5));
    let copper_golem = spawn_copper_golem(world);
    let mut goal = start_offer(&iron_golem);

    goal.stop(iron_golem.as_ref());

    assert_eq!(iron_golem.offer_flower_tick(), 0);
    assert!(antenna(&copper_golem).is_empty());
}
