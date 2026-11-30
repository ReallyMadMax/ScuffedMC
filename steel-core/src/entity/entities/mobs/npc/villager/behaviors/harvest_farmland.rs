//! Vanilla `HarvestFarmland`.

use std::sync::Arc;

use glam::DVec3;
use steel_protocol::packets::game::SoundSource;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::item_stack::ItemStack;
use steel_registry::vanilla_item_tags::ItemTag;
use steel_registry::{
    REGISTRY, TaggedRegistryExt as _, sound_events, vanilla_blocks, vanilla_game_events,
    vanilla_game_rules, vanilla_villager_professions,
};
use steel_utils::types::UpdateFlags;
use steel_utils::{BlockPos, BlockStateId};

use super::super::VillagerEntity;
use crate::behavior::BLOCK_BEHAVIORS;
use crate::entity::ai::brain::behavior::{
    Behavior, BehaviorContext, BehaviorHooks, BlockPosTracker,
};
use crate::entity::ai::brain::memory::{self, MemoryStatus, WalkTarget};
use crate::entity::entities::mobs::npc::AbstractVillager as _;
use crate::entity::{Entity, LivingEntity as _};
use crate::inventory::container::Container as _;
use crate::world::World;
use crate::world::game_event::GameEventContext;

/// Vanilla `HARVEST_DURATION`: ticks of work per run.
const HARVEST_DURATION: i32 = 200;
/// Vanilla `SPEED_MODIFIER`.
const SPEED_MODIFIER: f32 = 0.5;
/// Vanilla's walk target close-enough distance, in blocks.
const CLOSE_ENOUGH_DISTANCE: i32 = 1;
/// Vanilla `tick`: the villager works closer than this to the farmland's center, in
/// blocks.
const WORK_DISTANCE: f64 = 1.0;
/// Vanilla `stop`: ticks before the next run may walk anywhere.
const RESTART_DELAY: i64 = 40;
/// Vanilla `tick`: ticks before working at the next farmland.
const NEXT_FARMLAND_DELAY: i64 = 20;
/// Vanilla `tick`'s crop planting sound.
const CROP_PLANTED_VOLUME: f32 = 1.0;
const CROP_PLANTED_PITCH: f32 = 1.0;

/// A farmer harvests ripe crops around it and replants empty farmland with seeds from
/// its inventory (vanilla `HarvestFarmland`).
pub struct HarvestFarmland {
    above_farmland_pos: Option<BlockPos>,
    next_ok_start_time: i64,
    time_worked_so_far: i32,
    valid_farmland_around_villager: Vec<BlockPos>,
}

impl HarvestFarmland {
    /// The behavior, which runs at most [`Behavior::DEFAULT_DURATION`] ticks.
    #[must_use]
    pub fn new() -> Behavior<Self> {
        Behavior::new(
            vec![
                (memory::LOOK_TARGET.key(), MemoryStatus::ValueAbsent),
                (memory::WALK_TARGET.key(), MemoryStatus::ValueAbsent),
                (memory::SECONDARY_JOB_SITE.key(), MemoryStatus::ValuePresent),
            ],
            Self {
                above_farmland_pos: None,
                next_ok_start_time: 0,
                time_worked_so_far: 0,
                valid_farmland_around_villager: Vec::new(),
            },
        )
    }

    fn get_valid_farmland(&self) -> Option<BlockPos> {
        if self.valid_farmland_around_villager.is_empty() {
            return None;
        }
        let index = rand::random_range(0..self.valid_farmland_around_villager.len());
        Some(self.valid_farmland_around_villager[index])
    }

    fn valid_pos(block_pos: BlockPos, world: &World) -> bool {
        let state = world.get_block_state(block_pos);
        let block_below = world.get_block_state(block_pos.below()).get_block();
        Self::is_max_age_crop(state) || (state.is_air() && block_below == &vanilla_blocks::FARMLAND)
    }

    /// Whether `state` is a crop (vanilla `instanceof CropBlock`) of `max_age`.
    fn is_crop_of_max_age(state: BlockStateId, max_age: bool) -> bool {
        BLOCK_BEHAVIORS
            .get_behavior(state.get_block())
            .as_crop_block()
            .is_some_and(|crop| crop.is_max_age(state) == max_age)
    }

    fn is_max_age_crop(state: BlockStateId) -> bool {
        Self::is_crop_of_max_age(state, true)
    }

