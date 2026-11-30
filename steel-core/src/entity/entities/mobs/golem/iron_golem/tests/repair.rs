//! Iron ingots and cracks.

use steel_registry::item_stack::ItemStack;
use steel_registry::vanilla_items;

use super::{field, held, hold, interact, on_floor, spawn_golem, spawn_player};
use crate::behavior::InteractionResult;
use crate::entity::{CrackinessLevel, LivingEntity};

#[test]
fn cracks_show_below_three_quarters_half_and_a_quarter_health() {
    let fixture = field("iron_golem_cracks");
    let golem = spawn_golem(&fixture.world, on_floor(8.5, 8.5));
    for (health, cracks) in [
        (100.0, CrackinessLevel::None),
        (75.0, CrackinessLevel::None),
        (74.5, CrackinessLevel::Low),
        (50.0, CrackinessLevel::Low),
        (49.5, CrackinessLevel::Medium),
        (25.0, CrackinessLevel::Medium),
        (24.5, CrackinessLevel::High),
    ] {
        golem.set_health(health);
        assert_eq!(golem.crackiness(), cracks, "at {health} health");
    }
}

#[test]
fn an_iron_ingot_mends_a_hurt_golem_and_is_used_up() {
    let fixture = field("iron_golem_repair");
    let world = &fixture.world;
    let golem = spawn_golem(world, on_floor(8.5, 8.5));
    let player = spawn_player(world, on_floor(8.5, 10.5));
    hold(
        &player,
        ItemStack::with_count(&vanilla_items::IRON_INGOT, 2),
    );
    golem.set_health(30.0);
    assert_eq!(golem.crackiness(), CrackinessLevel::Medium);

    assert_eq!(interact(&player, &golem), InteractionResult::Success);
    assert_eq!(golem.get_health(), 55.0, "an ingot mends 25 health");
    assert_eq!(golem.crackiness(), CrackinessLevel::Low);
    assert_eq!(held(&player).count(), 1);

    golem.set_health(golem.get_max_health());
    assert_eq!(
        interact(&player, &golem),
        InteractionResult::Pass,
        "a whole golem needs no iron"
    );
    assert_eq!(held(&player).count(), 1);
}
