//! Giving and taking items, duplication with amethyst, damage and death drops.

use std::sync::Arc;

use glam::DVec3;
use steel_registry::item_stack::ItemStack;
use steel_registry::{vanilla_blocks, vanilla_damage_types, vanilla_items};
use steel_utils::BlockPos;
use steel_utils::types::{GameType, InteractionHand, UpdateFlags};
use steel_utils::{Downcast as _, WorldAabb};

use super::super::AllayEntity;
use super::{
    ALLAY_START, allay, floor, held, hold, interact, items_near, shared, spawn_player, stack, tick,
};
use crate::behavior::InteractionResult;
use crate::entity::ai::brain::memory;
use crate::entity::damage::DamageSource;
use crate::entity::entities::ItemEntity;
use crate::entity::{Entity, LivingEntity, Mob, SharedEntity};
use crate::inventory::container::Container as _;
use crate::player::Player;
use crate::world::World;

/// The live allays around [`ALLAY_START`].
fn allays(world: &World) -> Vec<Arc<dyn Entity>> {
    world.get_entities_in_aabb_matching(
        &WorldAabb::of_size(ALLAY_START, SEARCH_SIZE, SEARCH_SIZE, SEARCH_SIZE),
        |entity| entity.downcast_ref::<AllayEntity>().is_some() && !entity.is_removed(),
    )
}

/// Vanilla `Allay.DUPLICATION_COOLDOWN_TICKS`: five minutes.
const VANILLA_DUPLICATION_COOLDOWN: i64 = 6000;
/// Edge length of the box [`allays`] searches.
const SEARCH_SIZE: f64 = 64.0;

fn liked_player(allay: &AllayEntity) -> Option<uuid::Uuid> {
    allay
        .living_base()
        .brain()
        .get_memory(&memory::LIKED_PLAYER)
}

#[test]
fn giving_an_item_hands_the_allay_one_and_makes_it_like_the_player() {
    let fixture = floor("allay_give_item");
    let world = &fixture.world;
    let allay = allay(world, ALLAY_START);
    let player = spawn_player(world, "Giver", ALLAY_START + DVec3::X);
    hold(&player, stack(&vanilla_items::DIAMOND, 5));

    assert_eq!(interact(&player, &allay), InteractionResult::Success);

    assert!(ItemStack::matches(
        &allay.item_in_hand(),
        &ItemStack::new(&vanilla_items::DIAMOND)
    ));
    assert_eq!(held(&player).count(), 4, "one diamond went to the allay");
    assert_eq!(liked_player(&allay), Some(player.uuid()));
}

#[test]
fn an_empty_hand_takes_the_item_back_and_the_allay_throws_what_it_carries() {
    let fixture = floor("allay_take_item");
    let world = &fixture.world;
    let allay = allay(world, ALLAY_START);
    let player = spawn_player(world, "Taker", ALLAY_START + DVec3::X);
    hold(&player, ItemStack::new(&vanilla_items::DIAMOND));
    assert_eq!(interact(&player, &allay), InteractionResult::Success);
    let _ = allay
        .inventory
        .lock()
        .add_item(&stack(&vanilla_items::DIAMOND, 3));

    assert_eq!(interact(&player, &allay), InteractionResult::Success);

    assert!(allay.item_in_hand().is_empty());
    assert!(
        held(&player).is(&vanilla_items::DIAMOND),
        "the diamond came back"
    );
    assert!(allay.inventory.lock().is_empty());
    assert_eq!(liked_player(&allay), None, "it forgot the player");
    let thrown: i32 = items_near(world, allay.position())
        .iter()
        .filter_map(|entity| entity.downcast_ref::<ItemEntity>())
        .map(|item| item.get_item().count())
        .sum();
    assert_eq!(thrown, 3, "the carried diamonds were thrown out");
}