    fn set_targets(body: &VillagerEntity, pos: BlockPos) {
        let brain = body.living_base().brain();
        brain.set_memory(
            &memory::WALK_TARGET,
            WalkTarget::new(
                BlockPosTracker::new(pos).into(),
                SPEED_MODIFIER,
                CLOSE_ENOUGH_DISTANCE,
            ),
        );
        brain.set_memory(&memory::LOOK_TARGET, BlockPosTracker::new(pos).into());
    }

    /// Plants the first plantable seeds in the inventory at `pos`.
    fn plant(world: &Arc<World>, body: &VillagerEntity, pos: BlockPos) {
        // Placing runs block updates, so the inventory is not locked meanwhile.
        let seeds = {
            let inventory = body.abstract_villager_base().inventory().lock();
            inventory
                .items()
                .iter()
                .enumerate()
                .find_map(|(slot, stack)| {
                    if stack.is_empty()
                        || !REGISTRY
                            .items
                            .is_in_tag(stack.item(), &ItemTag::VILLAGER_PLANTABLE_SEEDS)
                    {
                        return None;
                    }
                    stack.item().block.map(|block| (slot, block))
                })
        };
        let Some((slot, block)) = seeds else {
            return;
        };
        let place = block.default_state();
        world.set_block(pos, place, UpdateFlags::UPDATE_ALL);
        world.game_event(
            &vanilla_game_events::BLOCK_PLACE,
            pos,
            &GameEventContext::new(Some(body as &dyn Entity), Some(place)),
        );
        world.play_sound_at(
            &sound_events::ITEM_CROP_PLANT,
            SoundSource::Blocks,
            DVec3::new(f64::from(pos.x()), f64::from(pos.y()), f64::from(pos.z())),
            CROP_PLANTED_VOLUME,
            CROP_PLANTED_PITCH,
            None,
        );
        let mut inventory = body.abstract_villager_base().inventory().lock();
        let stack = inventory.get_item_mut(slot);
        stack.shrink(1);
        if stack.is_empty() {
            inventory.set_item(slot, ItemStack::empty());
        }
    }
}

impl BehaviorHooks<VillagerEntity> for HarvestFarmland {
    fn check_extra_start_conditions(&mut self, ctx: &BehaviorContext<'_, VillagerEntity>) -> bool {
        if !ctx.world.get_game_rule(&vanilla_game_rules::MOB_GRIEFING) {
            return false;
        }
        let body = ctx.body;
        if body.villager_data().profession().key != vanilla_villager_professions::FARMER.key {
            return false;
        }

        let position = body.position();
        self.valid_farmland_around_villager.clear();
        for x in -1..=1 {
            for y in -1..=1 {
                for z in -1..=1 {
                    let pos = BlockPos::new(
                        (position.x + f64::from(x)).floor() as i32,
                        (position.y + f64::from(y)).floor() as i32,
                        (position.z + f64::from(z)).floor() as i32,
                    );
                    if Self::valid_pos(pos, ctx.world) {
                        self.valid_farmland_around_villager.push(pos);
                    }
                }
            }
        }
        self.above_farmland_pos = self.get_valid_farmland();
        self.above_farmland_pos.is_some()
    }

    fn start(&mut self, ctx: &BehaviorContext<'_, VillagerEntity>) {
        if ctx.game_time > self.next_ok_start_time
            && let Some(pos) = self.above_farmland_pos
        {
            Self::set_targets(ctx.body, pos);
        }
    }

    fn stop(&mut self, ctx: &BehaviorContext<'_, VillagerEntity>) {
        let brain = ctx.brain();
        brain.erase_memory(&memory::LOOK_TARGET);
        brain.erase_memory(&memory::WALK_TARGET);
        self.time_worked_so_far = 0;
        self.next_ok_start_time = ctx.game_time + RESTART_DELAY;
    }

