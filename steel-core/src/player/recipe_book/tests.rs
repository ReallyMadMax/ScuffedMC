use std::io::Cursor;
use std::sync::Arc;

use steel_protocol::packet_traits::EncodedPacket;
use steel_protocol::packets::game::{
    CRecipeBookAdd, CRecipeBookRemove, RecipeBookAddEntry, RecipeBookType,
    SRecipeBookChangeSettings, SRecipeBookSeenRecipe,
};
use steel_registry::packets::play::{
    C_RECIPE_BOOK_ADD, C_RECIPE_BOOK_REMOVE, C_RECIPE_BOOK_SETTINGS,
};
use steel_registry::recipe::UntypedRecipeRef;
use steel_registry::recipe::display::RecipeDisplayEntry;
use steel_registry::vanilla_advancements::RECIPES_BUILDING_BLOCKS_OAK_PLANKS;
use steel_registry::{REGISTRY, init_vanilla_registry};
use steel_utils::Identifier;
use steel_utils::codec::VarInt;
use steel_utils::locks::SyncMutex;
use steel_utils::serial::{ReadFrom, WriteTo};

use super::ServerRecipeBook;
use crate::player::Player;
use crate::test_support::command::{TestConnectionHandles, packet_id, test_connection};
use crate::test_support::{TestPlayerBuilder, TestWorld, fresh_test_world};

type Packets = Arc<SyncMutex<Vec<EncodedPacket>>>;

pub(super) fn player(name: &'static str) -> (TestWorld, Arc<Player>, Packets) {
    let fixture = fresh_test_world(name);
    let TestConnectionHandles {
        connection,
        sent_packets,
        ..
    } = test_connection();
    let player = TestPlayerBuilder::new(Arc::clone(&fixture.world), "Book", 1)
        .connection(connection)
        .build();
    (fixture, player, sent_packets)
}

pub(super) fn recipe(path: &'static str) -> UntypedRecipeRef {
    let Some(recipe) = REGISTRY.recipes.by_key(&Identifier::vanilla_static(path)) else {
        panic!("vanilla recipe {path} is registered");
    };
    recipe
}

/// The payloads of the sent packets with `id`, after the length and id.
pub(super) fn payloads(packets: &Packets, id: i32) -> Vec<Vec<u8>> {
    packets
        .lock()
        .iter()
        .filter(|packet| packet_id(packet) == id)
        .map(|packet| {
            let mut cursor = Cursor::new(packet.encoded_data.as_slice());
            assert!(VarInt::read(&mut cursor).is_ok());
            assert!(VarInt::read(&mut cursor).is_ok());
            packet.encoded_data[cursor.position() as usize..].to_vec()
        })
        .collect()
}

fn encode(value: &impl WriteTo) -> Vec<u8> {
    let mut bytes = Vec::new();
    assert!(value.write(&mut bytes).is_ok());
    bytes
}

fn entries_of(recipe: UntypedRecipeRef) -> &'static [RecipeDisplayEntry] {
    REGISTRY.recipes.displays_for(recipe.key())
}

#[test]
fn awarding_a_recipe_sends_add_with_notification_and_highlight() {
    let (_world, player, packets) = player("book_award");
    let planks = recipe("oak_planks");

    assert_eq!(player.award_recipes(&[planks]), 1);

    let book = player.recipe_book.lock();
    assert!(book.contains(planks.key()));
    assert!(book.is_highlighted(planks.key()));
    drop(book);
    let expected = CRecipeBookAdd {
        entries: entries_of(planks)
            .iter()
            .map(|contents| RecipeBookAddEntry {
                contents,
                notification: planks.show_notification(),
                highlight: true,
            })
            .collect(),
        replace: false,
    };
    assert_eq!(payloads(&packets, C_RECIPE_BOOK_ADD), [encode(&expected)]);
}

#[test]
fn special_and_known_recipes_are_not_awarded_again() {
    let (_world, player, packets) = player("book_award_again");
    let planks = recipe("oak_planks");
    assert_eq!(player.award_recipes(&[planks]), 1);
    packets.lock().clear();

    assert_eq!(player.award_recipes(&[planks, recipe("repair_item")]), 0);

    assert!(payloads(&packets, C_RECIPE_BOOK_ADD).is_empty());
    assert!(
        !player
            .recipe_book
            .lock()
            .contains(recipe("repair_item").key())
    );
}

