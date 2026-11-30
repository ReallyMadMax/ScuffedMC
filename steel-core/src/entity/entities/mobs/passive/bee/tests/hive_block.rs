//! Harvesting, breaking and burning a beehive (vanilla `BeehiveBlock`).

use std::sync::Arc;

use glam::DVec3;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::{BlockStateProperties, Direction};
use steel_registry::data_components::vanilla_components::{BEES, BLOCK_STATE};
use steel_registry::item_stack::ItemStack;
use steel_registry::items::ItemRef;
use steel_registry::vanilla_game_rules::BLOCK_DROPS;
use steel_registry::{
    vanilla_block_entity_types, vanilla_blocks, vanilla_enchantments, vanilla_entities,
    vanilla_items,
};
use steel_utils::types::{GameType, InteractionHand, UpdateFlags};
use steel_utils::{BlockPos, BlockStateId, Downcast as _};

use super::{
    bees, center, field, held, hold, honey_level, on_floor, place_hive, set, shared, spawn_bee,
    spawn_player, with_hive,
};
use crate::behavior::{
    BLOCK_BEHAVIORS, BlockHitResult, BlockLootContext, InteractionResult, InventoryAccess,
};
use crate::block_entity::entities::BeehiveBlockEntity;
use crate::entity::entities::{ItemEntity, PigEntity, PrimedTntEntity};
use crate::entity::{Entity, Mob, SharedEntity, next_entity_id};
use crate::inventory::container::Container as _;
use crate::player::Player;
use crate::test_support::{dropped_items, enchanted_item};
use crate::world::World;
use crate::world::explosion::{ExplosionInteraction, ExplosionOptions};

const HIVE: BlockPos = on_floor(0, 0);
const MAX_HONEY: u8 = 5;
/// Vanilla `harvest/beehive` drops this many honeycombs.
const HONEYCOMBS_PER_HARVEST: i32 = 3;
const RESIDENTS: usize = 2;
/// Vanilla `PrimedTnt`'s explosion radius.
const TNT_RADIUS: f32 = 4.0;
/// Big enough to take out the hive, too small to reach the bees around it.
const SMALL_RADIUS: f32 = 1.0;

fn full_hive(world: &Arc<World>) -> BlockStateId {
    place_hive(world, HIVE, Direction::South);
    let full = world
        .get_block_state(HIVE)
        .set_value(&BlockStateProperties::LEVEL_HONEY, MAX_HONEY);
    assert!(world.set_block(HIVE, full, UpdateFlags::UPDATE_ALL));
    full
}

/// Sends `count` fresh bees into the hive.
fn move_in(world: &Arc<World>, count: usize) {
    for _ in 0..count {
        let bee = spawn_bee(world, center(HIVE.south()));
        with_hive(world, HIVE, |hive| hive.add_occupant(&bee));
    }
}

/// Lights a campfire two blocks under the hive, smoking it.
fn smoke(world: &Arc<World>) {
    set(world, HIVE.below(), &vanilla_blocks::AIR);
    let campfire = vanilla_blocks::CAMPFIRE
        .default_state()
        .set_value(&BlockStateProperties::LIT, true);
    assert!(world.set_block(HIVE.below().below(), campfire, UpdateFlags::UPDATE_ALL));
}

fn use_held_item(world: &Arc<World>, player: &Player) -> InteractionResult {
    let state = world.get_block_state(HIVE);
    let hit = BlockHitResult {
        location: HIVE.get_center(),
        direction: steel_utils::Direction::South,
        block_pos: HIVE,
        miss: false,
        inside: false,
        world_border_hit: false,
    };
    let mut inv = InventoryAccess::new(Arc::clone(&player.inventory), InteractionHand::MainHand);
    BLOCK_BEHAVIORS.get_behavior(state.get_block()).use_item_on(
        state,
        world,
        HIVE,
        player,
        InteractionHand::MainHand,
        &hit,
        &mut inv,
    )
}

fn count_of(items: &[SharedEntity], item: ItemRef) -> i32 {
    items
        .iter()
        .filter_map(|entity| entity.downcast_ref::<ItemEntity>())
        .map(ItemEntity::get_item)
        .filter(|stack| stack.is(item))
        .map(|stack| stack.count)
        .sum()
}

fn targets(entity: &SharedEntity, player: &Player) -> bool {
    entity
        .as_mob()
        .and_then(Mob::target)
        .is_some_and(|target| target.id() == player.id())
}

fn hive_bee_count(world: &World) -> usize {
    with_hive(world, HIVE, BeehiveBlockEntity::occupant_count)
}

