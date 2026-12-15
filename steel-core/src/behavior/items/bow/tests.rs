use std::sync::Arc;

use glam::DVec3;
use steel_registry::item_stack::ItemStack;
use steel_registry::stat::vanilla_stat_types;
use steel_registry::{vanilla_entities, vanilla_items};
use steel_utils::types::{GameType, InteractionHand};
use steel_utils::{ChunkPos, Identifier, WorldAabb};

use super::BowItem;
use crate::behavior::{ITEM_BEHAVIORS, InteractionResult, UseItemContext};
use crate::bootstrap::init_globals;
use crate::entity::{ArrowPickup, Entity as _, LivingEntity as _, SharedEntity};
use crate::player::Player;
use crate::test_support::{
    TestPlayerBuilder, enchanted_item, fresh_test_world, insert_ready_full_chunk,
};
use crate::world::World;

const ARROW_STACK: i32 = 16;
const INVENTORY_ARROW_SLOT: usize = 5;
/// One tick of drawing gives a power of about 0.03, under vanilla's 0.1 minimum.
const QUICK_RELEASE_TICKS: i32 = 1;
const ARROW_SEARCH_SIZE: f64 = 8.0;

fn archer(world: &Arc<World>, game_mode: GameType) -> Arc<Player> {
    init_globals();
    insert_ready_full_chunk(world, ChunkPos::new(0, 0));
    let player = TestPlayerBuilder::new(Arc::clone(world), "Archer", 1).build();
    player.set_client_loaded(true);
    player.restore_game_modes(game_mode, None);
    player.abilities.lock().update_for_game_mode(game_mode);
    player.snap_to(DVec3::new(8.5, 64.0, 8.5), 0.0, 0.0);
    player
        .inventory
        .lock()
        .set_selected_item(ItemStack::new(&vanilla_items::BOW));
    player
}

fn give_arrows(player: &Player, slot: usize, count: i32) {
    player.inventory.lock().with_item_mut(slot, |stack| {
        *stack = ItemStack::with_count(&vanilla_items::ARROW, count);
    });
}

fn use_bow(player: &Arc<Player>, world: &Arc<World>) -> InteractionResult {
    let mut context = UseItemContext::new(
        player,
        InteractionHand::MainHand,
        world,
        Arc::clone(&player.inventory),
    );
    ITEM_BEHAVIORS
        .get_behavior(&vanilla_items::BOW)
        .use_item(&mut context)
}

fn draw_and_release(player: &Arc<Player>, ticks: i32) {
    for _ in 0..ticks {
        let _ = player.living_base().decrement_active_item_use();
    }
    let entity: SharedEntity = Arc::<Player>::clone(player);
    player.release_using_item(&entity);
}

fn arrows_near(world: &World, player: &Player) -> Vec<SharedEntity> {
    world.get_entities_in_aabb_matching(
        &WorldAabb::of_size(
            player.position(),
            ARROW_SEARCH_SIZE,
            ARROW_SEARCH_SIZE,
            ARROW_SEARCH_SIZE,
        ),
        |entity| entity.entity_type() == &vanilla_entities::ARROW,
    )
}

fn inventory_count(player: &Player, slot: usize) -> i32 {
    player.inventory.lock().get_items()[slot].count()
}

fn arrow_pickup(arrow: &SharedEntity) -> ArrowPickup {
    let Some(arrow) = arrow.as_abstract_arrow() else {
        panic!("a bow fires arrows");
    };
    arrow.pickup()
}

#[test]
fn bow_power_eases_up_to_full_draw() {
    assert!(BowItem::get_power_for_time(0).abs() < f32::EPSILON);
    assert!((BowItem::get_power_for_time(10) - 1.25 / 3.0).abs() < 1.0e-6);
    assert!((BowItem::get_power_for_time(20) - 1.0).abs() < f32::EPSILON);
    assert!((BowItem::get_power_for_time(60) - 1.0).abs() < f32::EPSILON);
}