    fn tick(&mut self, ctx: &BehaviorContext<'_, VillagerEntity>) {
        let body = ctx.body;
        if let Some(pos) = self.above_farmland_pos
            && !pos.closer_to_center_than(body.position(), WORK_DISTANCE)
        {
            return;
        }
        if let Some(pos) = self.above_farmland_pos
            && ctx.game_time > self.next_ok_start_time
        {
            let world = ctx.world;
            let block_state = world.get_block_state(pos);
            let block_below = world.get_block_state(pos.below()).get_block();
            if Self::is_max_age_crop(block_state) {
                world.destroy_block_by_entity(pos, true, body);
            }
            if block_state.is_air()
                && block_below == &vanilla_blocks::FARMLAND
                && body.has_farm_seeds()
            {
                Self::plant(world, body, pos);
            }
            if Self::is_crop_of_max_age(block_state, false) {
                if let Some(index) = self
                    .valid_farmland_around_villager
                    .iter()
                    .position(|&farmland| farmland == pos)
                {
                    self.valid_farmland_around_villager.remove(index);
                }
                self.above_farmland_pos = self.get_valid_farmland();
                if let Some(next) = self.above_farmland_pos {
                    self.next_ok_start_time = ctx.game_time + NEXT_FARMLAND_DELAY;
                    Self::set_targets(body, next);
                }
            }
        }
        self.time_worked_so_far += 1;
    }

    fn can_still_use(&mut self, _ctx: &BehaviorContext<'_, VillagerEntity>) -> bool {
        self.time_worked_so_far < HARVEST_DURATION
    }
}

#[cfg(test)]
mod tests {
    use steel_registry::blocks::block_state_ext::BlockStateExt as _;
    use steel_registry::blocks::properties::BlockStateProperties;
    use steel_registry::item_stack::ItemStack;
    use steel_registry::{vanilla_blocks, vanilla_items, vanilla_villager_professions};
    use steel_utils::BlockPos;

    use super::super::test_fixture::{FLOOR_Y, Fixture, TestVillager, on_floor};
    use super::HarvestFarmland;
    use crate::entity::ai::brain::memory::{self, GlobalPosList};

    const FARMLAND: BlockPos = BlockPos::new(8, FLOOR_Y, 8);
    const CROP: BlockPos = BlockPos::new(8, FLOOR_Y + 1, 8);
    const MAX_WHEAT_AGE: u8 = 7;
    const SEEDS: i32 = 5;

    fn farm(key: &'static str) -> (Fixture, TestVillager) {
        let fixture = Fixture::new(key);
        fixture.set_block(FARMLAND, vanilla_blocks::FARMLAND.default_state());
        fixture.set_block(
            CROP,
            vanilla_blocks::WHEAT
                .default_state()
                .set_value(&BlockStateProperties::AGE_7, MAX_WHEAT_AGE),
        );
        let villager = fixture.spawn_villager(on_floor(8.5, 8.5));
        let data = villager.villager.villager_data();
        villager
            .villager
            .set_villager_data(data.with_profession(&vanilla_villager_professions::FARMER));
        villager.brain().set_memory(
            &memory::SECONDARY_JOB_SITE,
            GlobalPosList::new(vec![fixture.here(FARMLAND)]),
        );
        villager.give(ItemStack::with_count(&vanilla_items::WHEAT_SEEDS, SEEDS));
        (fixture, villager)
    }

    #[test]
    fn a_farmer_harvests_a_ripe_crop_and_replants_the_farmland() {
        let (fixture, villager) = farm("harvest_farmland_replant");
        let mut behavior = HarvestFarmland::new();
        assert!(fixture.try_start(&villager, &mut behavior));
        assert!(villager.brain().has_memory_value(&memory::WALK_TARGET));

        fixture.tick(&villager, &mut behavior);
        assert!(fixture.world().get_block_state(CROP).is_air(), "harvested");
        assert!(
            fixture
                .dropped_items()
                .iter()
                .any(|stack| stack.is(&vanilla_items::WHEAT))
        );

        fixture.tick(&villager, &mut behavior);
        let replanted = fixture.world().get_block_state(CROP);
        assert_eq!(replanted.get_block(), &vanilla_blocks::WHEAT);
        assert_eq!(replanted.get_value(&BlockStateProperties::AGE_7), 0);
        assert_eq!(villager.count(&vanilla_items::WHEAT_SEEDS), SEEDS - 1);
    }

    #[test]
    fn only_farmers_near_ripe_crops_or_empty_farmland_harvest() {
        let (fixture, villager) = farm("harvest_farmland_who");
        let mut behavior = HarvestFarmland::new();
        let data = villager.villager.villager_data();
        villager
            .villager
            .set_villager_data(data.with_profession(&vanilla_villager_professions::LIBRARIAN));
        assert!(!fixture.try_start(&villager, &mut behavior), "not a farmer");

        villager.villager.set_villager_data(data);
        fixture.set_block(CROP, vanilla_blocks::WHEAT.default_state());
        assert!(
            !fixture.try_start(&villager, &mut behavior),
            "nothing ripe or empty"
        );
    }
}