#[test]
fn shears_take_three_honeycombs_from_a_full_smoked_hive_and_leave_the_bees_be() {
    let fixture = field("beehive_shears_smoked");
    let world = &fixture.world;
    full_hive(world);
    smoke(world);
    move_in(world, RESIDENTS);
    let player = spawn_player(world, center(HIVE.south().south()));
    hold(&player, ItemStack::new(&vanilla_items::SHEARS));

    assert_eq!(use_held_item(world, &player), InteractionResult::Success);
    assert_eq!(honey_level(world, HIVE), 0);
    assert_eq!(
        count_of(
            &dropped_items(world, HIVE.get_center()),
            &vanilla_items::HONEYCOMB
        ),
        HONEYCOMBS_PER_HARVEST
    );
    assert_eq!(held(&player).get_damage_value(), 1, "the shears wear down");
    assert_eq!(hive_bee_count(world), RESIDENTS, "smoked bees stay inside");
}

#[test]
fn bottling_honey_from_an_unsmoked_hive_drives_the_bees_out_at_the_player() {
    let fixture = field("beehive_bottle_unsmoked");
    let world = &fixture.world;
    full_hive(world);
    move_in(world, RESIDENTS);
    let bystander = spawn_bee(world, center(on_floor(3, 3)));
    let player = spawn_player(world, center(HIVE.south().south()));
    hold(
        &player,
        ItemStack::with_count(&vanilla_items::GLASS_BOTTLE, 2),
    );

    assert_eq!(use_held_item(world, &player), InteractionResult::Success);
    assert_eq!(honey_level(world, HIVE), 0);
    assert!(held(&player).is(&vanilla_items::GLASS_BOTTLE));
    assert_eq!(held(&player).count, 1);
    assert!(
        player
            .inventory
            .lock()
            .contains_stack(&ItemStack::new(&vanilla_items::HONEY_BOTTLE)),
        "the honey bottle went to the inventory"
    );
    assert_eq!(hive_bee_count(world), 0);
    let all_bees = bees(world);
    assert_eq!(all_bees.len(), RESIDENTS + 1);
    for bee in &all_bees {
        assert!(targets(bee, &player), "every bee goes for the player");
    }
    assert!(bystander.target().is_some());
}

#[test]
fn the_last_glass_bottle_turns_into_the_honey_bottle_in_hand() {
    let fixture = field("beehive_last_bottle");
    let world = &fixture.world;
    full_hive(world);
    smoke(world);
    let player = spawn_player(world, center(HIVE.south().south()));
    hold(&player, ItemStack::new(&vanilla_items::GLASS_BOTTLE));

    assert_eq!(use_held_item(world, &player), InteractionResult::Success);
    assert!(held(&player).is(&vanilla_items::HONEY_BOTTLE));
}

#[test]
fn a_hive_short_of_full_cannot_be_harvested() {
    let fixture = field("beehive_not_full");
    let world = &fixture.world;
    place_hive(world, HIVE, Direction::South);
    let almost = world
        .get_block_state(HIVE)
        .set_value(&BlockStateProperties::LEVEL_HONEY, MAX_HONEY - 1);
    assert!(world.set_block(HIVE, almost, UpdateFlags::UPDATE_ALL));
    let player = spawn_player(world, center(HIVE.south().south()));
    hold(&player, ItemStack::new(&vanilla_items::SHEARS));

    assert_eq!(
        use_held_item(world, &player),
        InteractionResult::TryEmptyHandInteraction
    );
    assert_eq!(honey_level(world, HIVE), MAX_HONEY - 1);
    assert!(dropped_items(world, HIVE.get_center()).is_empty());
}

#[test]
fn breaking_a_hive_without_silk_touch_drives_out_angry_bees() {
    let fixture = field("beehive_break_plain");
    let world = &fixture.world;
    let state = full_hive(world);
    move_in(world, RESIDENTS);
    let bystander = spawn_bee(world, center(on_floor(3, 3)));
    let player = spawn_player(world, center(HIVE.south().south()));
    let block_entity = world.get_block_entity(HIVE);
    let tool = ItemStack::empty();

    let drops = BlockLootContext::new(world, HIVE)
        .with_tool(&tool)
        .with_block_entity(block_entity.as_deref())
        .get_drops(state);
    assert_eq!(drops.len(), 1);
    assert!(drops[0].get(BEES).is_none_or(|bees| bees.bees().is_empty()));

    set(world, HIVE, &vanilla_blocks::AIR);
    BLOCK_BEHAVIORS
        .get_behavior(state.get_block())
        .player_destroy(world, &player, HIVE, state, block_entity.as_ref(), &tool);
    let all_bees = bees(world);
    assert_eq!(all_bees.len(), RESIDENTS + 1);
    for bee in &all_bees {
        assert!(targets(bee, &player));
    }
    assert!(bystander.target().is_some());
}

