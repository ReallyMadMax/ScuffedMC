//! Liking a note block by hearing it and bringing items to it.

use std::sync::Arc;

use glam::DVec3;
use steel_registry::item_stack::ItemStack;
use steel_registry::{vanilla_blocks, vanilla_game_events, vanilla_items};
use steel_utils::types::UpdateFlags;
use steel_utils::{BlockPos, Downcast as _, GlobalPos};

use super::super::{AllayAi, AllayEntity};
use super::{
    ALLAY_START, FLOOR_Y, MAX_AI_TICKS, allay, floor, hold, interact, items_near, shared,
    spawn_player, stack, tick, tick_until,
};
use crate::behavior::InteractionResult;
use crate::entity::ai::brain::behavior::PositionTracker;
use crate::entity::ai::brain::memory;
use crate::entity::entities::ItemEntity;
use crate::entity::{Entity, LivingEntity, SharedEntity};
use crate::player::Player;
use crate::test_support::use_block;
use crate::world::World;
use crate::world::game_event::GameEventContext;
use crate::world::game_event::vibrations::VibrationSystem as _;

/// Ticks a vibration may take to reach the allay from a nearby note block.
const MAX_VIBRATION_TICKS: usize = 40;

/// Places a note block on the floor at `(x, z)`.
fn note_block(world: &Arc<World>, x: i32, z: i32) -> BlockPos {
    let pos = BlockPos::new(x, FLOOR_Y + 1, z);
    assert!(world.set_block(
        pos,
        vanilla_blocks::NOTE_BLOCK.default_state(),
        UpdateFlags::UPDATE_NONE
    ));
    pos
}

fn liked_noteblock(allay: &AllayEntity) -> Option<GlobalPos> {
    allay
        .living_base()
        .brain()
        .get_memory(&memory::LIKED_NOTEBLOCK_POSITION)
}

fn noteblock_cooldown(allay: &AllayEntity) -> Option<i32> {
    allay
        .living_base()
        .brain()
        .get_memory(&memory::LIKED_NOTEBLOCK_COOLDOWN_TICKS)
}

/// Plays `pos` and ticks `allay` until it hears it.
fn play_and_listen(world: &Arc<World>, player: &Player, allay: &Arc<AllayEntity>, pos: BlockPos) {
    use_block(world, pos, player);
    let entity: SharedEntity = shared(allay);
    let _ = tick_until(world, &[&entity], MAX_VIBRATION_TICKS, || {
        noteblock_cooldown(allay)
            .is_some_and(|ticks| ticks >= super::super::ai::TIME_TO_FORGET_NOTEBLOCK - 1)
    });
}

#[test]
fn the_first_note_block_it_hears_becomes_the_liked_one() {
    let fixture = floor("allay_hears_note_block");
    let world = &fixture.world;
    let allay = allay(world, ALLAY_START);
    let player = spawn_player(world, "Musician", ALLAY_START + DVec3::new(0.0, -2.0, 4.0));
    let pos = note_block(world, 12, 8);

    play_and_listen(world, &player, &allay, pos);

    assert_eq!(
        liked_noteblock(&allay),
        Some(GlobalPos::new(world.key.clone(), pos))
    );
}

#[test]
fn once_one_is_liked_others_go_unheard_and_the_liked_one_stays_fresh() {
    let fixture = floor("allay_liked_note_block_only");
    let world = &fixture.world;
    let allay = allay(world, ALLAY_START);
    let player = spawn_player(world, "Conductor", ALLAY_START + DVec3::new(0.0, -2.0, 4.0));
    let liked = note_block(world, 12, 8);
    let other = note_block(world, 4, 8);
    play_and_listen(world, &player, &allay, liked);
    let entity: SharedEntity = shared(&allay);
    for _ in 0..50 {
        tick(world, &[&entity]);
    }
    let cooled = noteblock_cooldown(&allay).expect("still liked");
    assert!(cooled < super::super::ai::TIME_TO_FORGET_NOTEBLOCK - 40);

    use_block(world, other, &player);
    for _ in 0..MAX_VIBRATION_TICKS {
        tick(world, &[&entity]);
    }
    assert_eq!(
        liked_noteblock(&allay),
        Some(GlobalPos::new(world.key.clone(), liked)),
        "the other note block did not win it over"
    );
    assert!(
        noteblock_cooldown(&allay).is_some_and(|ticks| ticks < cooled),
        "nor kept the liked one fresh"
    );

    play_and_listen(world, &player, &allay, liked);
    assert!(
        noteblock_cooldown(&allay)
            .is_some_and(|ticks| ticks >= super::super::ai::TIME_TO_FORGET_NOTEBLOCK - 1),
        "hearing it again refreshed it"
    );
}

