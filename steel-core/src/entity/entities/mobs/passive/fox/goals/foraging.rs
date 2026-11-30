//! Vanilla `Fox`'s foraging goals: picking sweet and glow berries, and fetching dropped
//! items into an empty mouth.

use std::sync::Arc;

use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::{BlockStateProperties, BoolProperty, IntProperty};
use steel_registry::item_stack::ItemStack;
use steel_registry::vanilla_game_rules::MOB_GRIEFING;
use steel_registry::{sound_events, vanilla_blocks, vanilla_game_events, vanilla_items};
use steel_utils::types::UpdateFlags;
use steel_utils::{BlockPos, BlockStateId, Downcast as _};

use super::fox;
use crate::behavior::blocks::CaveVinesBlock;
use crate::entity::ai::goal::{Goal, GoalControls, MoveToBlockGoal, reduced_tick_delay};
use crate::entity::entities::{FoxEntity, ItemEntity};
use crate::entity::{Entity, LivingEntity, PathfinderMob, SharedEntity};
use crate::world::World;
use crate::world::game_event::GameEventContext;

const SWEET_BERRY_AGE: &IntProperty = &BlockStateProperties::AGE_3;
const BERRIES: &BoolProperty = &BlockStateProperties::BERRIES;
/// Vanilla `FoxEatBerriesGoal(1.2F, 12, 1)`.
const EAT_BERRIES_SPEED: f64 = 1.2_f32 as f64;
const EAT_BERRIES_SEARCH_RANGE: i32 = 12;
const EAT_BERRIES_VERTICAL_SEARCH_RANGE: i32 = 1;
/// The fox picks from within this distance of the berries...
const EAT_BERRIES_ACCEPTED_DISTANCE: f64 = 2.0;
/// ...re-paths this often on the way...
const EAT_BERRIES_RECALCULATE_PATH_INTERVAL: i32 = 100;
/// ...sniffing with this chance each tick...
const SNIFF_CHANCE: f32 = 0.05;
/// ...and waits this many ticks there before picking (vanilla `WAIT_TICKS`).
const WAIT_TICKS: i32 = 40;
/// A bush this old has berries; picking leaves it this old.
const RIPE_BUSH_AGE: u8 = 2;
const PICKED_BUSH_AGE: u8 = 1;
const FULL_BUSH_AGE: u8 = 3;
/// A bush gives one or two berries, and one more when full.
const BERRIES_SPREAD: i32 = 2;
const SOUND_VOLUME: f32 = 1.0;
const SOUND_PITCH: f32 = 1.0;

/// Vanilla `FoxSearchForItemsGoal`: items this close are fetched...
const SEARCH_RANGE: f64 = 8.0;
/// ...on a one-in-`reducedTickDelay(10)` check...
const SEARCH_CHANCE: i32 = reduced_tick_delay(10);
/// ...at this speed.
const FETCH_SPEED: f64 = 1.2_f32 as f64;

/// Whether `state` is cave vines bearing glow berries.
fn has_glow_berries(state: BlockStateId) -> bool {
    state.try_get_value(BERRIES) == Some(true)
}

/// Vanilla `FoxEatBerriesGoal`: a fox walks to ripe sweet berries or glow berries and
/// picks them, keeping one in its mouth when it has room.
pub(in super::super) struct FoxEatBerriesGoal {
    inner: MoveToBlockGoal,
    ticks_waited: i32,
}

impl FoxEatBerriesGoal {
    pub(super) fn new() -> Self {
        Self {
            inner: MoveToBlockGoal::with_vertical_search_range(
                EAT_BERRIES_SPEED,
                EAT_BERRIES_SEARCH_RANGE,
                EAT_BERRIES_VERTICAL_SEARCH_RANGE,
                Self::is_valid_target,
            )
            .with_accepted_distance(EAT_BERRIES_ACCEPTED_DISTANCE)
            .with_recalculate_path_interval(EAT_BERRIES_RECALCULATE_PATH_INTERVAL),
            ticks_waited: 0,
        }
    }

    fn is_valid_target(level: &World, pos: BlockPos) -> bool {
        let state = level.get_block_state(pos);
        state.get_block() == &vanilla_blocks::SWEET_BERRY_BUSH
            && state.get_value(SWEET_BERRY_AGE) >= RIPE_BUSH_AGE
            || has_glow_berries(state)
    }