#[test]
fn silk_touch_keeps_the_bees_and_honey_in_the_dropped_hive() {
    let fixture = field("beehive_break_silk_touch");
    let world = &fixture.world;
    let state = full_hive(world);
    move_in(world, RESIDENTS);
    let bystander = spawn_bee(world, center(on_floor(3, 3)));
    let player = spawn_player(world, center(HIVE.south().south()));
    let block_entity = world.get_block_entity(HIVE);
    let tool = enchanted_item(
        &vanilla_items::DIAMOND_AXE,
        vanilla_enchantments::SILK_TOUCH.key.clone(),
        1,
    );

    let drops = BlockLootContext::new(world, HIVE)
        .with_tool(&tool)
        .with_block_entity(block_entity.as_deref())
        .get_drops(state);
    assert_eq!(drops.len(), 1);
    assert_eq!(
        drops[0].get(BEES).map(|bees| bees.bees().len()),
        Some(RESIDENTS)
    );
    assert_eq!(
        drops[0]
            .get(BLOCK_STATE)
            .and_then(|properties| properties.get("honey_level").map(ToOwned::to_owned)),
        Some(MAX_HONEY.to_string())
    );

    set(world, HIVE, &vanilla_blocks::AIR);
    BLOCK_BEHAVIORS
        .get_behavior(state.get_block())
        .player_destroy(world, &player, HIVE, state, block_entity.as_ref(), &tool);
    assert_eq!(bees(world).len(), 1, "only the bystander is out");
    assert!(bystander.target().is_none());
}

#[test]
fn a_creative_player_breaking_a_lived_in_hive_keeps_it_as_an_item() {
    let fixture = field("beehive_break_creative");
    let world = &fixture.world;
    let state = full_hive(world);
    move_in(world, RESIDENTS);
    let player = spawn_player(world, center(HIVE.south().south()));
    player.restore_game_modes(GameType::Creative, None);
    player
        .abilities
        .lock()
        .update_for_game_mode(GameType::Creative);
    assert!(world.get_game_rule(&BLOCK_DROPS));

    let _ = BLOCK_BEHAVIORS
        .get_behavior(state.get_block())
        .player_will_destroy(state, world, HIVE, &player);
    let items = dropped_items(world, HIVE.get_center());
    assert_eq!(items.len(), 1);
    let item = items[0]
        .downcast_ref::<ItemEntity>()
        .unwrap_or_else(|| panic!("an item dropped"));
    let stack = item.get_item();
    assert!(stack.is(&vanilla_items::BEEHIVE));
    assert_eq!(
        stack.get(BEES).map(|bees| bees.bees().len()),
        Some(RESIDENTS)
    );
    assert_eq!(
        stack
            .get(BLOCK_STATE)
            .and_then(|properties| properties.get("honey_level").map(ToOwned::to_owned)),
        Some(MAX_HONEY.to_string())
    );
    let corner = DVec3::new(
        f64::from(HIVE.x()),
        f64::from(HIVE.y()),
        f64::from(HIVE.z()),
    );
    assert!(
        item.position().distance(corner) < 1.0e-6,
        "dropped at the corner"
    );
    assert!(item.has_pickup_delay());
}

#[test]
fn a_creative_player_breaking_an_empty_hive_gets_nothing() {
    let fixture = field("beehive_break_creative_empty");
    let world = &fixture.world;
    place_hive(world, HIVE, Direction::South);
    let state = world.get_block_state(HIVE);
    let player = spawn_player(world, center(HIVE.south().south()));
    player.restore_game_modes(GameType::Creative, None);
    player
        .abilities
        .lock()
        .update_for_game_mode(GameType::Creative);

    let _ = BLOCK_BEHAVIORS
        .get_behavior(state.get_block())
        .player_will_destroy(state, world, HIVE, &player);
    assert!(dropped_items(world, HIVE.get_center()).is_empty());
}

#[test]
fn fire_spreading_next_to_a_hive_drives_the_bees_out() {
    let fixture = field("beehive_fire_neighbour");
    let world = &fixture.world;
    place_hive(world, HIVE, Direction::South);
    move_in(world, 1);

    assert!(world.set_block(
        HIVE.east(),
        vanilla_blocks::FIRE.default_state(),
        UpdateFlags::UPDATE_ALL
    ));
    assert_eq!(hive_bee_count(world), 0);
    assert_eq!(bees(world).len(), 1);
}

