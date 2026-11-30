//! Dancing to jukeboxes.

use std::sync::Arc;

use glam::DVec3;
use steel_registry::game_events::GameEventRef;
use steel_registry::item_stack::ItemStack;
use steel_registry::{vanilla_blocks, vanilla_damage_types, vanilla_game_events, vanilla_items};
use steel_utils::BlockPos;
use steel_utils::Downcast as _;
use steel_utils::types::UpdateFlags;

use super::{ALLAY_START, FLOOR_Y, allay, floor, shared, tick, tick_until};
use crate::block_entity::entities::JukeboxBlockEntity;
use crate::entity::damage::DamageSource;
use crate::entity::{LivingEntity, PathfinderMob as _, SharedEntity};
use crate::world::World;
use crate::world::game_event::GameEventContext;

/// Ticks a dancing allay may take to notice its jukebox stopped.
const STOP_CHECK_TICKS: usize = 40;

fn jukebox(world: &Arc<World>, x: i32, z: i32) -> BlockPos {
    let pos = BlockPos::new(x, FLOOR_Y + 1, z);
    assert!(world.set_block(
        pos,
        vanilla_blocks::JUKEBOX.default_state(),
        UpdateFlags::UPDATE_NONE
    ));
    pos
}

fn emit(world: &Arc<World>, event: GameEventRef, pos: BlockPos) {
    world.game_event(event, pos, &GameEventContext::new(None, None));
}

#[test]
fn it_dances_to_a_playing_jukebox_and_stops_with_it() {
    let fixture = floor("allay_dances");
    let world = &fixture.world;
    let allay = allay(world, ALLAY_START);
    let pos = jukebox(world, 12, 8);

    emit(world, &vanilla_game_events::JUKEBOX_PLAY, pos);
    assert!(allay.is_dancing());
    assert_eq!(allay.jukebox_pos(), Some(pos));

    let other = jukebox(world, 4, 8);
    emit(world, &vanilla_game_events::JUKEBOX_STOP_PLAY, other);
    assert!(
        allay.is_dancing(),
        "another jukebox stopping does not matter"
    );

    emit(world, &vanilla_game_events::JUKEBOX_STOP_PLAY, pos);
    assert!(!allay.is_dancing());
    assert_eq!(allay.jukebox_pos(), None);
}

#[test]
fn a_dancing_allay_stops_once_its_jukebox_is_gone() {
    let fixture = floor("allay_jukebox_removed");
    let world = &fixture.world;
    let allay = allay(world, ALLAY_START);
    let pos = jukebox(world, 12, 8);
    emit(world, &vanilla_game_events::JUKEBOX_PLAY, pos);
    let entity: SharedEntity = shared(&allay);
    for _ in 0..STOP_CHECK_TICKS {
        tick(world, &[&entity]);
    }
    assert!(allay.is_dancing(), "the jukebox is still there");

    assert!(world.set_block(
        pos,
        vanilla_blocks::AIR.default_state(),
        UpdateFlags::UPDATE_NONE
    ));
    let stopped = tick_until(world, &[&entity], STOP_CHECK_TICKS, || !allay.is_dancing());

    assert!(stopped);
    assert_eq!(allay.jukebox_pos(), None);
}

#[test]
fn a_hurt_allay_panics_and_stops_dancing() {
    let fixture = floor("allay_panic_stops_dance");
    let world = &fixture.world;
    let allay = allay(world, ALLAY_START);
    let pos = jukebox(world, 12, 8);
    emit(world, &vanilla_game_events::JUKEBOX_PLAY, pos);
    assert!(allay.is_dancing());
    let entity: SharedEntity = shared(&allay);

    assert!(allay.hurt_server(
        world,
        &DamageSource::environment(&vanilla_damage_types::MAGIC),
        1.0
    ));
    let stopped = tick_until(world, &[&entity], STOP_CHECK_TICKS, || {
        allay.is_panicking() && !allay.is_dancing()
    });

    assert!(stopped, "panicking ends the dance");
    allay.set_jukebox_playing(pos, false);
    allay.set_jukebox_playing(pos, true);
    assert!(
        !allay.is_dancing(),
        "a panicking allay does not start dancing"
    );
}

#[test]
fn a_jukebox_playing_a_record_starts_the_dance() {
    let fixture = floor("allay_real_jukebox");
    let world = &fixture.world;
    let allay = allay(world, ALLAY_START + DVec3::new(2.0, 0.0, 0.0));
    let pos = jukebox(world, 8, 8);
    let block_entity = world
        .get_block_entity(pos)
        .expect("the jukebox has a block entity");
    let jukebox = block_entity
        .downcast_ref::<JukeboxBlockEntity>()
        .expect("it is a jukebox");
    jukebox.set_the_item(ItemStack::new(&vanilla_items::MUSIC_DISC_CAT));
    let entity: SharedEntity = shared(&allay);

    let dancing = tick_until(world, &[&entity], STOP_CHECK_TICKS, || {
        world.block_entity_tickers().tick(world, true);
        allay.is_dancing()
    });

    assert!(dancing);
    assert_eq!(allay.jukebox_pos(), Some(pos));
}

#[test]
fn a_dancing_allay_stops_when_its_jukebox_is_not_a_jukebox() {
    let fixture = floor("allay_not_a_jukebox");
    let world = &fixture.world;
    let allay = allay(world, ALLAY_START);
    let pos = BlockPos::new(12, FLOOR_Y, 8);
    allay.set_jukebox_playing(pos, true);
    assert!(allay.is_dancing());
    let entity: SharedEntity = shared(&allay);

    let stopped = tick_until(world, &[&entity], STOP_CHECK_TICKS, || !allay.is_dancing());

    assert!(stopped, "the stone floor plays nothing");
}
