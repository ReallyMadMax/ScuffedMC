use std::sync::Arc;

use super::{GrindstoneKind, grindstone};
use crate::{
    behavior::init_behaviors,
    entity::Entity as _,
    inventory::{
        click::{Click, MouseButton},
        container::{Container as _, ResultContainer, SimpleContainer},
        lock::ContainerId,
        menu::{FillDirection, Menu},
    },
    player::Player,
    test_support::{TestPlayerBuilder, TestWorld, fresh_test_world, insert_ready_full_chunk},
};
use glam::DVec3;
use steel_registry::{
    data_components::vanilla_components::REPAIR_COST, init_vanilla_registry, item_stack::ItemStack,
    items::Item, vanilla_blocks, vanilla_enchantments, vanilla_items,
};
use steel_utils::{BlockPos, ChunkPos, Downcast as _, locks::Shared, types::UpdateFlags};

const SECOND_INPUT_SLOT: usize = 1;
const RESULT_SLOT: usize = 2;
/// Menu index of the first main-inventory slot (player inventory index 9).
const FIRST_MAIN_SLOT: usize = 3;
const FIRST_MAIN_INVENTORY_INDEX: usize = 9;

fn sharp(item: &'static Item) -> ItemStack {
    let mut stack = ItemStack::new(item);
    stack.upgrade_enchantment(vanilla_enchantments::SHARPNESS.key.clone(), 1);
    stack
}

struct Grindstone {
    _world: TestWorld,
    player: Arc<Player>,
    menu: Menu,
    input: Shared<SimpleContainer>,
    result: Shared<ResultContainer>,
}

fn test_grindstone(key: &'static str) -> Grindstone {
    init_vanilla_registry();
    init_behaviors();
    let world_fixture = fresh_test_world(key);
    let world = &world_fixture.world;
    let pos = BlockPos::new(0, 64, 0);
    insert_ready_full_chunk(world, ChunkPos::from_block_pos(pos));
    assert!(world.set_block(
        pos,
        vanilla_blocks::GRINDSTONE.default_state(),
        UpdateFlags::UPDATE_ALL,
    ));
    let player = TestPlayerBuilder::new(Arc::clone(world), "Grinder", 1).build();
    player.base().set_position_local(DVec3::new(0.5, 64.0, 0.5));
    let menu = grindstone(Arc::clone(&player.inventory), 1, pos, world);
    let Some(kind) = menu.kind().downcast_ref::<GrindstoneKind>() else {
        panic!("grindstone builder should create a grindstone menu");
    };
    let (input, result) = (
        Arc::clone(&kind.input_container),
        Arc::clone(&kind.result_container),
    );
    Grindstone {
        _world: world_fixture,
        player,
        menu,
        input,
        result,
    }
}

#[test]
fn only_input_changes_create_the_result_again() {
    let Grindstone {
        _world,
        player,
        mut menu,
        input: input_container,
        result: result_container,
    } = test_grindstone("grindstone_menu_change_notifications");
    player.inventory.lock().set_item(
        FIRST_MAIN_INVENTORY_INDEX,
        sharp(&vanilla_items::IRON_SWORD),
    );
    menu.clicked(
        Click::QuickMove {
            slot: FIRST_MAIN_SLOT,
        },
        &player,
    );
    assert!(
        result_container
            .lock()
            .get_item(0)
            .is(&vanilla_items::IRON_SWORD)
    );
    // Like a stack vanilla changes in place, this tells the menu nothing.
    *input_container.lock().get_item_mut(0) = sharp(&vanilla_items::DIAMOND_SWORD);
    let click = |menu: &mut Menu, slot| {
        menu.clicked(
            Click::Pickup {
                slot,
                button: MouseButton::Left,
            },
            &player,
        );
    };

    click(&mut menu, FIRST_MAIN_SLOT);
    assert!(
        result_container
            .lock()
            .get_item(0)
            .is(&vanilla_items::IRON_SWORD)
    );

    // Vanilla creates the result for input changes only, not for the player
    // inventory a bundle reports.
    menu.slots_changed(ContainerId::from_arc(&player.inventory), &player);
    assert!(
        result_container
            .lock()
            .get_item(0)
            .is(&vanilla_items::IRON_SWORD)
    );

    // An empty-handed click on the empty second input changes nothing, but vanilla
    // `Slot.setChanged` still reaches `slotsChanged`.
    click(&mut menu, SECOND_INPUT_SLOT);
    assert!(
        result_container
            .lock()
            .get_item(0)
            .is(&vanilla_items::DIAMOND_SWORD)
    );
}

#[test]
fn taking_the_result_clears_both_inputs_and_the_result() {
    let Grindstone {
        _world,
        player,
        mut menu,
        input,
        result,
    } = test_grindstone("grindstone_menu_take");
    player.inventory.lock().set_item(
        FIRST_MAIN_INVENTORY_INDEX,
        sharp(&vanilla_items::IRON_SWORD),
    );
    menu.clicked(
        Click::QuickMove {
            slot: FIRST_MAIN_SLOT,
        },
        &player,
    );

    menu.clicked(
        Click::Pickup {
            slot: RESULT_SLOT,
            button: MouseButton::Left,
        },
        &player,
    );

    assert!(menu.behavior().carried().is(&vanilla_items::IRON_SWORD));
    assert!(input.lock().is_empty());
    assert!(result.lock().get_item(0).is_empty());
}

// Vanilla's double click sees the result cleared by the input it just took, so it
// cannot take that result as well.
#[test]
fn a_double_click_skips_a_result_its_input_take_cleared() {
    /// One curse costs this much, so grinding the stone below changes nothing.
    const ONE_CURSE_REPAIR_COST: i32 = 1;
    let Grindstone {
        _world,
        player,
        mut menu,
        input,
        result,
    } = test_grindstone("grindstone_menu_pickup_all");
    let mut cursed = ItemStack::new(&vanilla_items::STONE);
    cursed.upgrade_enchantment(vanilla_enchantments::VANISHING_CURSE.key.clone(), 1);
    cursed.set(REPAIR_COST, ONE_CURSE_REPAIR_COST);
    player
        .inventory
        .lock()
        .set_item(FIRST_MAIN_INVENTORY_INDEX, cursed.clone());
    menu.clicked(
        Click::QuickMove {
            slot: FIRST_MAIN_SLOT,
        },
        &player,
    );
    assert!(ItemStack::matches(
        &result.lock().get_item(0).clone(),
        &cursed
    ));

    *menu.behavior_mut().carried_mut() = cursed;
    menu.clicked(
        Click::PickupAll {
            slot: FIRST_MAIN_SLOT,
            direction: FillDirection::Forward,
        },
        &player,
    );

    assert_eq!(menu.behavior().carried().count(), 2);
    assert!(input.lock().is_empty());
    assert!(result.lock().get_item(0).is_empty());
}
