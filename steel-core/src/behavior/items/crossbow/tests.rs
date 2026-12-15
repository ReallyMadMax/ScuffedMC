use std::sync::Arc;

use glam::DVec3;
use steel_registry::data_components::vanilla_components::CHARGED_PROJECTILES;
use steel_registry::item_stack::ItemStack;
use steel_registry::stat::vanilla_stat_types;
use steel_registry::{vanilla_entities, vanilla_items};
use steel_utils::types::{GameType, InteractionHand};
use steel_utils::{ChunkPos, WorldAabb};

use super::CrossbowItem;
use crate::behavior::{ITEM_BEHAVIORS, InteractionResult, UseItemContext};
use crate::bootstrap::init_globals;
use crate::entity::{Entity as _, LivingEntity as _, SharedEntity};
use crate::player::Player;
use crate::test_support::{TestPlayerBuilder, fresh_test_world, insert_ready_full_chunk};
use crate::world::World;

const ARROW_STACK: i32 = 16;
const INVENTORY_ARROW_SLOT: usize = 5;
const ARROW_SEARCH_SIZE: f64 = 8.0;

fn crossbowman(world: &Arc<World>) -> Arc<Player> {
    init_globals();
    insert_ready_full_chunk(world, ChunkPos::new(0, 0));
    let player = TestPlayerBuilder::new(Arc::clone(world), "Crossbowman", 1).build();
    player.set_client_loaded(true);
    player.restore_game_modes(GameType::Survival, None);
    player
        .abilities
        .lock()
        .update_for_game_mode(GameType::Survival);
    player.snap_to(DVec3::new(8.5, 64.0, 8.5), 0.0, 0.0);
    player
        .inventory
        .lock()
        .set_selected_item(ItemStack::new(&vanilla_items::CROSSBOW));
    player
}

fn give_arrows(player: &Player) {
    player
        .inventory
        .lock()
        .with_item_mut(INVENTORY_ARROW_SLOT, |stack| {
            *stack = ItemStack::with_count(&vanilla_items::ARROW, ARROW_STACK);
        });
}

fn use_crossbow(player: &Arc<Player>, world: &Arc<World>) -> InteractionResult {
    let mut context = UseItemContext::new(
        player,
        InteractionHand::MainHand,
        world,
        Arc::clone(&player.inventory),
    );
    ITEM_BEHAVIORS
        .get_behavior(&vanilla_items::CROSSBOW)
        .use_item(&mut context)
}

fn hold_until_loaded(player: &Arc<Player>) {
    let entity: SharedEntity = Arc::<Player>::clone(player);
    let charge_ticks =
        CrossbowItem::charge_duration(&ItemStack::new(&vanilla_items::CROSSBOW), player.as_ref());
    for _ in 0..charge_ticks {
        player.tick_living_entity(&entity);
    }
    player.release_using_item(&entity);
}

fn held_crossbow(player: &Player) -> ItemStack {
    player.inventory.lock().get_selected_item().clone()
}

fn arrows_near(world: &World, player: &Player) -> usize {
    world
        .get_entities_in_aabb_matching(
            &WorldAabb::of_size(
                player.position(),
                ARROW_SEARCH_SIZE,
                ARROW_SEARCH_SIZE,
                ARROW_SEARCH_SIZE,
            ),
            |entity| entity.entity_type() == &vanilla_entities::ARROW,
        )
        .len()
}

#[test]
fn a_player_loads_a_crossbow_by_holding_it_and_fires_with_the_next_use() {
    let fixture = fresh_test_world("crossbow_player_load_fire");
    let world = &fixture.world;
    let player = crossbowman(world);
    give_arrows(&player);

    assert_eq!(use_crossbow(&player, world), InteractionResult::Consume);
    hold_until_loaded(&player);
    assert!(CrossbowItem::is_charged(&held_crossbow(&player)));
    assert_eq!(
        player.inventory.lock().get_items()[INVENTORY_ARROW_SLOT].count(),
        ARROW_STACK - 1
    );

    assert_eq!(use_crossbow(&player, world), InteractionResult::Consume);
    assert!(!player.living_base().is_using_item());
    assert_eq!(arrows_near(world, &player), 1);
    let crossbow = held_crossbow(&player);
    assert!(!CrossbowItem::is_charged(&crossbow));
    assert_eq!(
        crossbow.get_damage_value(),
        1,
        "the shot wears the crossbow"
    );
    let crossbow_used = vanilla_stat_types::ITEM_USED.get(&vanilla_items::CROSSBOW);
    assert_eq!(
        player
            .stats()
            .into_iter()
            .find(|(stat, _)| *stat == crossbow_used)
            .map(|(_, count)| count),
        Some(1)
    );
}

#[test]
fn a_player_without_ammo_cannot_load_a_crossbow() {
    let fixture = fresh_test_world("crossbow_player_no_ammo");
    let world = &fixture.world;
    let player = crossbowman(world);

    assert_eq!(use_crossbow(&player, world), InteractionResult::Fail);
    assert!(!player.living_base().is_using_item());
}

#[test]
fn a_rocket_held_in_the_off_hand_loads_before_inventory_arrows() {
    let fixture = fresh_test_world("crossbow_player_rocket");
    let world = &fixture.world;
    let player = crossbowman(world);
    give_arrows(&player);
    player
        .inventory
        .lock()
        .set_offhand_item(ItemStack::with_count(&vanilla_items::FIREWORK_ROCKET, 2));

    let _ = use_crossbow(&player, world);
    hold_until_loaded(&player);

    let crossbow = held_crossbow(&player);
    let Some(charged) = crossbow.get(CHARGED_PROJECTILES) else {
        panic!("a full hold loads the crossbow");
    };
    assert!(
        charged
            .items()
            .iter()
            .all(|item| item.create().is(&vanilla_items::FIREWORK_ROCKET))
    );
    assert_eq!(player.inventory.lock().get_offhand_item().count(), 1);
    assert_eq!(
        player.inventory.lock().get_items()[INVENTORY_ARROW_SLOT].count(),
        ARROW_STACK
    );
}
