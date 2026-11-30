//! Temptation and breeding with sniffer food.

use std::sync::Arc;

use steel_registry::entity_data::SnifferState;
use steel_registry::item_stack::ItemStack;
use steel_registry::{vanilla_blocks, vanilla_entities, vanilla_items};
use steel_utils::types::InteractionHand;
use steel_utils::{BlockPos, Downcast as _};

use super::{
    FLOOR_Y, entities_of_type, field, hold, on_floor, spawn_player, spawn_sniffer, tick, tick_until,
};
use crate::behavior::InteractionResult;
use crate::entity::ai::brain::memory::{self, PlayerHandle};
use crate::entity::entities::{ItemEntity, SnifferEntity};
use crate::entity::{AgeableMob, Animal, Entity, LivingEntity, Mob};
use crate::player::Player;

/// Ticks within which an in-love pair finds each other and breeds.
const BREEDING_TICKS: usize = 600;
/// Ticks within which a sniffer notices and follows a tempting player.
const TEMPT_TICKS: usize = 200;
/// Vanilla `Animal` parents wait this long before breeding again.
const PARENT_AGE_AFTER_BREEDING: i32 = 6000;
const STACK_SIZE: i32 = 64;

#[test]
fn bred_sniffers_drop_a_sniffer_egg_instead_of_a_baby() {
    let fixture = field("sniffer_breeding", &vanilla_blocks::GRASS_BLOCK);
    let world = &fixture.world;
    let player = spawn_player(world, "Breeder", on_floor(20.5, 20.5));
    hold(
        &player,
        ItemStack::with_count(&vanilla_items::TORCHFLOWER_SEEDS, STACK_SIZE),
    );
    let first = spawn_sniffer(world, on_floor(6.5, 8.5));
    let second = spawn_sniffer(world, on_floor(10.5, 8.5));
    for sniffer in [&first, &second] {
        assert_eq!(
            sniffer.mob_interact(&player, InteractionHand::MainHand),
            InteractionResult::SuccessServer,
            "torchflower seeds make sniffers fall in love"
        );
        assert!(sniffer.is_in_love());
    }

    let egg_dropped = || {
        entities_of_type(world, &vanilla_entities::ITEM)
            .iter()
            .any(|entity| {
                entity
                    .as_ref()
                    .downcast_ref::<ItemEntity>()
                    .is_some_and(|item| item.get_item().is(&vanilla_items::SNIFFER_EGG))
            })
    };
    assert!(
        tick_until(world, &[&first, &second], BREEDING_TICKS, egg_dropped),
        "the pair breeds"
    );

    assert_eq!(
        entities_of_type(world, &vanilla_entities::SNIFFER).len(),
        2,
        "no baby sniffer spawns"
    );
    for sniffer in [&first, &second] {
        assert!(!sniffer.is_in_love());
        let age = AgeableMob::get_age(sniffer.as_ref());
        assert!(
            (PARENT_AGE_AFTER_BREEDING - 1..=PARENT_AGE_AFTER_BREEDING).contains(&age),
            "the parent waits to breed again, one tick in at most: {age}"
        );
    }
}

fn walks_to(sniffer: &SnifferEntity, player: &Player) -> bool {
    sniffer
        .living_base()
        .brain()
        .get_memory(&memory::WALK_TARGET)
        .is_some_and(|target| target.target().current_block_position() == player.block_position())
}

#[test]
fn sniffer_food_tempts_sniffers() {
    let fixture = field("sniffer_tempted", &vanilla_blocks::GRASS_BLOCK);
    let world = &fixture.world;
    let start = on_floor(8.5, 8.5);
    let sniffer = spawn_sniffer(world, start);
    let player = spawn_player(world, "Tempter", on_floor(8.5, 14.5));

    hold(&player, ItemStack::new(&vanilla_items::STICK));
    assert!(
        !tick_until(world, &[&sniffer], TEMPT_TICKS, || sniffer.is_tempted()),
        "sticks do not tempt"
    );

    // The sniffer may have wandered up to the player meanwhile, and vanilla
    // `FollowTemptation` erases the walk target inside its close-enough distance.
    sniffer.snap_to(start, 0.0, 0.0);
    hold(&player, ItemStack::new(&vanilla_items::TORCHFLOWER_SEEDS));
    // Idle sniffers also walk to whatever they look at, so a walk target at the
    // player only counts once the temptation is followed.
    assert!(
        tick_until(world, &[&sniffer], TEMPT_TICKS, || sniffer.is_tempted()
            && walks_to(&sniffer, &player)),
        "the sniffer follows the player holding its food"
    );
    assert!(!sniffer.can_sniff(), "tempted sniffers do not sniff");
}

#[test]
fn following_a_temptation_drops_the_spot_being_sniffed_for() {
    let fixture = field("sniffer_tempted_reset", &vanilla_blocks::GRASS_BLOCK);
    let world = &fixture.world;
    let sniffer = spawn_sniffer(world, on_floor(8.5, 8.5));
    let player = spawn_player(world, "Tempter", on_floor(8.5, 14.5));
    hold(&player, ItemStack::new(&vanilla_items::TORCHFLOWER_SEEDS));
    let brain = sniffer.living_base().brain();
    brain.set_memory(
        &memory::SNIFFER_SNIFFING_TARGET,
        BlockPos::new(8, FLOOR_Y, 20),
    );
    // As the tempting sensor would on its next scan.
    brain.set_memory(
        &memory::TEMPTING_PLAYER,
        PlayerHandle::new(Arc::clone(&player)),
    );

    tick(world, &[&sniffer]);

    assert!(walks_to(&sniffer, &player), "the temptation is followed");
    assert!(!brain.has_memory_value(&memory::SNIFFER_SNIFFING_TARGET));
    assert_eq!(sniffer.state(), SnifferState::Idling);
}
