use std::sync::Arc;

use glam::DVec3;
use steel_registry::item_stack::ItemStack;
use steel_registry::stat::vanilla_stat_types;
use steel_registry::{vanilla_blocks, vanilla_entities, vanilla_items};
use steel_utils::types::{GameType, InteractionHand, UpdateFlags};
use steel_utils::{BlockPos, ChunkPos, Identifier, WorldAabb};

use super::{RIPTIDE_SPIN_TICKS, THROW_THRESHOLD_TIME};
use crate::behavior::{ITEM_BEHAVIORS, InteractionResult, UseItemContext};
use crate::bootstrap::init_globals;
use crate::entity::entities::PigEntity;
use crate::entity::{ArrowPickup, Entity as _, LivingEntity as _, SharedEntity, next_entity_id};
use crate::player::{Player, ResetReason};
use crate::test_support::{
    TestPlayerBuilder, enchanted_item, fresh_test_world, insert_ready_full_chunk,
};
use crate::world::World;

const TRIDENT_SEARCH_SIZE: f64 = 8.0;
/// Riptide I launches at vanilla's base strength of 1.5.
const RIPTIDE_I_STRENGTH: f64 = 1.5;
const PLAYER_FEET: BlockPos = BlockPos::new(8, 64, 8);

fn thrower(world: &Arc<World>, game_mode: GameType, trident: ItemStack) -> Arc<Player> {
    init_globals();
    insert_ready_full_chunk(world, ChunkPos::new(0, 0));
    let player = TestPlayerBuilder::new(Arc::clone(world), "Thrower", next_entity_id()).build();
    player.set_client_loaded(true);
    player.restore_game_modes(game_mode, None);
    player.abilities.lock().update_for_game_mode(game_mode);
    player.snap_to(DVec3::new(8.5, 64.0, 8.5), 0.0, 0.0);
    player.inventory.lock().set_selected_item(trident);
    player
}

fn use_trident(player: &Arc<Player>, world: &Arc<World>) -> InteractionResult {
    let mut context = UseItemContext::new(
        player,
        InteractionHand::MainHand,
        world,
        Arc::clone(&player.inventory),
    );
    ITEM_BEHAVIORS
        .get_behavior(&vanilla_items::TRIDENT)
        .use_item(&mut context)
}

fn hold_and_release(player: &Arc<Player>, ticks: i32) {
    for _ in 0..ticks {
        let _ = player.living_base().decrement_active_item_use();
    }
    let entity: SharedEntity = Arc::<Player>::clone(player);
    player.release_using_item(&entity);
}

fn thrown_tridents(world: &World, player: &Player) -> Vec<SharedEntity> {
    world.get_entities_in_aabb_matching(
        &WorldAabb::of_size(
            player.position(),
            TRIDENT_SEARCH_SIZE,
            TRIDENT_SEARCH_SIZE,
            TRIDENT_SEARCH_SIZE,
        ),
        |entity| entity.entity_type() == &vanilla_entities::TRIDENT,
    )
}

fn held(player: &Player) -> ItemStack {
    player.inventory.lock().get_selected_item().clone()
}

fn pickup(trident: &SharedEntity) -> ArrowPickup {
    let Some(arrow) = trident.as_abstract_arrow() else {
        panic!("a thrown trident is an arrow");
    };
    arrow.pickup()
}

#[test]
fn a_trident_held_long_enough_is_thrown_worn_by_one() {
    let fixture = fresh_test_world("trident_throw");
    let world = &fixture.world;
    let player = thrower(
        world,
        GameType::Survival,
        ItemStack::new(&vanilla_items::TRIDENT),
    );

    assert_eq!(use_trident(&player, world), InteractionResult::Consume);
    hold_and_release(&player, THROW_THRESHOLD_TIME);

    let tridents = thrown_tridents(world, &player);
    assert_eq!(tridents.len(), 1);
    assert_eq!(pickup(&tridents[0]), ArrowPickup::Allowed);
    let Some(thrown) = tridents[0].as_abstract_arrow() else {
        panic!("a thrown trident is an arrow");
    };
    assert_eq!(thrown.pickup_item_stack_origin().get_damage_value(), 1);
    assert!(held(&player).is_empty(), "the trident leaves the hand");
    let trident_used = vanilla_stat_types::ITEM_USED.get(&vanilla_items::TRIDENT);
    assert_eq!(
        player
            .stats()
            .into_iter()
            .find(|(stat, _)| *stat == trident_used)
            .map(|(_, count)| count),
        Some(1)
    );
}

#[test]
fn a_trident_released_too_soon_stays_in_hand() {
    let fixture = fresh_test_world("trident_too_soon");
    let world = &fixture.world;
    let player = thrower(
        world,
        GameType::Survival,
        ItemStack::new(&vanilla_items::TRIDENT),
    );

    let _ = use_trident(&player, world);
    hold_and_release(&player, THROW_THRESHOLD_TIME - 1);

    assert!(thrown_tridents(world, &player).is_empty());
    assert!(held(&player).is(&vanilla_items::TRIDENT));
}

