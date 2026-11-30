//! Vanilla `Dolphin`'s own goals: leading players to treasure, swimming alongside them and
//! playing with items.

use glam::DVec3;
use std::f32::consts::{FRAC_PI_2, FRAC_PI_8, TAU};

use steel_math::{DEG_TO_RAD, trig};
use steel_registry::fluid::FluidStateExt as _;
use steel_registry::item_stack::ItemStack;
use steel_registry::vanilla_structure_tags::StructureTag;
use steel_registry::{REGISTRY, TaggedRegistryExt as _, sound_events, vanilla_mob_effects};
use steel_utils::entity_events::EntityStatus;
use steel_utils::{BlockPos, Downcast as _, Identifier};

use super::DolphinEntity;
use crate::behavior::BlockStateBehaviorExt as _;
use crate::entity::ai::goal::random_pos::default_random_pos_towards;
use crate::entity::ai::goal::{Goal, GoalControls, reduced_tick_delay};
use crate::entity::ai::path::PathComputationType;
use crate::entity::ai::targeting::TargetingConditions;
use crate::entity::entities::ItemEntity;
use crate::entity::{Entity, LivingEntity, Mob, MobEffectInstance, PathfinderMob, SharedEntity};
use crate::fluid::get_fluid_state_from_block;
use crate::inventory::equipment::EquipmentSlot;
use crate::player::Player;
use crate::worldgen::structure::{StructureSearch, StructureSearchPoll};

/// Vanilla `DolphinSwimToTreasureGoal`: a dolphin needs this much air to lead the way.
const TREASURE_MIN_AIR: i32 = 100;
/// Vanilla `findNearestMapStructure`'s search radius for dolphins, in placement cells.
const TREASURE_SEARCH_RADIUS: i32 = 50;
/// The dolphin is there once the treasure is this close horizontally.
const TREASURE_REACHED_DISTANCE: f64 = 4.0;
/// Vanilla `getPosTowards` ranges and spreads of each step towards the treasure.
const TREASURE_STEP_HORIZONTAL: i32 = 16;
const TREASURE_STEP_VERTICAL: i32 = 1;
const TREASURE_STEP_SPREAD: f64 = FRAC_PI_8 as f64;
const TREASURE_RETRY_HORIZONTAL: i32 = 8;
const TREASURE_RETRY_VERTICAL: i32 = 4;
const TREASURE_UNDERWATER_RETRY_VERTICAL: i32 = 5;
const TREASURE_RETRY_SPREAD: f64 = FRAC_PI_2 as f64;
const TREASURE_SWIM_SPEED: f64 = 1.3;
/// Vanilla's look limits add this to the dolphin's head yaw limit.
const LOOK_EXTRA_Y_ROT: f32 = 20.0;
/// Once in this many ticks on average the dolphin signals the way to the treasure.
const TREASURE_SIGNAL_TICKS: i32 = 80;

/// Vanilla `SWIM_WITH_PLAYER_TARGETING`'s range.
const SWIM_WITH_PLAYER_RANGE: f64 = 10.0;
/// Players farther than this, squared, are left behind.
const SWIM_WITH_PLAYER_MAX_DISTANCE_SQR: f64 = 256.0;
/// Closer than this, squared, the dolphin stops to keep pace.
const SWIM_WITH_PLAYER_CLOSE_SQR: f64 = 6.25;
/// Ticks of Dolphin's Grace each grant gives.
const DOLPHINS_GRACE_TICKS: i32 = 100;
/// A swimming player gets a fresh grant once in this many ticks on average.
const DOLPHINS_GRACE_REFRESH_ODDS: i32 = 6;

/// Vanilla `MoveToItemGoal` and `PlayWithItemsGoal` search this far on every axis.
const ITEM_SEARCH_RANGE: f64 = 8.0;
const ITEM_SWIM_SPEED: f64 = 1.2_f32 as f64;
/// The dolphin waits up to this many ticks before chasing items again after a toss.
const ITEM_COOLDOWN_BOUND: i32 = 100;
const PLAY_SOUND_VOLUME: f32 = 1.0;
const PLAY_SOUND_PITCH: f32 = 1.0;
/// Vanilla `ItemGoal.drop`: tossed items leave from just below the eyes...
const TOSS_HEIGHT_BELOW_EYES: f64 = 0.3_f32 as f64;
/// ...cannot be picked up for this long...
const TOSS_PICKUP_DELAY: i32 = 40;
/// ...and fly off at this speed, plus a little random drift.
const TOSS_SPEED: f32 = 0.3;
const TOSS_UPWARD_FACTOR: f32 = 1.5;
const TOSS_DRIFT: f32 = 0.02;

