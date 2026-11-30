use std::sync::Arc;

use super::{LoomKind, loom, selectable_patterns};
use crate::{
    behavior::init_behaviors,
    entity::Entity as _,
    inventory::{
        click::{Click, MouseButton},
        container::Container as _,
        menu::Menu,
    },
    player::Player,
    test_support::{TestPlayerBuilder, TestWorld, fresh_test_world, insert_ready_full_chunk},
};
use glam::DVec3;
use steel_registry::{
    DyeColor, data_components::vanilla_components::BANNER_PATTERNS, init_vanilla_registry,
    item_stack::ItemStack, vanilla_blocks, vanilla_items,
};
use steel_utils::{BlockPos, ChunkPos, Downcast as _, types::UpdateFlags};

const RESULT_SLOT: usize = 3;
const FIRST_MAIN_SLOT: usize = 4;
const FIRST_MAIN_INVENTORY_INDEX: usize = 9;

fn test_loom(key: &'static str) -> (TestWorld, Arc<Player>, Menu) {
    init_vanilla_registry();
    init_behaviors();
    let world_fixture = fresh_test_world(key);
    let world = &world_fixture.world;
    let pos = BlockPos::new(0, 64, 0);
    insert_ready_full_chunk(world, ChunkPos::from_block_pos(pos));
    assert!(world.set_block(
        pos,
        vanilla_blocks::LOOM.default_state(),
        UpdateFlags::UPDATE_ALL
    ));
    let player = TestPlayerBuilder::new(Arc::clone(world), "Weaver", 1).build();
    player.base().set_position_local(DVec3::new(0.5, 64.0, 0.5));
    let menu = loom(Arc::clone(&player.inventory), 1, pos, world);
    (world_fixture, player, menu)
}

fn kind(menu: &Menu) -> &LoomKind {
    menu.kind().downcast_ref::<LoomKind>().expect("loom menu")
}

fn quick_move(menu: &mut Menu, player: &Player, offset: usize, stack: ItemStack) {
    player
        .inventory
        .lock()
        .set_item(FIRST_MAIN_INVENTORY_INDEX + offset, stack);
    menu.clicked(
        Click::QuickMove {
            slot: FIRST_MAIN_SLOT + offset,
        },
        player,
    );
}

#[test]
fn banner_and_dye_offer_the_no_item_patterns_and_a_button_weaves_one() {
    let (_world, player, mut menu) = test_loom("loom_weave");
    quick_move(
        &mut menu,
        &player,
        0,
        ItemStack::with_count(&vanilla_items::WHITE_BANNER, 2),
    );
    quick_move(
        &mut menu,
        &player,
        1,
        ItemStack::new(&vanilla_items::RED_DYE),
    );

    let offered = selectable_patterns(&ItemStack::empty()).len();
    assert!(offered > 1);
    assert_eq!(kind(&menu).selectable_patterns.len(), offered);
    assert!(kind(&menu).result_container.lock().get_item(0).is_empty());

    assert!(menu.click_menu_button(0, &player));
    let result = kind(&menu).result_container.lock().get_item(0).clone();
    assert!(result.is(&vanilla_items::WHITE_BANNER));
    assert_eq!(
        result
            .get(BANNER_PATTERNS)
            .map(|layers| layers.layers().len()),
        Some(1)
    );

    menu.clicked(
        Click::Pickup {
            slot: RESULT_SLOT,
            button: MouseButton::Left,
        },
        &player,
    );
    assert!(menu.behavior().carried().is(&vanilla_items::WHITE_BANNER));
    let input = kind(&menu).input_container.lock();
    assert_eq!(input.get_item(0).count(), 1);
    assert!(input.get_item(1).is_empty());
}

#[test]
fn out_of_range_buttons_are_rejected() {
    let (_world, player, mut menu) = test_loom("loom_buttons");
    assert!(
        !menu.click_menu_button(0, &player),
        "nothing offered without inputs"
    );
}

/// The color of `banner`'s single pattern layer.
fn layer_color(banner: &ItemStack) -> Option<DyeColor> {
    let layers = banner.get(BANNER_PATTERNS)?.layers();
    let [layer] = layers else {
        return None;
    };
    Some(layer.color())
}

#[test]
fn only_input_changes_set_the_result_up_again() {
    const DYE_SLOT: usize = 1;
    const PATTERN_SLOT: usize = 2;
    let (_world, player, mut menu) = test_loom("loom_change_notifications");
    quick_move(
        &mut menu,
        &player,
        0,
        ItemStack::new(&vanilla_items::WHITE_BANNER),
    );
    quick_move(
        &mut menu,
        &player,
        1,
        ItemStack::new(&vanilla_items::RED_DYE),
    );
    assert!(menu.click_menu_button(0, &player));
    // Like a stack vanilla changes in place, this tells the menu nothing.
    *kind(&menu).input_container.lock().get_item_mut(DYE_SLOT) =
        ItemStack::new(&vanilla_items::BLUE_DYE);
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
    let result = kind(&menu).result_container.lock().get_item(0).clone();
    assert_eq!(layer_color(&result), Some(DyeColor::Red));

    // An empty-handed click on the empty pattern slot changes nothing, but vanilla
    // `Slot.setChanged` still reaches `slotsChanged`.
    click(&mut menu, PATTERN_SLOT);
    let result = kind(&menu).result_container.lock().get_item(0).clone();
    assert_eq!(layer_color(&result), Some(DyeColor::Blue));
}

// Vanilla's input change sets the next banner up during the shift-click, so it
// keeps weaving until an input runs out.
#[test]
fn shift_clicking_the_result_weaves_every_banner() {
    const BANNERS: i32 = 3;
    let (_world, player, mut menu) = test_loom("loom_shift_click");
    quick_move(
        &mut menu,
        &player,
        0,
        ItemStack::with_count(&vanilla_items::WHITE_BANNER, BANNERS),
    );
    quick_move(
        &mut menu,
        &player,
        1,
        ItemStack::with_count(&vanilla_items::RED_DYE, BANNERS),
    );
    assert!(menu.click_menu_button(0, &player));

    menu.clicked(Click::QuickMove { slot: RESULT_SLOT }, &player);

    let woven: i32 = player
        .inventory
        .lock()
        .items()
        .iter()
        .filter(|stack| layer_color(stack) == Some(DyeColor::Red))
        .map(ItemStack::count)
        .sum();
    assert_eq!(woven, BANNERS);
    let input = kind(&menu).input_container.lock();
    assert!(input.get_item(0).is_empty() && input.get_item(1).is_empty());
}
