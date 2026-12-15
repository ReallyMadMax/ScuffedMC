use std::sync::Arc;

use steel_registry::data_components::components::Recipes;
use steel_registry::data_components::vanilla_components::RECIPES;
use steel_registry::item_stack::ItemStack;
use steel_registry::stat::vanilla_stat_types;
use steel_registry::vanilla_items;
use steel_utils::Identifier;
use steel_utils::types::InteractionHand;

use crate::behavior::{ITEM_BEHAVIORS, InteractionResult, UseItemContext};
use crate::bootstrap::init_globals;
use crate::player::Player;
use crate::test_support::{TestPlayerBuilder, TestWorld, fresh_test_world};

fn reader(name: &'static str, book: ItemStack) -> (TestWorld, Arc<Player>) {
    init_globals();
    let fixture = fresh_test_world(name);
    let player = TestPlayerBuilder::new(Arc::clone(&fixture.world), "Reader", 1).build();
    player.inventory.lock().set_selected_item(book);
    (fixture, player)
}

fn read(fixture: &TestWorld, player: &Arc<Player>) -> InteractionResult {
    let mut context = UseItemContext::new(
        player,
        InteractionHand::MainHand,
        &fixture.world,
        Arc::clone(&player.inventory),
    );
    ITEM_BEHAVIORS
        .get_behavior(&vanilla_items::KNOWLEDGE_BOOK)
        .use_item(&mut context)
}

fn used_count(player: &Player) -> i32 {
    let stat = vanilla_stat_types::ITEM_USED.get(&vanilla_items::KNOWLEDGE_BOOK);
    player
        .stats()
        .into_iter()
        .find_map(|(found, count)| (found == stat).then_some(count))
        .unwrap_or(0)
}

#[test]
fn using_a_knowledge_book_unlocks_its_recipes_and_consumes_it() {
    let mut book = ItemStack::new(&vanilla_items::KNOWLEDGE_BOOK);
    book.set(
        RECIPES,
        Recipes::new(vec![Identifier::vanilla_static("oak_planks")]),
    );
    let (fixture, player) = reader("knowledge_book_unlocks", book);

    assert_eq!(read(&fixture, &player), InteractionResult::Success);

    assert!(
        player
            .recipe_book
            .lock()
            .contains(&Identifier::vanilla_static("oak_planks"))
    );
    assert!(player.inventory.lock().get_selected_item().is_empty());
    assert_eq!(used_count(&player), 1);
}

#[test]
fn a_knowledge_book_without_recipes_is_consumed_and_fails() {
    let (fixture, player) = reader(
        "knowledge_book_empty",
        ItemStack::new(&vanilla_items::KNOWLEDGE_BOOK),
    );

    assert_eq!(read(&fixture, &player), InteractionResult::Fail);

    assert!(player.inventory.lock().get_selected_item().is_empty());
    assert_eq!(used_count(&player), 0);
}
