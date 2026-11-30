//! Oxidation over time, lightning and turning into a statue.

use std::sync::Arc;
use steel_registry::blocks::BlockRef;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::BlockStateProperties;
use steel_registry::data_components::vanilla_components::CUSTOM_NAME;
use steel_registry::item_stack::ItemStack;
use steel_registry::{vanilla_blocks, vanilla_entities, vanilla_items};
use steel_utils::{BlockPos, Direction, WorldAabb};

use text_components::TextComponent;

use super::super::{
    FULLY_OXIDIZED_WEATHERING_TICK, IGNORE_WEATHERING_TICK, UNSET_WEATHERING_TICK,
    WEATHERING_TICK_FROM, WEATHERING_TICK_TO,
};
use super::{field, on_floor, set, spawn_golem, tick};
use crate::behavior::blocks::WeatherState;
use crate::entity::entities::LightningBoltEntity;
use crate::entity::{Entity, LivingEntity, Mob, next_entity_id};
use crate::inventory::equipment::EquipmentSlot;

/// Ticks within which an oxidized golem standing in air becomes a statue: its
/// per-tick chance makes failing this often all but impossible.
const STATUE_TICKS: usize = 10_000;

#[test]
fn a_fresh_golem_schedules_its_first_oxidation() {
    let fixture = field("copper_golem_first_weathering");
    let world = &fixture.world;
    let golem = spawn_golem(world, on_floor(8.5, 8.5));
    assert_eq!(golem.next_weathering_tick(), UNSET_WEATHERING_TICK);

    tick(world, &golem);

    let due_in = golem.next_weathering_tick() - world.game_time();
    assert!(
        (WEATHERING_TICK_FROM..=WEATHERING_TICK_TO).contains(&due_in),
        "due in {due_in} ticks"
    );
    assert_eq!(golem.weather_state(), WeatherState::Unaffected);
}

#[test]
fn a_due_golem_oxidizes_one_stage_and_schedules_the_next() {
    let fixture = field("copper_golem_weathering_stage");
    let world = &fixture.world;
    let golem = spawn_golem(world, on_floor(8.5, 8.5));
    golem.set_weather_state(WeatherState::Exposed);
    let due = world.game_time() + 1;
    golem.set_next_weathering_tick(due);

    tick(world, &golem);

    assert_eq!(golem.weather_state(), WeatherState::Weathered);
    let interval = golem.next_weathering_tick() - due;
    assert!((WEATHERING_TICK_FROM..=WEATHERING_TICK_TO).contains(&interval));

    golem.set_next_weathering_tick(world.game_time() + 1);
    tick(world, &golem);
    assert_eq!(golem.weather_state(), WeatherState::Oxidized);
    assert_eq!(golem.next_weathering_tick(), FULLY_OXIDIZED_WEATHERING_TICK);
}

#[test]
fn a_waxed_golem_never_oxidizes() {
    let fixture = field("copper_golem_waxed_weathering");
    let world = &fixture.world;
    let golem = spawn_golem(world, on_floor(8.5, 8.5));
    golem.set_next_weathering_tick(IGNORE_WEATHERING_TICK);

    tick(world, &golem);

    assert_eq!(golem.next_weathering_tick(), IGNORE_WEATHERING_TICK);
    assert_eq!(golem.weather_state(), WeatherState::Unaffected);
}

#[test]
fn lightning_scrapes_one_stage_once_per_bolt() {
    let fixture = field("copper_golem_lightning");
    let golem = spawn_golem(&fixture.world, on_floor(8.5, 8.5));
    golem.set_weather_state(WeatherState::Oxidized);
    golem.set_next_weathering_tick(FULLY_OXIDIZED_WEATHERING_TICK);
    let world = &fixture.world;
    let bolt = || {
        LightningBoltEntity::new(
            &vanilla_entities::LIGHTNING_BOLT,
            next_entity_id(),
            golem.position(),
            Arc::downgrade(world),
        )
    };
    let first_bolt = bolt();

    golem.thunder_hit(world, &first_bolt);
    golem.thunder_hit(world, &first_bolt);

    // The shared lightning burn still applies on every hit.
    assert_eq!(golem.remaining_fire_ticks(), 2);
    assert_eq!(golem.weather_state(), WeatherState::Weathered);
    assert_eq!(golem.next_weathering_tick(), UNSET_WEATHERING_TICK);
    golem.thunder_hit(world, &bolt());
    assert_eq!(golem.weather_state(), WeatherState::Exposed);
}

#[test]
fn an_oxidized_golem_in_the_open_turns_into_a_named_statue() {
    let fixture = field("copper_golem_statue");
    let world = &fixture.world;
    let golem = spawn_golem(world, on_floor(8.5, 8.5));
    golem.set_no_ai(true);
    golem.set_weather_state(WeatherState::Oxidized);
    golem.set_next_weathering_tick(FULLY_OXIDIZED_WEATHERING_TICK);
    golem.set_custom_name(Some(TextComponent::plain("Verdigris")));
    golem.set_rotation((Direction::West.to_yaw(), 0.0));
    golem.living_base().equipment().lock().set(
        EquipmentSlot::MainHand,
        ItemStack::new(&vanilla_items::IRON_INGOT),
    );
    golem.set_guaranteed_drop(EquipmentSlot::MainHand);
    let pos = golem.block_position();

    for _ in 0..STATUE_TICKS {
        if golem.is_removed() {
            break;
        }
        tick(world, &golem);
    }

    assert!(golem.is_removed(), "the golem became a statue");
    let state = world.get_block_state(pos);
    assert_eq!(
        state.get_block(),
        &vanilla_blocks::OXIDIZED_COPPER_GOLEM_STATUE as BlockRef
    );
    assert_eq!(
        state.get_value(&BlockStateProperties::HORIZONTAL_FACING),
        Direction::West
    );
    let statue_entity = world.get_block_entity(pos).expect("statue entity");
    assert_eq!(
        statue_entity.base().stored_components().get(CUSTOM_NAME),
        Some(TextComponent::plain("Verdigris"))
    );
    let dropped = world.get_entities_in_aabb_matching(
        &WorldAabb::of_size(pos.get_center(), 4.0, 4.0, 4.0),
        |entity| entity.entity_type() == &vanilla_entities::ITEM,
    );
    assert_eq!(dropped.len(), 1, "the held item drops");
}

#[test]
fn an_oxidized_golem_inside_a_block_stays_a_golem() {
    let fixture = field("copper_golem_no_statue");
    let world = &fixture.world;
    let golem = spawn_golem(world, on_floor(8.5, 8.5));
    golem.set_no_ai(true);
    golem.set_weather_state(WeatherState::Oxidized);
    golem.set_next_weathering_tick(FULLY_OXIDIZED_WEATHERING_TICK);
    let pos = BlockPos::new(8, 64, 8);
    set(world, pos, &vanilla_blocks::SHORT_GRASS);

    for _ in 0..STATUE_TICKS {
        tick(world, &golem);
    }

    assert!(!golem.is_removed());
    assert_eq!(
        world.get_block_state(pos).get_block(),
        &vanilla_blocks::SHORT_GRASS as BlockRef
    );
}