#[test]
fn a_full_draw_fires_a_critical_arrow_from_the_inventory() {
    let fixture = fresh_test_world("bow_full_draw");
    let world = &fixture.world;
    let player = archer(world, GameType::Survival);
    give_arrows(&player, INVENTORY_ARROW_SLOT, ARROW_STACK);

    assert_eq!(use_bow(&player, world), InteractionResult::Consume);
    assert!(player.living_base().is_using_item());
    draw_and_release(&player, BowItem::MAX_DRAW_DURATION);

    let arrows = arrows_near(world, &player);
    assert_eq!(arrows.len(), 1);
    let Some(arrow) = arrows[0].as_abstract_arrow() else {
        panic!("a bow fires arrows");
    };
    assert!(arrow.is_crit_arrow(), "a full draw fires a critical arrow");
    assert_eq!(arrow.pickup(), ArrowPickup::Allowed);
    assert_eq!(
        inventory_count(&player, INVENTORY_ARROW_SLOT),
        ARROW_STACK - 1
    );
    assert_eq!(
        player
            .inventory
            .lock()
            .get_selected_item()
            .get_damage_value(),
        1,
        "each shot wears the bow"
    );
    let bow_used = vanilla_stat_types::ITEM_USED.get(&vanilla_items::BOW);
    assert_eq!(
        player
            .stats()
            .into_iter()
            .find(|(stat, _)| *stat == bow_used)
            .map(|(_, count)| count),
        Some(1)
    );
}

#[test]
fn the_last_arrow_leaves_its_slot_empty() {
    let fixture = fresh_test_world("bow_last_arrow");
    let world = &fixture.world;
    let player = archer(world, GameType::Survival);
    give_arrows(&player, INVENTORY_ARROW_SLOT, 1);

    let _ = use_bow(&player, world);
    draw_and_release(&player, BowItem::MAX_DRAW_DURATION);

    assert_eq!(arrows_near(world, &player).len(), 1);
    assert!(player.inventory.lock().get_items()[INVENTORY_ARROW_SLOT].is_empty());
}

#[test]
fn a_quick_release_fires_nothing() {
    let fixture = fresh_test_world("bow_quick_release");
    let world = &fixture.world;
    let player = archer(world, GameType::Survival);
    give_arrows(&player, INVENTORY_ARROW_SLOT, ARROW_STACK);

    let _ = use_bow(&player, world);
    draw_and_release(&player, QUICK_RELEASE_TICKS);

    assert!(arrows_near(world, &player).is_empty());
    assert_eq!(inventory_count(&player, INVENTORY_ARROW_SLOT), ARROW_STACK);
}

#[test]
fn a_survival_player_without_arrows_cannot_draw() {
    let fixture = fresh_test_world("bow_no_arrows");
    let world = &fixture.world;
    let player = archer(world, GameType::Survival);

    assert_eq!(use_bow(&player, world), InteractionResult::Fail);
    assert!(!player.living_base().is_using_item());
}

#[test]
fn a_creative_player_without_arrows_fires_one_only_creative_players_can_pick_up() {
    let fixture = fresh_test_world("bow_creative");
    let world = &fixture.world;
    let player = archer(world, GameType::Creative);

    assert_eq!(use_bow(&player, world), InteractionResult::Consume);
    draw_and_release(&player, BowItem::MAX_DRAW_DURATION);

    let arrows = arrows_near(world, &player);
    assert_eq!(arrows.len(), 1);
    assert_eq!(arrow_pickup(&arrows[0]), ArrowPickup::CreativeOnly);
}

#[test]
fn arrows_held_in_the_off_hand_are_drawn_first() {
    let fixture = fresh_test_world("bow_off_hand_arrows");
    let world = &fixture.world;
    let player = archer(world, GameType::Survival);
    give_arrows(&player, INVENTORY_ARROW_SLOT, ARROW_STACK);
    player
        .inventory
        .lock()
        .set_offhand_item(ItemStack::with_count(&vanilla_items::SPECTRAL_ARROW, 2));

    let _ = use_bow(&player, world);
    draw_and_release(&player, BowItem::MAX_DRAW_DURATION);

    assert_eq!(player.inventory.lock().get_offhand_item().count(), 1);
    assert_eq!(inventory_count(&player, INVENTORY_ARROW_SLOT), ARROW_STACK);
}

#[test]
fn infinity_keeps_the_arrow() {
    let fixture = fresh_test_world("bow_infinity");
    let world = &fixture.world;
    let player = archer(world, GameType::Survival);
    player.inventory.lock().set_selected_item(enchanted_item(
        &vanilla_items::BOW,
        Identifier::vanilla_static("infinity"),
        1,
    ));
    give_arrows(&player, INVENTORY_ARROW_SLOT, 1);

    let _ = use_bow(&player, world);
    draw_and_release(&player, BowItem::MAX_DRAW_DURATION);

    let arrows = arrows_near(world, &player);
    assert_eq!(arrows.len(), 1);
    assert_eq!(arrow_pickup(&arrows[0]), ArrowPickup::CreativeOnly);
    assert_eq!(inventory_count(&player, INVENTORY_ARROW_SLOT), 1);
}