#[test]
fn reset_sends_every_display_id_of_the_recipe() {
    let (_world, player, packets) = player("book_reset");
    let cloning = recipe("map_cloning");
    assert_eq!(player.award_recipes(&[cloning]), entries_of(cloning).len());

    assert_eq!(player.reset_recipes(&[cloning]), entries_of(cloning).len());

    assert!(!player.recipe_book.lock().contains(cloning.key()));
    let expected = CRecipeBookRemove {
        recipes: entries_of(cloning).iter().map(|entry| entry.id).collect(),
    };
    assert_eq!(
        payloads(&packets, C_RECIPE_BOOK_REMOVE),
        [encode(&expected)]
    );
}

#[test]
fn initial_send_replaces_and_keeps_highlights() {
    init_vanilla_registry();
    let planks = recipe("oak_planks");
    let table = recipe("crafting_table");
    let mut book = ServerRecipeBook::default();
    book.add_for_test(planks, true);
    book.add_for_test(table, false);
    book.mark_initial_send();

    let Some((_settings, add)) = book.take_initial_send() else {
        panic!("a loaded book is sent once");
    };
    assert!(add.replace);
    assert!(add.entries.iter().all(|entry| !entry.notification));
    let highlighted = |recipe: UntypedRecipeRef| {
        add.entries
            .iter()
            .filter(|entry| entries_of(recipe).contains(entry.contents))
            .all(|entry| entry.highlight)
    };
    assert!(highlighted(planks));
    assert!(!highlighted(table));
    assert!(book.take_initial_send().is_none());
}

#[test]
fn seen_recipe_clears_its_highlight() {
    let (_world, player, _packets) = player("book_seen");
    let planks = recipe("oak_planks");
    assert_eq!(player.award_recipes(&[planks]), 1);

    player.handle_recipe_book_seen_recipe(SRecipeBookSeenRecipe {
        recipe: entries_of(planks)[0].id,
    });

    assert!(!player.recipe_book.lock().is_highlighted(planks.key()));
    assert!(player.recipe_book.lock().contains(planks.key()));
}

#[test]
fn change_settings_updates_the_book_type() {
    let (_world, player, packets) = player("book_settings");

    player.handle_recipe_book_change_settings(SRecipeBookChangeSettings {
        book_type: RecipeBookType::Smoker,
        is_open: true,
        is_filtering: true,
    });
    player.recipe_book.lock().mark_initial_send();
    player.flush_recipe_book();

    assert_eq!(
        payloads(&packets, C_RECIPE_BOOK_SETTINGS),
        [vec![0, 0, 0, 0, 0, 0, 1, 1]]
    );
}

#[test]
fn respawn_copy_keeps_the_book_without_resending() {
    init_vanilla_registry();
    let planks = recipe("oak_planks");
    let mut old = ServerRecipeBook::default();
    old.add_for_test(planks, true);
    old.mark_initial_send();
    let mut fresh = ServerRecipeBook::default();

    fresh.copy_from(&old);

    assert!(fresh.contains(planks.key()));
    assert!(fresh.is_highlighted(planks.key()));
    assert!(fresh.take_initial_send().is_none());
}

#[test]
fn unknown_saved_recipes_are_dropped_on_load() {
    init_vanilla_registry();
    let planks = recipe("oak_planks");
    let saved = super::PersistedRecipeBook {
        recipes: vec![
            planks.key().clone(),
            Identifier::vanilla_static("no_such_recipe"),
        ],
        to_be_displayed: vec![Identifier::vanilla_static("no_such_recipe")],
        ..super::PersistedRecipeBook::default()
    };
    let mut book = ServerRecipeBook::default();

    book.load_untrusted(&saved);

    assert!(book.contains(planks.key()));
    assert!(!book.contains(&Identifier::vanilla_static("no_such_recipe")));
    assert!(!book.is_highlighted(&Identifier::vanilla_static("no_such_recipe")));
    assert!(book.take_initial_send().is_some(), "a loaded book is sent");
    assert_eq!(book.pack().recipes, vec![planks.key().clone()]);
}

#[test]
fn recipe_advancement_reward_unlocks_its_recipe() {
    let (_world, player, packets) = player("book_reward");
    let planks = recipe("oak_planks");
    let key = RECIPES_BUILDING_BLOCKS_OAK_PLANKS.key();

    assert!(player.award_advancement_criterion(key, "has_logs"));

    assert!(player.recipe_book.lock().contains(planks.key()));
    assert_eq!(payloads(&packets, C_RECIPE_BOOK_ADD).len(), 1);
}