#[test]
fn tnt_blowing_up_a_hive_drives_the_bees_out() {
    let fixture = field("beehive_tnt");
    let world = &fixture.world;
    place_hive(world, HIVE, Direction::South);
    move_in(world, RESIDENTS);
    let tnt = Arc::new(PrimedTntEntity::new(
        &vanilla_entities::TNT,
        next_entity_id(),
        center(HIVE.east()),
        Arc::downgrade(world),
    ));

    let mut options = ExplosionOptions::new(center(HIVE), TNT_RADIUS, ExplosionInteraction::Tnt);
    options.source = Some(shared(&tnt));
    world.explode(options);

    assert!(world.get_block_state(HIVE).is_air(), "the hive blew up");
    assert_eq!(bees(world).len(), RESIDENTS);
}

#[test]
fn an_explosion_near_a_hive_angers_the_bees_around_it() {
    let fixture = field("beehive_explosion_anger");
    let world = &fixture.world;
    place_hive(world, HIVE, Direction::South);
    let bee = spawn_bee(world, center(on_floor(4, 4)));
    let player = spawn_player(world, center(on_floor(-4, 4)));

    world.explode(ExplosionOptions::new(
        center(HIVE),
        SMALL_RADIUS,
        ExplosionInteraction::Tnt,
    ));

    assert!(
        bee.target()
            .is_some_and(|target| target.id() == player.id()),
        "the bee turns on the only player around"
    );
}

#[test]
fn the_comparator_reads_the_honey_level() {
    let fixture = field("beehive_comparator");
    let world = &fixture.world;
    let state = full_hive(world);
    let behavior = BLOCK_BEHAVIORS.get_behavior(state.get_block());

    assert!(behavior.has_analog_output_signal(state));
    assert_eq!(
        behavior.get_analog_output_signal(state, world, HIVE, steel_utils::Direction::North),
        i32::from(MAX_HONEY)
    );
}

#[test]
fn picking_a_hive_with_data_keeps_its_honey_level() {
    let fixture = field("beehive_pick");
    let world = &fixture.world;
    let state = full_hive(world);
    let behavior = BLOCK_BEHAVIORS.get_behavior(state.get_block());

    let picked = behavior
        .get_clone_item_stack(&vanilla_blocks::BEEHIVE, state, None, true)
        .unwrap_or_else(|| panic!("a beehive can be picked"));
    assert_eq!(
        picked
            .get(BLOCK_STATE)
            .and_then(|properties| properties.get("honey_level").map(ToOwned::to_owned)),
        Some(MAX_HONEY.to_string())
    );
    let plain = behavior
        .get_clone_item_stack(&vanilla_blocks::BEEHIVE, state, None, false)
        .unwrap_or_else(|| panic!("a beehive can be picked"));
    // The item's own default is an empty hive.
    assert_eq!(
        plain
            .get(BLOCK_STATE)
            .and_then(|properties| properties.get("honey_level").map(ToOwned::to_owned)),
        Some("0".to_owned())
    );
}

#[test]
fn the_hive_ticks_its_bees_out_through_its_block_ticker() {
    let fixture = field("beehive_ticker");
    let world = &fixture.world;
    place_hive(world, HIVE, Direction::South);
    let state = world.get_block_state(HIVE);

    assert!(
        BLOCK_BEHAVIORS
            .get_behavior(state.get_block())
            .get_block_entity_ticker(world, state, &vanilla_block_entity_types::BEEHIVE)
            .is_some()
    );
}

#[test]
fn bees_already_after_someone_keep_their_target_when_angered() {
    let fixture = field("beehive_anger_keeps_target");
    let world = &fixture.world;
    full_hive(world);
    move_in(world, 1);
    let busy = spawn_bee(world, center(on_floor(3, 3)));
    let pig = Arc::new(PigEntity::new(
        &vanilla_entities::PIG,
        next_entity_id(),
        center(on_floor(4, 4)),
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<PigEntity>::clone(&pig))
        .expect("the pig attaches to the loaded chunk");
    assert!(busy.set_target(Some(&shared(&pig))));
    let player = spawn_player(world, center(HIVE.south().south()));
    hold(&player, ItemStack::new(&vanilla_items::SHEARS));

    assert_eq!(use_held_item(world, &player), InteractionResult::Success);
    assert_eq!(busy.target().map(|target| target.id()), Some(pig.id()));
}