    /// Picks the berries, if mob griefing allows.
    fn on_reached_target(&self, fox: &FoxEntity, world: &Arc<World>) {
        if !world.get_game_rule(&MOB_GRIEFING) {
            return;
        }
        let pos = self.inner.block_pos();
        let state = world.get_block_state(pos);
        if state.get_block() == &vanilla_blocks::SWEET_BERRY_BUSH {
            Self::pick_sweet_berries(fox, world, pos, state);
        } else if has_glow_berries(state) {
            let _ = CaveVinesBlock::use_block(fox, state, world, pos);
        }
    }

    /// Picks a bush back to its second age: a berry into an empty mouth, the rest
    /// dropped.
    fn pick_sweet_berries(fox: &FoxEntity, world: &Arc<World>, pos: BlockPos, state: BlockStateId) {
        let age = state.get_value(SWEET_BERRY_AGE);
        let mut count = 1 + rand::random_range(0..BERRIES_SPREAD) + i32::from(age == FULL_BUSH_AGE);
        if fox.mouth_item().is_empty() {
            fox.set_mouth_item(ItemStack::new(&vanilla_items::SWEET_BERRIES));
            count -= 1;
        }
        if count > 0 {
            world.pop_resource(
                pos,
                ItemStack::with_count(&vanilla_items::SWEET_BERRIES, count),
            );
        }
        fox.play_sound(
            &sound_events::BLOCK_SWEET_BERRY_BUSH_PICK_BERRIES,
            SOUND_VOLUME,
            SOUND_PITCH,
        );
        world.set_block(
            pos,
            state.set_value(SWEET_BERRY_AGE, PICKED_BUSH_AGE),
            UpdateFlags::UPDATE_CLIENTS,
        );
        world.game_event(
            &vanilla_game_events::BLOCK_CHANGE,
            pos,
            &GameEventContext::new(Some(fox), None),
        );
    }
}

impl Goal for FoxEatBerriesGoal {
    fn controls(&self) -> GoalControls {
        self.inner.controls()
    }

    fn requires_update_every_tick(&self) -> bool {
        self.inner.requires_update_every_tick()
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        fox(mob).is_some_and(|fox| !fox.is_sleeping()) && self.inner.can_use(mob)
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.inner.can_continue_to_use(mob)
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        self.ticks_waited = 0;
        if let Some(fox) = fox(mob) {
            fox.set_sitting(false);
        }
        self.inner.start(mob);
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, entity: &SharedEntity) {
        if self.inner.is_reached_target() {
            if self.ticks_waited >= WAIT_TICKS {
                if let (Some(fox), Some(world)) = (fox(mob), mob.level()) {
                    self.on_reached_target(fox, &world);
                }
            } else {
                self.ticks_waited += 1;
            }
        } else if rand::random::<f32>() < SNIFF_CHANCE {
            mob.play_sound(&sound_events::ENTITY_FOX_SNIFF, SOUND_VOLUME, SOUND_PITCH);
        }
        self.inner.tick(mob, entity);
    }
}

/// Vanilla `FoxSearchForItemsGoal`: a fox with an empty mouth and nothing else on its mind
/// fetches a dropped item nearby.
pub(in super::super) struct FoxSearchForItemsGoal;

impl FoxSearchForItemsGoal {
    pub(super) const fn new() -> Self {
        Self
    }

    /// Vanilla `ALLOWED_ITEMS` around the fox.
    fn items(mob: &dyn PathfinderMob) -> Vec<SharedEntity> {
        let Some(world) = mob.level() else {
            return Vec::new();
        };
        world.get_entities_in_aabb_matching(&mob.bounding_box().inflate(SEARCH_RANGE), |entity| {
            entity
                .downcast_ref::<ItemEntity>()
                .is_some_and(|item| !item.has_pickup_delay() && item.is_alive())
        })
    }

    fn fetch_first(mob: &dyn PathfinderMob) {
        if let Some(item) = Self::items(mob).first() {
            mob.move_to_pos(item.position(), FETCH_SPEED);
        }
    }
}

impl Goal for FoxSearchForItemsGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::MOVE
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        let Some(fox) = fox(mob) else {
            return false;
        };
        if !fox.mouth_item().is_empty()
            || mob.target().is_some()
            || mob.last_hurt_by_mob().is_some()
            || !fox.can_move()
            || rand::random_range(0..SEARCH_CHANCE) != 0
        {
            return false;
        }
        !Self::items(mob).is_empty() && fox.mouth_item().is_empty()
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        Self::fetch_first(mob);
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, _entity: &SharedEntity) {
        if fox(mob).is_some_and(|fox| fox.mouth_item().is_empty()) {
            Self::fetch_first(mob);
        }
    }
}
