//! State-gated behavior: mating, scenting and sounds.

use std::sync::Arc;

use steel_registry::entity_data::SnifferState;
use steel_registry::item_stack::ItemStack;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::{sound_events, vanilla_blocks, vanilla_items};

use super::super::behaviors::Scenting;
use super::{field, hold, on_floor, spawn_player, spawn_sniffer};
use crate::entity::ai::brain::behavior::{BehaviorContext, BehaviorControl, BehaviorStatus};
use crate::entity::ai::brain::memory::{self, PlayerHandle};
use crate::entity::entities::SnifferEntity;
use crate::entity::{Animal, LivingEntity, Mob, SharedEntity};
use crate::world::World;

const SCENTING_MIN_TICKS: i32 = 40;
const SCENTING_MAX_TICKS: i32 = 80;

fn ctx<'a>(
    world: &'a Arc<World>,
    sniffer: &'a SnifferEntity,
    entity: &'a SharedEntity,
) -> BehaviorContext<'a, SnifferEntity> {
    BehaviorContext {
        world,
        body: sniffer,
        entity,
        game_time: world.game_time(),
    }
}

#[test]
fn sniffers_only_mate_while_idling_scenting_or_feeling_happy() {
    let fixture = field("sniffer_can_mate", &vanilla_blocks::GRASS_BLOCK);
    let world = &fixture.world;
    let first = spawn_sniffer(world, on_floor(4.5, 8.5));
    let second = spawn_sniffer(world, on_floor(10.5, 8.5));
    first.set_in_love(None);
    second.set_in_love(None);

    for state in [
        SnifferState::Idling,
        SnifferState::Scenting,
        SnifferState::FeelingHappy,
    ] {
        second.transition_to(state);
        assert!(first.can_mate(second.as_ref()), "{state:?}");
    }
    for state in [
        SnifferState::Sniffing,
        SnifferState::Searching,
        SnifferState::Digging,
        SnifferState::Rising,
    ] {
        second.transition_to(state);
        assert!(!first.can_mate(second.as_ref()), "{state:?}");
        assert!(!second.can_mate(first.as_ref()), "{state:?}");
    }
}

#[test]
fn scenting_runs_while_untempted_and_returns_to_idling() {
    let fixture = field("sniffer_scenting", &vanilla_blocks::GRASS_BLOCK);
    let world = &fixture.world;
    let sniffer = spawn_sniffer(world, on_floor(8.5, 8.5));
    let entity: SharedEntity = Arc::<SnifferEntity>::clone(&sniffer);
    let mut scenting = Scenting::new(SCENTING_MIN_TICKS, SCENTING_MAX_TICKS);

    let player = spawn_player(world, "Tempter", on_floor(10.5, 8.5));
    hold(&player, ItemStack::new(&vanilla_items::TORCHFLOWER_SEEDS));
    sniffer
        .living_base()
        .brain()
        .set_memory(&memory::TEMPTING_PLAYER, PlayerHandle::new(player));
    assert!(
        !scenting.try_start(&ctx(world, &sniffer, &entity)),
        "a tempted sniffer does not scent"
    );

    sniffer
        .living_base()
        .brain()
        .erase_memory(&memory::TEMPTING_PLAYER);
    assert!(scenting.try_start(&ctx(world, &sniffer, &entity)));
    assert_eq!(sniffer.state(), SnifferState::Scenting);

    scenting.do_stop(&ctx(world, &sniffer, &entity));
    assert_eq!(scenting.status(), BehaviorStatus::Stopped);
    assert_eq!(sniffer.state(), SnifferState::Idling);
}

#[test]
fn digging_and_searching_silence_the_ambient_sound() {
    let fixture = field("sniffer_ambient", &vanilla_blocks::GRASS_BLOCK);
    let sniffer = spawn_sniffer(&fixture.world, on_floor(8.5, 8.5));
    let idle: Option<SoundEventRef> = Some(&sound_events::ENTITY_SNIFFER_IDLE);

    assert_eq!(sniffer.ambient_sound(), idle);
    sniffer.transition_to(SnifferState::Digging);
    assert_eq!(sniffer.ambient_sound(), None);
    sniffer.transition_to(SnifferState::Searching);
    assert_eq!(sniffer.ambient_sound(), None);
    sniffer.transition_to(SnifferState::Rising);
    assert_eq!(sniffer.ambient_sound(), idle);
}
