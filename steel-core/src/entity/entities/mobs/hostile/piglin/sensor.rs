//! Vanilla `PiglinSpecificSensor` and `PiglinBruteSpecificSensor`.

use std::sync::Arc;

use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::BlockStateProperties;
use steel_registry::vanilla_block_tags::BlockTag;
use steel_registry::{vanilla_blocks, vanilla_entities};
use steel_utils::{BlockPos, Downcast as _, Identifier};

use super::ai::PiglinAi;
use super::{PiglinBruteEntity, PiglinEntity};
use crate::entity::ai::brain::memory::{
    self, LivingEntityHandle, LivingEntityList, MemoryKey, PlayerHandle,
};
use crate::entity::ai::brain::sensing::{Sensor, SensorType};
use crate::entity::entities::HoglinEntity;
use crate::entity::{AbstractPiglin, Entity as _, LivingEntity, Mob};
use crate::world::World;

/// Vanilla `findNearestRepellent`: eight blocks across and four up or down.
const REPELLENT_DETECTION_RANGE_HORIZONTAL: i32 = 8;
const REPELLENT_DETECTION_RANGE_VERTICAL: i32 = 4;

/// Vanilla `SensorType.PIGLIN_SPECIFIC_SENSOR`.
pub(super) const fn piglin_specific_sensor() -> SensorType<PiglinEntity> {
    SensorType::new(
        Identifier::vanilla_static("piglin_specific_sensor"),
        PiglinSpecificSensor::create,
    )
}

/// Vanilla `SensorType.PIGLIN_BRUTE_SPECIFIC_SENSOR`.
pub(super) const fn piglin_brute_specific_sensor() -> SensorType<PiglinBruteEntity> {
    SensorType::new(
        Identifier::vanilla_static("piglin_brute_specific_sensor"),
        PiglinBruteSpecificSensor::create,
    )
}

/// Vanilla `isValidRepellent`: a repellent, but a soul campfire only while lit.
fn is_valid_repellent(world: &World, pos: BlockPos) -> bool {
    let state = world.get_block_state(pos);
    let block = state.get_block();
    let is_repellent = block.has_tag(&BlockTag::PIGLIN_REPELLENTS);
    if is_repellent && block == &vanilla_blocks::SOUL_CAMPFIRE {
        state.get_value(&BlockStateProperties::LIT)
    } else {
        is_repellent
    }
}

fn find_nearest_repellent(world: &World, body: &dyn LivingEntity) -> Option<BlockPos> {
    body.block_position()
        .within_manhattan(
            REPELLENT_DETECTION_RANGE_HORIZONTAL,
            REPELLENT_DETECTION_RANGE_VERTICAL,
            REPELLENT_DETECTION_RANGE_HORIZONTAL,
        )
        .find(|pos| is_valid_repellent(world, *pos))
}

/// Remembers the piglin's nemeses, prey, gold-less players and fellow piglins.
struct PiglinSpecificSensor;

impl PiglinSpecificSensor {
    fn create() -> Box<dyn Sensor<PiglinEntity>> {
        Box::new(Self)
    }
}

impl Sensor<PiglinEntity> for PiglinSpecificSensor {
    fn requires(&self) -> Vec<MemoryKey> {
        vec![
            memory::NEAREST_VISIBLE_LIVING_ENTITIES.key(),
            memory::NEAREST_LIVING_ENTITIES.key(),
            memory::NEAREST_VISIBLE_NEMESIS.key(),
            memory::NEAREST_TARGETABLE_PLAYER_NOT_WEARING_GOLD.key(),
            memory::NEAREST_PLAYER_HOLDING_WANTED_ITEM.key(),
            memory::NEAREST_VISIBLE_HUNTABLE_HOGLIN.key(),
            memory::NEAREST_VISIBLE_BABY_HOGLIN.key(),
            memory::NEAREST_VISIBLE_ADULT_PIGLINS.key(),
            memory::NEARBY_ADULT_PIGLINS.key(),
            memory::VISIBLE_ADULT_PIGLIN_COUNT.key(),
            memory::VISIBLE_ADULT_HOGLIN_COUNT.key(),
            memory::NEAREST_REPELLENT.key(),
        ]
    }