#[test]
fn only_the_main_hand_takes_the_item_back() {
    let fixture = floor("allay_take_offhand");
    let world = &fixture.world;
    let allay = allay(world, ALLAY_START);
    let player = spawn_player(world, "Offhand", ALLAY_START + DVec3::X);
    hold(&player, ItemStack::new(&vanilla_items::DIAMOND));
    assert_eq!(interact(&player, &allay), InteractionResult::Success);

    let result = player.interact_on(allay.as_ref(), InteractionHand::OffHand, DVec3::ZERO);

    assert_eq!(result, InteractionResult::Pass);
    assert!(allay.item_in_hand().is(&vanilla_items::DIAMOND));
}

#[test]
fn a_dancing_allay_duplicates_with_an_amethyst_shard_then_cools_down() {
    let fixture = floor("allay_duplicate");
    let world = &fixture.world;
    let allay = allay(world, ALLAY_START);
    let player = spawn_player(world, "Duplicator", ALLAY_START + DVec3::X);
    world.set_block(
        BlockPos::new(8, 64, 8),
        vanilla_blocks::JUKEBOX.default_state(),
        UpdateFlags::UPDATE_NONE,
    );
    allay.set_jukebox_playing(BlockPos::new(8, 64, 8), true);
    assert!(allay.is_dancing());
    hold(&player, stack(&vanilla_items::AMETHYST_SHARD, 2));

    assert_eq!(interact(&player, &allay), InteractionResult::Success);

    assert_eq!(allays(world).len(), 2, "a second allay appeared");
    let copy = allays(world)
        .into_iter()
        .find(|entity| entity.id() != allay.id())
        .expect("the duplicate exists");
    let copy = copy.downcast_ref::<AllayEntity>().expect("it is an allay");
    assert!(copy.is_persistence_required());
    assert_eq!(copy.duplication_cooldown(), VANILLA_DUPLICATION_COOLDOWN);
    assert_eq!(allay.duplication_cooldown(), VANILLA_DUPLICATION_COOLDOWN);
    assert!(!allay.can_duplicate());
    assert_eq!(held(&player).count(), 1, "one shard was used");
    assert!(allay.item_in_hand().is_empty(), "the shard was not given");

    // On cooldown, the shard is just given to the empty-handed allay instead.
    assert_eq!(interact(&player, &allay), InteractionResult::Success);
    assert_eq!(allays(world).len(), 2, "no third allay");
    assert!(allay.item_in_hand().is(&vanilla_items::AMETHYST_SHARD));
}

#[test]
fn the_duplication_cooldown_counts_down_to_allowing_it_again() {
    let fixture = floor("allay_duplicate_cooldown");
    let world = &fixture.world;
    let allay = allay(world, ALLAY_START);
    allay.set_duplication_cooldown(2);
    assert!(!allay.can_duplicate());
    let entity = shared(&allay);

    tick(world, &[&entity]);
    assert!(!allay.can_duplicate(), "one tick left");
    tick(world, &[&entity]);

    assert_eq!(allay.duplication_cooldown(), 0);
    assert!(allay.can_duplicate());
}

#[test]
fn an_allay_that_is_not_dancing_takes_the_shard_instead_of_duplicating() {
    let fixture = floor("allay_shard_not_dancing");
    let world = &fixture.world;
    let allay = allay(world, ALLAY_START);
    let player = spawn_player(world, "NoDance", ALLAY_START + DVec3::X);
    hold(&player, ItemStack::new(&vanilla_items::AMETHYST_SHARD));

    assert_eq!(interact(&player, &allay), InteractionResult::Success);

    assert_eq!(allays(world).len(), 1);
    assert!(allay.item_in_hand().is(&vanilla_items::AMETHYST_SHARD));
}

#[test]
fn creative_players_keep_the_item_they_give() {
    let fixture = floor("allay_give_creative");
    let world = &fixture.world;
    let allay = allay(world, ALLAY_START);
    let player = spawn_player(world, "Creator", ALLAY_START + DVec3::X);
    player.restore_game_modes(GameType::Creative, None);
    hold(&player, stack(&vanilla_items::DIAMOND, 5));

    assert_eq!(interact(&player, &allay), InteractionResult::Success);

    assert!(allay.item_in_hand().is(&vanilla_items::DIAMOND));
    assert_eq!(held(&player).count(), 5);
}