fn dolphin(mob: &dyn PathfinderMob) -> Option<&DolphinEntity> {
    mob.downcast_ref::<DolphinEntity>()
}

/// The structures `#dolphin_located` lists.
fn dolphin_located_structures() -> Vec<Identifier> {
    REGISTRY
        .structures
        .get_tag(&StructureTag::DOLPHIN_LOCATED)
        .map_or_default(|structures| {
            structures
                .iter()
                .map(|structure| structure.key.clone())
                .collect()
        })
}

/// Vanilla `Dolphin.DolphinSwimToTreasureGoal`: a fed dolphin swims towards the nearest
/// treasure structure.
///
/// Vanilla finds the structure synchronously in `start`. Steel's search loads candidate
/// chunks in the background, so the goal keeps running while the search is pending and
/// picks up its answer on a later tick.
#[derive(Default)]
pub(super) struct DolphinSwimToTreasureGoal {
    stuck: bool,
    search: Option<StructureSearch>,
}

impl DolphinSwimToTreasureGoal {
    /// Whether the dolphin is within reach of `treasure` (vanilla's `closerToCenterThan` at
    /// the dolphin's height).
    fn reached(dolphin: &DolphinEntity, treasure: BlockPos) -> bool {
        let position = dolphin.position();
        BlockPos::containing(f64::from(treasure.x()), position.y, f64::from(treasure.z()))
            .closer_to_center_than(position, TREASURE_REACHED_DISTANCE)
    }

    /// Takes the search's answer once it has one.
    fn poll_search(&mut self, dolphin: &DolphinEntity) {
        let Some(search) = &mut self.search else {
            return;
        };
        match search.poll() {
            StructureSearchPoll::Pending => return,
            StructureSearchPoll::Found(located) => {
                dolphin.state.lock().treasure_pos = Some(located.pos);
                dolphin.broadcast_entity_event(EntityStatus::DolphinLookingForTreasure);
            }
            StructureSearchPoll::NotFound | StructureSearchPoll::Cancelled => self.stuck = true,
        }
        self.search = None;
    }

    /// The vanilla tick: picks the next step towards the treasure once the last is done.
    fn swim_towards(&mut self, dolphin: &DolphinEntity, treasure: BlockPos) {
        if !dolphin.close_to_next_pos() && !dolphin.mob_base().navigation().lock().is_done() {
            return;
        }
        let Some(world) = dolphin.level() else {
            return;
        };
        let target = treasure.get_center();
        let mut next = default_random_pos_towards(
            dolphin,
            TREASURE_STEP_HORIZONTAL,
            TREASURE_STEP_VERTICAL,
            target,
            TREASURE_STEP_SPREAD,
        )
        .or_else(|| {
            default_random_pos_towards(
                dolphin,
                TREASURE_RETRY_HORIZONTAL,
                TREASURE_RETRY_VERTICAL,
                target,
                TREASURE_RETRY_SPREAD,
            )
        });
        if let Some(pos) = next {
            let block = BlockPos::containing(pos.x, pos.y, pos.z);
            let state = world.get_block_state(block);
            if !get_fluid_state_from_block(state).is_water()
                || !state.is_pathfindable(PathComputationType::Water)
            {
                next = default_random_pos_towards(
                    dolphin,
                    TREASURE_RETRY_HORIZONTAL,
                    TREASURE_UNDERWATER_RETRY_VERTICAL,
                    target,
                    TREASURE_RETRY_SPREAD,
                );
            }
        }
        let Some(next) = next else {
            self.stuck = true;
            return;
        };

        dolphin
            .mob_base()
            .controls()
            .lock()
            .look_control
            .set_look_at(
                next,
                dolphin.max_head_y_rot() + LOOK_EXTRA_Y_ROT,
                dolphin.max_head_x_rot(),
            );
        dolphin.move_to_pos(next, TREASURE_SWIM_SPEED);
        // Vanilla `adjustedTickDelay`, for a goal that does not tick every tick.
        if rand::random_range(0..reduced_tick_delay(TREASURE_SIGNAL_TICKS)) == 0 {
            dolphin.broadcast_entity_event(EntityStatus::DolphinLookingForTreasure);
        }
    }
}

impl Goal for DolphinSwimToTreasureGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::MOVE | GoalControls::LOOK
    }

    fn is_interruptable(&self) -> bool {
        false
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        dolphin(mob).is_some_and(DolphinEntity::got_fish) && mob.air_supply() >= TREASURE_MIN_AIR
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        let Some(dolphin) = dolphin(mob) else {
            return false;
        };
        if self.stuck || mob.air_supply() < TREASURE_MIN_AIR {
            return false;
        }
        if self.search.is_some() {
            return true;
        }
        dolphin
            .treasure_pos()
            .is_some_and(|treasure| !Self::reached(dolphin, treasure))
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        let Some(dolphin) = dolphin(mob) else {
            return;
        };
        let Some(world) = mob.level() else {
            return;
        };
        self.stuck = false;
        mob.mob_base().navigation().lock().stop();
        self.search = StructureSearch::start(
            &world,
            &dolphin_located_structures(),
            mob.block_position(),
            TREASURE_SEARCH_RADIUS,
        );
        if self.search.is_none() {
            self.stuck = true;
        }
        self.poll_search(dolphin);
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        self.search = None;
        let Some(dolphin) = dolphin(mob) else {
            return;
        };
        if dolphin
            .treasure_pos()
            .is_none_or(|treasure| Self::reached(dolphin, treasure))
            || self.stuck
        {
            dolphin.set_got_fish(false);
        }
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, _entity: &SharedEntity) {
        let Some(dolphin) = dolphin(mob) else {
            return;
        };
        self.poll_search(dolphin);
        if self.search.is_some() {
            return;
        }
        if let Some(treasure) = dolphin.treasure_pos() {
            self.swim_towards(dolphin, treasure);
        }
    }
}

/// Vanilla `Dolphin.DolphinSwimWithPlayerGoal`: swims alongside a swimming player, granting
/// Dolphin's Grace.
pub(super) struct DolphinSwimWithPlayerGoal {
    speed_modifier: f64,
    targeting: TargetingConditions,
    player: Option<SharedEntity>,
}

impl DolphinSwimWithPlayerGoal {
    pub(super) fn new(speed_modifier: f64) -> Self {
        Self {
            speed_modifier,
            targeting: TargetingConditions::for_non_combat()
                .range(SWIM_WITH_PLAYER_RANGE)
                .ignore_line_of_sight(),
            player: None,
        }
    }

    fn grace(dolphin: &dyn PathfinderMob, player: &SharedEntity) {
        if let Some(player) = player.as_living_entity() {
            player.add_mob_effect_with_source(
                MobEffectInstance::with_duration(
                    vanilla_mob_effects::DOLPHINS_GRACE,
                    DOLPHINS_GRACE_TICKS,
                    0,
                ),
                Some(dolphin.as_entity_event_source()),
            );
        }
    }
}

impl Goal for DolphinSwimWithPlayerGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::MOVE | GoalControls::LOOK
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        let Some(world) = mob.level() else {
            return false;
        };
        let Some(dolphin) = mob.as_living_entity() else {
            return false;
        };
        let player = world.nearest_player(mob.position(), -1.0, |player: &Player| {
            self.targeting.test(&world, Some(dolphin), player)
        });
        self.player = player.map(|player| -> SharedEntity { player });
        self.player.as_ref().is_some_and(|player| {
            player.is_swimming() && mob.target().is_none_or(|target| target.id() != player.id())
        })
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.player.as_ref().is_some_and(|player| {
            player.is_swimming()
                && mob.distance_to_sqr(player.position()) < SWIM_WITH_PLAYER_MAX_DISTANCE_SQR
        })
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        if let Some(player) = &self.player {
            Self::grace(mob, player);
        }
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        self.player = None;
        mob.mob_base().navigation().lock().stop();
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, _entity: &SharedEntity) {
        let Some(player) = &self.player else {
            return;
        };
        let position = player.position();
        mob.mob_base().controls().lock().look_control.set_look_at(
            DVec3::new(position.x, player.get_eye_y(), position.z),
            mob.max_head_y_rot() + LOOK_EXTRA_Y_ROT,
            mob.max_head_x_rot(),
        );
        if mob.distance_to_sqr(position) < SWIM_WITH_PLAYER_CLOSE_SQR {
            mob.mob_base().navigation().lock().stop();
        } else {
            mob.move_to_pos(position, self.speed_modifier);
        }
        if player.is_swimming() && rand::random_range(0..DOLPHINS_GRACE_REFRESH_ODDS) == 0 {
            Self::grace(mob, player);
        }
    }
}

