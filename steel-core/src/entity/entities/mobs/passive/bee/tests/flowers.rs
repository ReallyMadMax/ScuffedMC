//! Flowers that harm bees: eyeblossoms poison them, wither roses wither them.

use glam::DVec3;
use steel_registry::blocks::BlockRef;
use steel_registry::item_stack::ItemStack;
use steel_registry::{vanilla_blocks, vanilla_items, vanilla_mob_effects};
use steel_utils::types::{Difficulty, InteractionHand};

use super::{center, field, hold, on_floor, set, spawn_bee, spawn_player};
use crate::behavior::BLOCK_BEHAVIORS;
use crate::entity::{Animal as _, InsideBlockEffectCollector, LivingEntity, MobEffectInstance};

/// Vanilla `EyeblossomBlock.getBeeInteractionEffect`: 25 ticks of poison.
const EYEBLOSSOM_POISON_TICKS: i32 = 25;
/// A poison already running, shorter than the eyeblossom's, which it still leaves be.
const EXISTING_POISON_TICKS: i32 = 10;

fn poison_ticks(bee: &super::super::BeeEntity) -> Option<i32> {
    bee.mob_effect(vanilla_mob_effects::POISON)
        .map(|effect| effect.duration())
}

/// Puts a fresh bee inside `flower` on `difficulty`, returning its poison duration.
fn bee_inside(
    key: &'static str,
    flower: BlockRef,
    difficulty: Difficulty,
    poisoned: bool,
) -> Option<i32> {
    let fixture = field(key);
    let world = &fixture.world;
    world.set_difficulty(difficulty);
    let pos = on_floor(0, 0);
    set(world, pos, flower);
    let bee = spawn_bee(world, center(pos));
    if poisoned {
        bee.add_mob_effect(MobEffectInstance::with_duration(
            vanilla_mob_effects::POISON,
            EXISTING_POISON_TICKS,
            0,
        ));
    }
    let state = world.get_block_state(pos);
    BLOCK_BEHAVIORS.get_behavior(flower).entity_inside(
        state,
        world,
        pos,
        bee.as_ref(),
        &mut InsideBlockEffectCollector::new(),
        true,
    );
    poison_ticks(&bee)
}

#[test]
fn an_open_eyeblossom_poisons_a_bee_inside_it() {
    assert_eq!(
        bee_inside(
            "bee_eyeblossom_open",
            &vanilla_blocks::OPEN_EYEBLOSSOM,
            Difficulty::Normal,
            false
        ),
        Some(EYEBLOSSOM_POISON_TICKS)
    );
}

#[test]
fn eyeblossoms_spare_closed_flowers_poisoned_bees_and_peaceful_worlds() {
    assert_eq!(
        bee_inside(
            "bee_eyeblossom_closed",
            &vanilla_blocks::CLOSED_EYEBLOSSOM,
            Difficulty::Normal,
            false
        ),
        None
    );
    assert_eq!(
        bee_inside(
            "bee_eyeblossom_already_poisoned",
            &vanilla_blocks::OPEN_EYEBLOSSOM,
            Difficulty::Normal,
            true
        ),
        Some(EXISTING_POISON_TICKS),
        "an already poisoned bee keeps its own poison"
    );
    assert_eq!(
        bee_inside(
            "bee_eyeblossom_peaceful",
            &vanilla_blocks::OPEN_EYEBLOSSOM,
            Difficulty::Peaceful,
            false
        ),
        None
    );
}

#[test]
fn feeding_a_bee_an_open_eyeblossom_poisons_it_instead_of_love() {
    let fixture = field("bee_feed_eyeblossom");
    let world = &fixture.world;
    let bee = spawn_bee(world, center(on_floor(0, 0).above()));
    let player = spawn_player(world, center(on_floor(0, 2)));
    hold(&player, ItemStack::new(&vanilla_items::OPEN_EYEBLOSSOM));

    let result = player.interact_on(bee.as_ref(), InteractionHand::MainHand, DVec3::ZERO);
    assert!(result.consumes_action());
    assert!(!bee.is_in_love());
    assert_eq!(poison_ticks(&bee), Some(EYEBLOSSOM_POISON_TICKS));
}
