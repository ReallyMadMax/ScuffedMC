//! Vanilla `HoglinSpecificSensor`.

use std::sync::Arc;

use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::vanilla_block_tags::BlockTag;
use steel_registry::vanilla_entities;
use steel_utils::Identifier;

use super::HoglinEntity;
use crate::entity::ai::brain::memory::{self, LivingEntityList, MemoryKey};
use crate::entity::ai::brain::sensing::{Sensor, SensorType};
use crate::entity::{Entity as _, LivingEntity as _};
use crate::world::{LevelReader as _, World};

/// Vanilla `findNearestRepellent`: eight blocks across and four up or down.
const REPELLENT_DETECTION_RANGE_HORIZONTAL: i32 = 8;
const REPELLENT_DETECTION_RANGE_VERTICAL: i32 = 4;

/// Vanilla `SensorType.HOGLIN_SPECIFIC_SENSOR`.
pub(super) const fn hoglin_specific_sensor() -> SensorType<HoglinEntity> {
    SensorType::new(
        Identifier::vanilla_static("hoglin_specific_sensor"),
        HoglinSpecificSensor::create,
    )
}

/// Remembers the nearest repellent and the adult piglins and hoglins in sight.
struct HoglinSpecificSensor;

impl HoglinSpecificSensor {
    fn create() -> Box<dyn Sensor<HoglinEntity>> {
        Box::new(Self)
    }
}

impl Sensor<HoglinEntity> for HoglinSpecificSensor {
    fn requires(&self) -> Vec<MemoryKey> {
        vec![
            memory::NEAREST_VISIBLE_LIVING_ENTITIES.key(),
            memory::NEAREST_REPELLENT.key(),
            memory::NEAREST_VISIBLE_ADULT_PIGLIN.key(),
            memory::NEAREST_VISIBLE_ADULT_HOGLINS.key(),
            memory::VISIBLE_ADULT_PIGLIN_COUNT.key(),
            memory::VISIBLE_ADULT_HOGLIN_COUNT.key(),
        ]
    }

    fn do_tick(&mut self, world: &Arc<World>, body: &HoglinEntity) {
        let brain = body.living_base().brain();
        let repellent = body
            .block_position()
            .within_manhattan(
                REPELLENT_DETECTION_RANGE_HORIZONTAL,
                REPELLENT_DETECTION_RANGE_VERTICAL,
                REPELLENT_DETECTION_RANGE_HORIZONTAL,
            )
            .find(|pos| {
                world
                    .get_block_state(*pos)
                    .get_block()
                    .has_tag(&BlockTag::HOGLIN_REPELLENTS)
            });
        brain.set_memory_or_erase(&memory::NEAREST_REPELLENT, repellent);

        let visible = brain
            .get_memory(&memory::NEAREST_VISIBLE_LIVING_ENTITIES)
            .map_or_else(Vec::new, |visible| {
                visible.find_all(body, |entity| {
                    let entity_type = entity.entity_type();
                    entity.living().is_some_and(|living| !living.is_baby())
                        && (entity_type == &vanilla_entities::PIGLIN
                            || entity_type == &vanilla_entities::HOGLIN)
                })
            });
        let mut adult_piglin = None;
        let mut adult_piglin_count = 0;
        let mut adult_hoglins = Vec::new();
        for entity in visible {
            if entity.entity_type() == &vanilla_entities::PIGLIN {
                adult_piglin_count += 1;
                if adult_piglin.is_none() {
                    adult_piglin = Some(entity);
                }
            } else {
                adult_hoglins.push(entity);
            }
        }
        let hoglin_count = adult_hoglins.len() as i32;
        brain.set_memory_or_erase(&memory::NEAREST_VISIBLE_ADULT_PIGLIN, adult_piglin);
        brain.set_memory(
            &memory::NEAREST_VISIBLE_ADULT_HOGLINS,
            LivingEntityList::new(adult_hoglins),
        );
        brain.set_memory(&memory::VISIBLE_ADULT_PIGLIN_COUNT, adult_piglin_count);
        brain.set_memory(&memory::VISIBLE_ADULT_HOGLIN_COUNT, hoglin_count);
    }
}
