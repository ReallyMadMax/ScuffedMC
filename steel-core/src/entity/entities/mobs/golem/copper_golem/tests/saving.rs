//! Saving and loading a copper golem.

use std::io::Cursor;
use std::sync::Weak;

use glam::DVec3;
use simdnbt::borrow::read_compound as read_borrowed_compound;
use simdnbt::owned::NbtCompound;
use steel_registry::{init_vanilla_registry, vanilla_entities};
use steel_utils::{BlockPos, GlobalPos, Identifier};

use super::super::{CopperGolemEntity, IGNORE_WEATHERING_TICK};
use crate::behavior::blocks::WeatherState;
use crate::entity::ai::brain::memory::{self, GlobalPosSet};
use crate::entity::{Entity, LivingEntity, Mob};

fn round_trip(golem: &CopperGolemEntity) -> (NbtCompound, CopperGolemEntity) {
    let mut nbt = NbtCompound::new();
    golem.save_persistent_living_data(&mut nbt);
    golem.save_additional(&mut nbt);
    let mut bytes = Vec::new();
    nbt.write(&mut bytes);
    let borrowed = read_borrowed_compound(&mut Cursor::new(&bytes))
        .unwrap_or_else(|error| panic!("test nbt should reborrow: {error}"));
    let loaded =
        CopperGolemEntity::new(&vanilla_entities::COPPER_GOLEM, 2, DVec3::ZERO, Weak::new());
    loaded.load_persistent_living_data((&borrowed).into());
    loaded.load_additional((&borrowed).into());
    (nbt, loaded)
}

#[test]
fn oxidation_wax_and_visited_chests_survive_saving() {
    init_vanilla_registry();
    let golem =
        CopperGolemEntity::new(&vanilla_entities::COPPER_GOLEM, 1, DVec3::ZERO, Weak::new());
    golem.set_weather_state(WeatherState::Weathered);
    golem.set_next_weathering_tick(IGNORE_WEATHERING_TICK);
    let visited: GlobalPosSet = [GlobalPos::new(
        Identifier::vanilla_static("overworld"),
        BlockPos::new(1, 2, 3),
    )]
    .into_iter()
    .collect();
    golem
        .living_base()
        .brain()
        .set_memory(&memory::VISITED_BLOCK_POSITIONS, visited.clone());

    let (nbt, loaded) = round_trip(&golem);

    assert_eq!(
        nbt.string("weather_state")
            .map(|name| name.to_str().into_owned())
            .as_deref(),
        Some("weathered")
    );
    assert_eq!(nbt.long("next_weather_age"), Some(IGNORE_WEATHERING_TICK));
    assert_eq!(loaded.weather_state(), WeatherState::Weathered);
    assert_eq!(loaded.next_weathering_tick(), IGNORE_WEATHERING_TICK);
    assert_eq!(
        loaded
            .living_base()
            .brain()
            .get_memory(&memory::VISITED_BLOCK_POSITIONS),
        Some(visited)
    );
    assert!(loaded.is_persistence_required(), "golems never despawn");
}