#[test]
fn a_creative_throw_keeps_the_trident_in_hand() {
    let fixture = fresh_test_world("trident_creative");
    let world = &fixture.world;
    let player = thrower(
        world,
        GameType::Creative,
        ItemStack::new(&vanilla_items::TRIDENT),
    );

    let _ = use_trident(&player, world);
    hold_and_release(&player, THROW_THRESHOLD_TIME);

    let tridents = thrown_tridents(world, &player);
    assert_eq!(tridents.len(), 1);
    assert_eq!(pickup(&tridents[0]), ArrowPickup::CreativeOnly);
    assert!(held(&player).is(&vanilla_items::TRIDENT));
    assert_eq!(held(&player).get_damage_value(), 0);
}

#[test]
fn a_trident_one_use_from_breaking_cannot_be_used() {
    let fixture = fresh_test_world("trident_about_to_break");
    let world = &fixture.world;
    let mut trident = ItemStack::new(&vanilla_items::TRIDENT);
    trident.set_damage_value(trident.get_max_damage() - 1);
    let player = thrower(world, GameType::Survival, trident);

    assert_eq!(use_trident(&player, world), InteractionResult::Fail);
    assert!(!player.living_base().is_using_item());
}

#[test]
fn a_riptide_trident_cannot_be_used_on_dry_land() {
    let fixture = fresh_test_world("trident_riptide_dry");
    let world = &fixture.world;
    let trident = enchanted_item(
        &vanilla_items::TRIDENT,
        Identifier::vanilla_static("riptide"),
        1,
    );
    let player = thrower(world, GameType::Survival, trident);

    assert_eq!(use_trident(&player, world), InteractionResult::Fail);
}

fn riptide_trident() -> ItemStack {
    enchanted_item(
        &vanilla_items::TRIDENT,
        Identifier::vanilla_static("riptide"),
        1,
    )
}

fn wade_into_water(world: &Arc<World>, player: &Player) {
    assert!(world.set_block(
        PLAYER_FEET,
        vanilla_blocks::WATER.default_state(),
        UpdateFlags::UPDATE_NONE,
    ));
    let _ = player.refresh_fluid_contact();
}

fn launch_with_riptide(world: &Arc<World>) -> Arc<Player> {
    let player = thrower(world, GameType::Survival, riptide_trident());
    assert!(world.add_player(Arc::clone(&player), ResetReason::InitialJoin));
    wade_into_water(world, &player);
    assert_eq!(use_trident(&player, world), InteractionResult::Consume);
    hold_and_release(&player, THROW_THRESHOLD_TIME);
    player
}

#[test]
fn riptide_in_water_launches_the_player_into_a_spin_attack() {
    let fixture = fresh_test_world("trident_riptide_launch");
    let world = &fixture.world;
    let player = launch_with_riptide(world);

    assert!(
        thrown_tridents(world, &player).is_empty(),
        "riptide keeps the trident"
    );
    assert!(held(&player).is(&vanilla_items::TRIDENT));
    assert_eq!(held(&player).get_damage_value(), 1);
    assert!(player.is_auto_spin_attack());
    let velocity = player.velocity();
    assert!(
        (velocity.z - RIPTIDE_I_STRENGTH).abs() < 1.0e-6,
        "a player facing south is launched south, got {velocity}"
    );
}

#[test]
fn a_spin_attack_hits_the_first_living_entity_it_touches_then_ends() {
    let fixture = fresh_test_world("trident_riptide_hit");
    let world = &fixture.world;
    let player = launch_with_riptide(world);
    let pig = Arc::new(PigEntity::new(
        &vanilla_entities::PIG,
        next_entity_id(),
        player.position(),
        Arc::downgrade(world),
    ));
    let pig_entity: SharedEntity = Arc::<PigEntity>::clone(&pig);
    assert!(world.try_add_entity(Arc::clone(&pig_entity)).is_ok());

    let entity: SharedEntity = Arc::<Player>::clone(&player);
    let _ = player.ai_step(&entity);

    assert!(
        pig.get_health() < pig.get_max_health(),
        "the spin hurts the pig"
    );
    assert!(!player.is_auto_spin_attack());
    assert!(
        player.velocity().z < 0.0,
        "the hit bounces the player back, got {}",
        player.velocity()
    );
}

#[test]
fn a_spin_attack_that_touches_nothing_ends_after_its_ticks() {
    let fixture = fresh_test_world("trident_riptide_timeout");
    let world = &fixture.world;
    let player = launch_with_riptide(world);
    let entity: SharedEntity = Arc::<Player>::clone(&player);

    for _ in 1..RIPTIDE_SPIN_TICKS {
        let _ = player.ai_step(&entity);
    }
    assert!(player.is_auto_spin_attack());
    let _ = player.ai_step(&entity);
    assert!(!player.is_auto_spin_attack());
}