    fn do_tick(&mut self, world: &Arc<World>, body: &PiglinEntity) {
        let brain = body.living_base().brain();
        brain.set_memory_or_erase(
            &memory::NEAREST_REPELLENT,
            find_nearest_repellent(world, body),
        );

        let mut nemesis: Option<LivingEntityHandle> = None;
        let mut huntable_hoglin = None;
        let mut baby_hoglin = None;
        let mut zombified = None;
        let mut player_not_wearing_gold: Option<PlayerHandle> = None;
        let mut player_holding_wanted_item: Option<PlayerHandle> = None;
        let mut visible_adult_hoglin_count = 0;
        let mut visible_adult_piglins = Vec::new();
        let visible = brain
            .get_memory(&memory::NEAREST_VISIBLE_LIVING_ENTITIES)
            .map_or_else(Vec::new, |visible| visible.find_all(body, |_| true));
        for entity in visible {
            let shared = entity.entity();
            if let Some(hoglin) = shared.downcast_ref::<HoglinEntity>() {
                if hoglin.is_baby() && baby_hoglin.is_none() {
                    baby_hoglin = Some(entity.clone());
                } else if hoglin.is_adult() {
                    visible_adult_hoglin_count += 1;
                    if huntable_hoglin.is_none() && hoglin.can_be_hunted() {
                        huntable_hoglin = Some(entity.clone());
                    }
                }
            } else if shared.downcast_ref::<PiglinBruteEntity>().is_some() {
                visible_adult_piglins.push(entity.clone());
            } else if let Some(piglin) = shared.downcast_ref::<PiglinEntity>() {
                if piglin.is_baby() {
                    // Vanilla remembers the first baby piglin but never uses it.
                } else if piglin.is_adult() {
                    visible_adult_piglins.push(entity.clone());
                }
            } else if let Some(player) = world.players.get_by_entity_id(shared.id()) {
                let living: &dyn LivingEntity = player.as_ref();
                if player_not_wearing_gold.is_none()
                    && !PiglinAi::is_wearing_safe_armor(living)
                    && Mob::can_attack(body, living)
                {
                    player_not_wearing_gold = Some(PlayerHandle::new(Arc::clone(&player)));
                }
                if player_holding_wanted_item.is_none()
                    && !player.is_spectator()
                    && PiglinAi::is_player_holding_loved_item(living)
                {
                    player_holding_wanted_item = Some(PlayerHandle::new(Arc::clone(&player)));
                }
            } else if nemesis.is_some()
                || (shared.entity_type() != &vanilla_entities::WITHER_SKELETON
                    && shared.entity_type() != &vanilla_entities::WITHER)
            {
                if zombified.is_none() && PiglinAi::is_zombified(shared.as_ref()) {
                    zombified = Some(entity.clone());
                }
            } else {
                nemesis = Some(entity.clone());
            }
        }

        let adult_piglins = PiglinAi::find_nearby_adult_piglins(body);
        let visible_adult_piglin_count = visible_adult_piglins.len() as i32;
        brain.set_memory_or_erase(&memory::NEAREST_VISIBLE_NEMESIS, nemesis);
        brain.set_memory_or_erase(&memory::NEAREST_VISIBLE_HUNTABLE_HOGLIN, huntable_hoglin);
        brain.set_memory_or_erase(&memory::NEAREST_VISIBLE_BABY_HOGLIN, baby_hoglin);
        brain.set_memory_or_erase(&memory::NEAREST_VISIBLE_ZOMBIFIED, zombified);
        brain.set_memory_or_erase(
            &memory::NEAREST_TARGETABLE_PLAYER_NOT_WEARING_GOLD,
            player_not_wearing_gold,
        );
        brain.set_memory_or_erase(
            &memory::NEAREST_PLAYER_HOLDING_WANTED_ITEM,
            player_holding_wanted_item,
        );
        brain.set_memory(&memory::NEARBY_ADULT_PIGLINS, adult_piglins);
        brain.set_memory(
            &memory::NEAREST_VISIBLE_ADULT_PIGLINS,
            LivingEntityList::new(visible_adult_piglins),
        );
        brain.set_memory(
            &memory::VISIBLE_ADULT_PIGLIN_COUNT,
            visible_adult_piglin_count,
        );
        brain.set_memory(
            &memory::VISIBLE_ADULT_HOGLIN_COUNT,
            visible_adult_hoglin_count,
        );
    }
}

/// Remembers the brute's nemesis and the adult piglins nearby.
struct PiglinBruteSpecificSensor;

impl PiglinBruteSpecificSensor {
    fn create() -> Box<dyn Sensor<PiglinBruteEntity>> {
        Box::new(Self)
    }
}

impl Sensor<PiglinBruteEntity> for PiglinBruteSpecificSensor {
    fn requires(&self) -> Vec<MemoryKey> {
        vec![
            memory::NEAREST_VISIBLE_LIVING_ENTITIES.key(),
            memory::NEAREST_VISIBLE_NEMESIS.key(),
            memory::NEARBY_ADULT_PIGLINS.key(),
        ]
    }

    fn do_tick(&mut self, _world: &Arc<World>, body: &PiglinBruteEntity) {
        let brain = body.living_base().brain();
        let nemesis = brain
            .get_memory(&memory::NEAREST_VISIBLE_LIVING_ENTITIES)
            .and_then(|visible| {
                visible.find_closest(body, |entity| {
                    let entity_type = entity.entity_type();
                    entity_type == &vanilla_entities::WITHER_SKELETON
                        || entity_type == &vanilla_entities::WITHER
                })
            });
        let nearby = brain.get_memory(&memory::NEAREST_LIVING_ENTITIES);
        let adults = nearby
            .iter()
            .flat_map(|list| list.iter())
            .filter(|entity| {
                entity
                    .entity()
                    .as_abstract_piglin()
                    .is_some_and(AbstractPiglin::is_adult)
            })
            .cloned()
            .collect();
        brain.set_memory_or_erase(&memory::NEAREST_VISIBLE_NEMESIS, nemesis);
        brain.set_memory(&memory::NEARBY_ADULT_PIGLINS, LivingEntityList::new(adults));
    }
}
