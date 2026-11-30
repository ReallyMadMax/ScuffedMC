//! Vanilla `UseBonemeal`.

use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::item_stack::ItemStack;
use steel_registry::{level_events, vanilla_items};
use steel_utils::BlockPos;

use super::super::VillagerEntity;
use crate::behavior::BLOCK_BEHAVIORS;
use crate::behavior::items::BoneMealItem;
use crate::entity::ai::brain::behavior::{
    Behavior, BehaviorContext, BehaviorHooks, BlockPosTracker,
};
use crate::entity::ai::brain::memory::{self, MemoryStatus, WalkTarget};
use crate::entity::entities::mobs::npc::AbstractVillager as _;
use crate::entity::{Entity as _, LivingEntity as _, Mob as _};
use crate::inventory::container::Container as _;
use crate::inventory::equipment::EquipmentSlot;
use crate::world::World;

/// Vanilla `BONEMEALING_DURATION`: work ticks per session.
const BONEMEALING_DURATION: i32 = 80;
/// Vanilla `checkExtraStartConditions`: the villager considers bone meal on tick counts
/// divisible by this.
const CHECK_INTERVAL: i32 = 10;
/// Vanilla `checkExtraStartConditions`: ticks between the end of one session and the
/// next.
const SESSION_COOLDOWN: i64 = 160;
/// Vanilla `tick`: the villager works closer than this to the crop's center, in blocks.
const WORK_DISTANCE: f64 = 1.0;
/// Vanilla `tick`: ticks before the next crop is fed.
const WORK_CYCLE_DELAY: i64 = 40;
/// Vanilla `setCurrentCropAsTarget`'s walk.
const SPEED_MODIFIER: f32 = 0.5;
const CLOSE_ENOUGH_DISTANCE: i32 = 1;
/// Vanilla `levelEvent(1505, pos, 15)`: the growth particle count.
const PLANT_GROWTH_PARTICLES: i32 = 15;

/// Feeds bone meal from the inventory to young crops around the villager (vanilla
/// `UseBonemeal`).
pub struct UseBonemeal {
    next_work_cycle_time: i64,
    last_bonemealing_session: i64,
    time_worked_so_far: i32,
    crop_pos: Option<BlockPos>,
}

impl UseBonemeal {
    /// The behavior, which runs at most [`Behavior::DEFAULT_DURATION`] ticks.
    #[must_use]
    pub fn new() -> Behavior<Self> {
        Behavior::new(
            vec![
                (memory::LOOK_TARGET.key(), MemoryStatus::ValueAbsent),
                (memory::WALK_TARGET.key(), MemoryStatus::ValueAbsent),
            ],
            Self {
                next_work_cycle_time: 0,
                last_bonemealing_session: 0,
                time_worked_so_far: 0,
                crop_pos: None,
            },
        )
    }

    /// A uniformly chosen young crop next to the villager.
    fn pick_next_target(world: &World, body: &VillagerEntity) -> Option<BlockPos> {
        let center = body.block_position();
        let mut result = None;
        let mut count = 0;
        for x in -1..=1 {
            for y in -1..=1 {
                for z in -1..=1 {
                    let pos = center.offset(x, y, z);
                    if Self::valid_pos(pos, world) {
                        count += 1;
                        if rand::random_range(0..count) == 0 {
                            result = Some(pos);
                        }
                    }
                }
            }
        }
        result
    }

    fn valid_pos(block_pos: BlockPos, world: &World) -> bool {
        let state = world.get_block_state(block_pos);
        BLOCK_BEHAVIORS
            .get_behavior(state.get_block())
            .as_crop_block()
            .is_some_and(|crop| !crop.is_max_age(state))
    }

    fn set_current_crop_as_target(&self, body: &VillagerEntity) {
        let Some(pos) = self.crop_pos else {
            return;
        };
        let crop_pos_wrapper = BlockPosTracker::new(pos);
        let brain = body.living_base().brain();
        brain.set_memory(&memory::LOOK_TARGET, crop_pos_wrapper.into());
        brain.set_memory(
            &memory::WALK_TARGET,
            WalkTarget::new(
                crop_pos_wrapper.into(),
                SPEED_MODIFIER,
                CLOSE_ENOUGH_DISTANCE,
            ),
        );
    }