#[test]
fn the_liked_player_cannot_hurt_the_allay_but_others_can() {
    let fixture = floor("allay_liked_player_harmless");
    let world = &fixture.world;
    let allay = allay(world, ALLAY_START);
    let liked = spawn_player(world, "Friend", ALLAY_START + DVec3::X);
    let stranger = spawn_player(world, "Stranger", ALLAY_START - DVec3::X);
    hold(&liked, ItemStack::new(&vanilla_items::DIAMOND));
    assert_eq!(interact(&liked, &allay), InteractionResult::Success);
    let liked_entity: SharedEntity = Arc::<Player>::clone(&liked);
    let stranger_entity: SharedEntity = Arc::<Player>::clone(&stranger);

    assert!(!allay.hurt_server(
        world,
        &DamageSource::direct(&vanilla_damage_types::PLAYER_ATTACK, liked_entity),
        1.0
    ));
    assert!(allay.hurt_server(
        world,
        &DamageSource::direct(&vanilla_damage_types::PLAYER_ATTACK, stranger_entity),
        1.0
    ));
    assert!(allay.is_allied_to(liked.as_ref()));
    assert!(
        liked.is_allied_to(allay.as_ref()),
        "alliance goes both ways"
    );
    assert!(!allay.is_allied_to(stranger.as_ref()));
}

#[test]
fn a_dead_allay_drops_its_item_and_what_it_carries() {
    let fixture = floor("allay_death_drops");
    let world = &fixture.world;
    let allay = allay(world, ALLAY_START);
    let player = spawn_player(world, "Mourner", ALLAY_START + DVec3::new(6.0, 0.0, 0.0));
    hold(&player, ItemStack::new(&vanilla_items::DIAMOND));
    assert_eq!(interact(&player, &allay), InteractionResult::Success);
    let _ = allay
        .inventory
        .lock()
        .add_item(&stack(&vanilla_items::DIAMOND, 2));

    assert!(allay.hurt_server(
        world,
        &DamageSource::environment(&vanilla_damage_types::GENERIC_KILL),
        f32::MAX
    ));

    let dropped: i32 = items_near(world, allay.position())
        .iter()
        .filter_map(|entity| entity.downcast_ref::<ItemEntity>())
        .filter(|item| item.get_item().is(&vanilla_items::DIAMOND))
        .map(|item| item.get_item().count())
        .sum();
    assert_eq!(dropped, 3, "the held diamond and both carried ones");
    assert!(allay.item_in_hand().is_empty());
}

#[test]
fn it_heals_every_half_second() {
    let fixture = floor("allay_heals");
    let world = &fixture.world;
    let allay = allay(world, ALLAY_START);
    allay.set_health(10.0);
    let entity = shared(&allay);

    for _ in 0..20 {
        tick(world, &[&entity]);
    }

    assert!(
        (allay.get_health() - 12.0).abs() < f32::EPSILON,
        "{}",
        allay.get_health()
    );
}

#[test]
fn it_never_despawns_and_only_picks_up_loot_while_holding_an_item() {
    let fixture = floor("allay_loot_rules");
    let world = &fixture.world;
    let allay = allay(world, ALLAY_START);
    assert!(!allay.remove_when_far_away(f64::MAX));
    assert!(!allay.can_pick_up_loot(), "empty-handed");

    let player = spawn_player(world, "Looter", ALLAY_START + DVec3::X);
    hold(&player, ItemStack::new(&vanilla_items::DIAMOND));
    assert_eq!(interact(&player, &allay), InteractionResult::Success);
    assert!(allay.can_pick_up_loot());

    allay
        .living_base()
        .brain()
        .set_memory(&memory::ITEM_PICKUP_COOLDOWN_TICKS, 10);
    assert!(!allay.can_pick_up_loot(), "just threw an item");
}