#[test]
fn items_go_above_a_fresh_liked_note_block_rather_than_to_the_player() {
    let fixture = floor("allay_deposit_target");
    let world = &fixture.world;
    let allay = allay(world, ALLAY_START);
    let player = spawn_player(world, "Depositor", ALLAY_START + DVec3::X);
    hold(&player, ItemStack::new(&vanilla_items::DIAMOND));
    assert_eq!(interact(&player, &allay), InteractionResult::Success);
    let pos = note_block(world, 12, 8);
    AllayAi::hear_noteblock(&allay, world, pos);

    let Some(target @ PositionTracker::Block(_)) = AllayAi::get_item_deposit_position(&allay)
    else {
        panic!("the note block is the deposit target");
    };
    assert_eq!(target.current_block_position(), pos.above());

    assert!(world.set_block(
        pos,
        vanilla_blocks::STONE.default_state(),
        UpdateFlags::UPDATE_NONE
    ));
    let Some(PositionTracker::Entity(target)) = AllayAi::get_item_deposit_position(&allay) else {
        panic!("the player is the deposit target once the note block is gone");
    };
    assert_eq!(target.entity().id(), player.id());
    assert_eq!(
        liked_noteblock(&allay),
        None,
        "the broken note block is forgotten"
    );
}

#[test]
fn a_silent_note_block_is_forgotten() {
    let fixture = floor("allay_forgets_note_block");
    let world = &fixture.world;
    let allay = allay(world, ALLAY_START);
    let pos = note_block(world, 12, 8);
    AllayAi::hear_noteblock(&allay, world, pos);
    let entity: SharedEntity = shared(&allay);

    let forgot = tick_until(world, &[&entity], MAX_AI_TICKS, || {
        noteblock_cooldown(&allay).is_none()
    });

    assert!(forgot, "the cooldown ran out");
    assert!(AllayAi::get_item_deposit_position(&allay).is_none());
    assert_eq!(liked_noteblock(&allay), None);
}

/// Stress-tested: carried items are thrown onto the liked note block.
#[test]
fn it_brings_carried_items_to_the_liked_note_block() {
    let fixture = floor("allay_delivers_to_note_block");
    let world = &fixture.world;
    let allay = allay(world, ALLAY_START);
    let player = spawn_player(
        world,
        "Remote",
        DVec3::new(-10.5, f64::from(FLOOR_Y + 1), 8.5),
    );
    hold(&player, ItemStack::new(&vanilla_items::DIAMOND));
    assert_eq!(interact(&player, &allay), InteractionResult::Success);
    let pos = note_block(world, 20, 8);
    let entity: SharedEntity = shared(&allay);
    let _ = allay
        .inventory
        .lock()
        .add_item(&stack(&vanilla_items::DIAMOND, 1));

    let delivered = tick_until(world, &[&entity], MAX_AI_TICKS, || {
        if allay
            .living_base()
            .brain()
            .get_memory(&memory::LIKED_NOTEBLOCK_COOLDOWN_TICKS)
            .is_none()
        {
            AllayAi::hear_noteblock(&allay, world, pos);
        }
        allay.inventory_items().is_empty()
    });

    assert!(delivered, "the allay threw its diamond");
    let thrown = items_near(world, pos.get_center());
    let thrown: Vec<_> = thrown
        .iter()
        .filter(|item| {
            item.downcast_ref::<ItemEntity>()
                .is_some_and(|item| item.get_thrower() == Some(allay.uuid()))
        })
        .collect();
    assert_eq!(thrown.len(), 1);
    assert!(
        thrown[0].position().distance(pos.get_center()) < 6.0,
        "thrown at the note block: {:?}",
        thrown[0].position()
    );
}

#[test]
fn hearing_another_note_block_neither_wins_it_over_nor_refreshes_the_liked_one() {
    let fixture = floor("allay_hears_other_note_block");
    let world = &fixture.world;
    let allay = allay(world, ALLAY_START);
    let liked = note_block(world, 12, 8);
    let other = note_block(world, 4, 8);
    AllayAi::hear_noteblock(&allay, world, liked);
    allay
        .living_base()
        .brain()
        .set_memory(&memory::LIKED_NOTEBLOCK_COOLDOWN_TICKS, 5);

    AllayAi::hear_noteblock(&allay, world, other);

    assert_eq!(
        liked_noteblock(&allay),
        Some(GlobalPos::new(world.key.clone(), liked))
    );
    assert_eq!(noteblock_cooldown(&allay), Some(5));
}

#[test]
fn once_it_likes_a_note_block_it_only_listens_to_that_one() {
    let fixture = floor("allay_listens_to_liked");
    let world = &fixture.world;
    let allay = allay(world, ALLAY_START);
    let liked = note_block(world, 12, 8);
    let other = note_block(world, 4, 8);
    let user = allay.vibrations.vibration_user();
    let context = GameEventContext::new(None, None);
    let hears = |pos| {
        user.can_receive_vibration(world, pos, &vanilla_game_events::NOTE_BLOCK_PLAY, &context)
    };
    assert!(
        hears(liked) && hears(other),
        "before liking one it hears any"
    );

    AllayAi::hear_noteblock(&allay, world, liked);

    assert!(hears(liked));
    assert!(!hears(other));
}