    fn count_bone_meal(body: &VillagerEntity) -> i32 {
        body.abstract_villager_base()
            .inventory()
            .lock()
            .items()
            .iter()
            .filter(|stack| stack.is(&vanilla_items::BONE_MEAL))
            .map(ItemStack::count)
            .sum()
    }

    /// Vanilla `setItemSlot(EquipmentSlot.MAINHAND, stack)`.
    fn set_main_hand(body: &VillagerEntity, item_stack: ItemStack) {
        let previous = body.equipment_in_slot(EquipmentSlot::MainHand);
        body.on_equip_item(EquipmentSlot::MainHand, &previous, &item_stack);
        body.living_base()
            .equipment()
            .lock()
            .set(EquipmentSlot::MainHand, item_stack);
    }
}

impl BehaviorHooks<VillagerEntity> for UseBonemeal {
    fn check_extra_start_conditions(&mut self, ctx: &BehaviorContext<'_, VillagerEntity>) -> bool {
        let tick_count = ctx.body.tick_count();
        let may_work = tick_count % CHECK_INTERVAL == 0
            && (self.last_bonemealing_session == 0
                || self.last_bonemealing_session + SESSION_COOLDOWN <= i64::from(tick_count));
        if !may_work || Self::count_bone_meal(ctx.body) <= 0 {
            return false;
        }
        self.crop_pos = Self::pick_next_target(ctx.world, ctx.body);
        self.crop_pos.is_some()
    }

    fn can_still_use(&mut self, _ctx: &BehaviorContext<'_, VillagerEntity>) -> bool {
        self.time_worked_so_far < BONEMEALING_DURATION && self.crop_pos.is_some()
    }

    fn start(&mut self, ctx: &BehaviorContext<'_, VillagerEntity>) {
        self.set_current_crop_as_target(ctx.body);
        Self::set_main_hand(ctx.body, ItemStack::new(&vanilla_items::BONE_MEAL));
        self.next_work_cycle_time = ctx.game_time;
        self.time_worked_so_far = 0;
    }

    fn stop(&mut self, ctx: &BehaviorContext<'_, VillagerEntity>) {
        Self::set_main_hand(ctx.body, ItemStack::empty());
        self.last_bonemealing_session = i64::from(ctx.body.tick_count());
    }

    fn tick(&mut self, ctx: &BehaviorContext<'_, VillagerEntity>) {
        let Some(target_pos) = self.crop_pos else {
            return;
        };
        let body = ctx.body;
        if ctx.game_time < self.next_work_cycle_time
            || !target_pos.closer_to_center_than(body.position(), WORK_DISTANCE)
        {
            return;
        }
        let bone_meal_slot = body
            .abstract_villager_base()
            .inventory()
            .lock()
            .items()
            .iter()
            .position(|stack| stack.is(&vanilla_items::BONE_MEAL));
        // Growing runs block updates, so the inventory is not locked meanwhile.
        if let Some(slot) = bone_meal_slot
            && BoneMealItem::grow(ctx.world, target_pos)
        {
            // Vanilla `BoneMealItem.growCrop` uses up the bone meal it grew with.
            body.abstract_villager_base()
                .inventory()
                .lock()
                .get_item_mut(slot)
                .shrink(1);
            ctx.world.level_event(
                level_events::PARTICLES_AND_SOUND_PLANT_GROWTH,
                target_pos,
                PLANT_GROWTH_PARTICLES,
                None,
            );
            self.crop_pos = Self::pick_next_target(ctx.world, body);
            self.set_current_crop_as_target(body);
            self.next_work_cycle_time = ctx.game_time + WORK_CYCLE_DELAY;
        }
        self.time_worked_so_far += 1;
    }
}

#[cfg(test)]
mod tests {
    use steel_registry::blocks::block_state_ext::BlockStateExt as _;
    use steel_registry::blocks::properties::BlockStateProperties;
    use steel_registry::item_stack::ItemStack;
    use steel_registry::{vanilla_blocks, vanilla_items};
    use steel_utils::BlockPos;