/// Vanilla `Dolphin.ItemGoal.dropItem`: tosses the held item away, returning whether there
/// was one.
fn toss_held_item(dolphin: &DolphinEntity) -> bool {
    let held = dolphin.equipment_in_slot(EquipmentSlot::MainHand);
    if held.is_empty() {
        return false;
    }
    toss(dolphin, held);
    dolphin
        .living_base()
        .equipment()
        .lock()
        .set(EquipmentSlot::MainHand, ItemStack::empty());
    true
}

/// Vanilla `Dolphin.ItemGoal.drop`.
fn toss(dolphin: &DolphinEntity, item: ItemStack) {
    let Some(world) = dolphin.level() else {
        return;
    };
    let position = dolphin.position();
    let hand = DVec3::new(
        position.x,
        dolphin.get_eye_y() - TOSS_HEIGHT_BELOW_EYES,
        position.z,
    );
    let Some(thrown) = world.spawn_item(hand, item) else {
        return;
    };
    thrown.set_pickup_delay(TOSS_PICKUP_DELAY);
    thrown.set_thrower(dolphin.uuid());
    let (yaw, pitch) = dolphin.rotation();
    let y_rot = yaw * DEG_TO_RAD;
    let x_rot = pitch * DEG_TO_RAD;
    let direction = rand::random::<f32>() * TAU;
    let drift = TOSS_DRIFT * rand::random::<f32>();
    thrown.set_velocity(DVec3::new(
        f64::from(TOSS_SPEED * -trig::sin(y_rot) * trig::cos(x_rot) + trig::cos(direction) * drift),
        f64::from(TOSS_SPEED * trig::sin(x_rot) * TOSS_UPWARD_FACTOR),
        f64::from(TOSS_SPEED * trig::cos(y_rot) * trig::cos(x_rot) + trig::sin(direction) * drift),
    ));
}

/// Vanilla `Dolphin.ALLOWED_ITEMS`, found within [`ITEM_SEARCH_RANGE`].
fn floating_items(dolphin: &dyn PathfinderMob) -> Vec<SharedEntity> {
    let Some(world) = dolphin.level() else {
        return Vec::new();
    };
    world.get_entities_of_class_matching(
        &dolphin.bounding_box().inflate(ITEM_SEARCH_RANGE),
        |entity| {
            entity.downcast_ref::<ItemEntity>().is_some_and(|item| {
                !item.has_pickup_delay() && item.is_alive() && item.is_in_water()
            })
        },
    )
}

/// Vanilla `Dolphin.MoveToItemGoal`: swims to floating items to pick them up.
#[derive(Default)]
pub(super) struct MoveToItemGoal {
    cooldown: i32,
}

impl Goal for MoveToItemGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::MOVE
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.cooldown <= mob.tick_count() && !floating_items(mob).is_empty()
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        if let Some(item) = floating_items(mob).first() {
            mob.move_to_pos(item.position(), ITEM_SWIM_SPEED);
            mob.play_sound(
                &sound_events::ENTITY_DOLPHIN_PLAY,
                PLAY_SOUND_VOLUME,
                PLAY_SOUND_PITCH,
            );
        }
        self.cooldown = 0;
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        if dolphin(mob).is_some_and(toss_held_item) {
            self.cooldown = mob.tick_count() + rand::random_range(0..ITEM_COOLDOWN_BOUND);
        }
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, _entity: &SharedEntity) {
        if let Some(item) = floating_items(mob).first() {
            mob.move_to_pos(item.position(), ITEM_SWIM_SPEED);
        }
    }
}

/// Vanilla `Dolphin.PlayWithItemsGoal`: tosses whatever the dolphin holds.
pub(super) struct PlayWithItemsGoal;

impl Goal for PlayWithItemsGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::EMPTY
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        !mob.equipment_in_slot(EquipmentSlot::MainHand).is_empty()
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        if let Some(dolphin) = dolphin(mob) {
            toss_held_item(dolphin);
        }
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, _entity: &SharedEntity) {
        if let Some(dolphin) = dolphin(mob) {
            toss_held_item(dolphin);
        }
    }
}
