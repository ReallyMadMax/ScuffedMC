//! Waxing, scraping, shearing and handing back carried items.

use steel_registry::item_stack::ItemStack;
use steel_registry::{vanilla_entities, vanilla_items};
use steel_utils::WorldAabb;

use super::super::{FULLY_OXIDIZED_WEATHERING_TICK, IGNORE_WEATHERING_TICK, UNSET_WEATHERING_TICK};
use super::{field, held, hold, interact, on_floor, spawn_golem, spawn_player};
use crate::behavior::InteractionResult;
use crate::behavior::blocks::WeatherState;
use crate::entity::entities::CopperGolemEntity;
use crate::entity::{Entity, LivingEntity};
use crate::inventory::equipment::EquipmentSlot;

fn items_near(golem: &CopperGolemEntity) -> usize {
    golem.level().map_or(0, |world| {
        world
            .get_entities_in_aabb_matching(
                &WorldAabb::of_size(golem.position(), 6.0, 6.0, 6.0),
                |entity| entity.entity_type() == &vanilla_entities::ITEM,
            )
            .len()
    })
}

#[test]
fn honeycomb_waxes_a_golem_once() {
    let fixture = field("copper_golem_wax");
    let world = &fixture.world;
    let golem = spawn_golem(world, on_floor(8.5, 8.5));
    let player = spawn_player(world, on_floor(8.5, 10.5));
    hold(&player, ItemStack::with_count(&vanilla_items::HONEYCOMB, 2));

    assert_eq!(interact(&player, &golem), InteractionResult::SuccessServer);
    assert_eq!(golem.next_weathering_tick(), IGNORE_WEATHERING_TICK);
    assert_eq!(held(&player).count(), 1, "the honeycomb is used up");

    assert_eq!(interact(&player, &golem), InteractionResult::Pass);
    assert_eq!(held(&player).count(), 1, "a waxed golem takes no more wax");
}

#[test]
fn an_axe_scrapes_wax_before_oxidation() {
    let fixture = field("copper_golem_scrape_wax");
    let world = &fixture.world;
    let golem = spawn_golem(world, on_floor(8.5, 8.5));
    golem.set_weather_state(WeatherState::Weathered);
    golem.set_next_weathering_tick(IGNORE_WEATHERING_TICK);
    let player = spawn_player(world, on_floor(8.5, 10.5));
    hold(&player, ItemStack::new(&vanilla_items::IRON_AXE));

    assert_eq!(interact(&player, &golem), InteractionResult::SuccessServer);
    assert_eq!(golem.next_weathering_tick(), UNSET_WEATHERING_TICK);
    assert_eq!(
        golem.weather_state(),
        WeatherState::Weathered,
        "only the wax"
    );

    assert_eq!(interact(&player, &golem), InteractionResult::SuccessServer);
    assert_eq!(golem.weather_state(), WeatherState::Exposed);
    assert_eq!(
        held(&player).get_damage_value(),
        2,
        "each scrape wears the axe"
    );
}

#[test]
fn an_axe_does_nothing_to_a_shiny_golem() {
    let fixture = field("copper_golem_scrape_shiny");
    let world = &fixture.world;
    let golem = spawn_golem(world, on_floor(8.5, 8.5));
    golem.set_next_weathering_tick(FULLY_OXIDIZED_WEATHERING_TICK);
    let player = spawn_player(world, on_floor(8.5, 10.5));
    hold(&player, ItemStack::new(&vanilla_items::IRON_AXE));

    assert_eq!(interact(&player, &golem), InteractionResult::Pass);
    assert_eq!(golem.weather_state(), WeatherState::Unaffected);
    assert_eq!(held(&player).get_damage_value(), 0);
}

#[test]
fn shears_take_the_poppy_off_the_antenna() {
    let fixture = field("copper_golem_shear");
    let world = &fixture.world;
    let golem = spawn_golem(world, on_floor(8.5, 8.5));
    let player = spawn_player(world, on_floor(8.5, 10.5));
    hold(&player, ItemStack::new(&vanilla_items::SHEARS));
    assert!(!golem.ready_for_shearing());
    assert_eq!(interact(&player, &golem), InteractionResult::Pass);

    golem.living_base().equipment().lock().set(
        CopperGolemEntity::EQUIPMENT_SLOT_ANTENNA,
        ItemStack::new(&vanilla_items::POPPY),
    );
    assert!(golem.ready_for_shearing());

    assert_eq!(interact(&player, &golem), InteractionResult::Success);
    assert!(
        golem
            .living_base()
            .equipment()
            .lock()
            .get_ref(CopperGolemEntity::EQUIPMENT_SLOT_ANTENNA)
            .is_empty()
    );
    assert_eq!(items_near(&golem), 1, "the poppy drops");
    assert_eq!(held(&player).get_damage_value(), 1);
}

#[test]
fn an_empty_hand_takes_the_carried_item() {
    let fixture = field("copper_golem_hand_back");
    let world = &fixture.world;
    let golem = spawn_golem(world, on_floor(8.5, 8.5));
    golem.living_base().equipment().lock().set(
        EquipmentSlot::MainHand,
        ItemStack::with_count(&vanilla_items::IRON_INGOT, 5),
    );
    let player = spawn_player(world, on_floor(8.5, 10.5));

    assert_eq!(interact(&player, &golem), InteractionResult::Success);

    assert!(
        golem
            .living_base()
            .equipment()
            .lock()
            .get_ref(EquipmentSlot::MainHand)
            .is_empty()
    );
    assert_eq!(
        items_near(&golem),
        1,
        "the golem throws the item to the player"
    );
}