    use super::super::test_fixture::{FLOOR_Y, Fixture, TICK_LIMIT, TestVillager, on_floor};
    use super::UseBonemeal;
    use crate::entity::ai::brain::behavior::BehaviorControl as _;
    use crate::entity::ai::brain::memory;
    use crate::entity::{Entity as _, Mob as _};
    use crate::inventory::equipment::EquipmentSlot;

    const CROP: BlockPos = BlockPos::new(8, FLOOR_Y + 1, 8);
    const BONE_MEAL: i32 = 3;
    const MAX_WHEAT_AGE: u8 = 7;
    /// Vanilla's eight seconds between bone meal sessions.
    const SESSION_COOLDOWN: i32 = 160;

    fn young_crop(key: &'static str, bone_meal: i32) -> (Fixture, TestVillager) {
        let fixture = Fixture::new(key);
        fixture.set_block(CROP.below(), vanilla_blocks::FARMLAND.default_state());
        fixture.set_block(CROP, vanilla_blocks::WHEAT.default_state());
        let villager = fixture.spawn_villager(on_floor(8.5, 8.5));
        if bone_meal > 0 {
            villager.give(ItemStack::with_count(&vanilla_items::BONE_MEAL, bone_meal));
        }
        (fixture, villager)
    }

    fn crop_age(fixture: &Fixture) -> u8 {
        fixture
            .world()
            .get_block_state(CROP)
            .get_value(&BlockStateProperties::AGE_7)
    }

    #[test]
    fn a_villager_holding_bone_meal_grows_a_young_crop_it_stands_by() {
        let (fixture, villager) = young_crop("use_bonemeal_grow", BONE_MEAL);
        let mut behavior = UseBonemeal::new();

        assert!(fixture.try_start(&villager, &mut behavior));
        assert!(
            villager
                .villager
                .equipment_in_slot(EquipmentSlot::MainHand)
                .is(&vanilla_items::BONE_MEAL)
        );
        fixture.tick(&villager, &mut behavior);

        assert!(crop_age(&fixture) > 0);
        assert_eq!(villager.count(&vanilla_items::BONE_MEAL), BONE_MEAL - 1);

        behavior.do_stop(&fixture.ctx(&villager));
        assert!(
            villager
                .villager
                .equipment_in_slot(EquipmentSlot::MainHand)
                .is_empty()
        );
    }

    #[test]
    fn only_young_crops_are_fed_and_only_with_bone_meal() {
        let (fixture, villager) = young_crop("use_bonemeal_ripe", BONE_MEAL);
        fixture.set_block(
            CROP,
            vanilla_blocks::WHEAT
                .default_state()
                .set_value(&BlockStateProperties::AGE_7, MAX_WHEAT_AGE),
        );
        assert!(
            !fixture.try_start(&villager, &mut UseBonemeal::new()),
            "the crop is ripe"
        );

        let (fixture, villager) = young_crop("use_bonemeal_none", 0);
        assert!(
            !fixture.try_start(&villager, &mut UseBonemeal::new()),
            "no bone meal"
        );
    }

    #[test]
    fn sessions_are_eight_seconds_apart_on_whole_half_seconds() {
        let (fixture, villager) = young_crop("use_bonemeal_cooldown", BONE_MEAL);
        let mut behavior = UseBonemeal::new();
        for _ in 0..10 {
            villager.villager.advance_tick_count();
        }
        assert!(fixture.try_start(&villager, &mut behavior));
        behavior.do_stop(&fixture.ctx(&villager));
        let stopped_at = villager.villager.tick_count();
        // The walk and look sinks forget the targets once the villager arrives.
        villager.brain().erase_memory(&memory::WALK_TARGET);
        villager.brain().erase_memory(&memory::LOOK_TARGET);

        let restarted_at = (0..TICK_LIMIT)
            .find_map(|_| {
                villager.villager.advance_tick_count();
                fixture
                    .try_start(&villager, &mut behavior)
                    .then(|| villager.villager.tick_count())
            })
            .expect("bone meal is used again");

        assert_eq!(restarted_at, stopped_at + SESSION_COOLDOWN);
    }
}
