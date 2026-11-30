//! Vanilla `Cat`'s own goals: shying away from players while stray, being tempted by fish,
//! and curling up on its sleeping owner.

use std::sync::Arc;

use glam::DVec3;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::BlockStateProperties;
use steel_registry::vanilla_block_tags::BlockTag;
use steel_utils::{BlockPos, Downcast as _, WorldAabb};
use uuid::Uuid;

use super::CatEntity;
use crate::entity::ai::goal::{AvoidEntityGoal, Goal, GoalControls, TemptGoal, reduced_tick_delay};
use crate::entity::{
    Entity, LivingEntity as _, Mob as _, OwnableEntity as _, PathfinderMob, SharedEntity,
    TamableAnimal as _, entity_selector, runtime_random,
};
use crate::player::Player;

/// Vanilla `CatAvoidEntityGoal<>(this, Player.class, 16.0F, 0.8, 1.33)`.
const AVOID_PLAYER_DISTANCE: f32 = 16.0;
const AVOID_WALK_SPEED: f64 = 0.8;
pub(super) const AVOID_SPRINT_SPEED: f64 = 1.33;
/// Vanilla `CatTemptGoal(this, 0.6, ...)`: tempted cats creep.
pub(super) const TEMPT_SPEED: f64 = 0.6;
/// Vanilla `CatTemptGoal.tick`: a cat stops shying from its tempter one check in this many,
/// and starts again one in this many.
const SELECT_PLAYER_CHANCE: i32 = 600;
const DESELECT_PLAYER_CHANCE: i32 = 500;
/// Vanilla `CatRelaxOnOwnerGoal`: a cat comes to its owner's bed from this far, squared...
const RELAX_RANGE_SQR: f64 = 100.0;
/// ...walking at this speed...
const RELAX_SPEED: f64 = 1.1;
/// ...settles once this close, squared...
const ON_BED_DISTANCE_SQR: f64 = 2.5;
/// ...and lies down after this many ticks there.
const ON_BED_TICKS_BEFORE_LYING: i32 = 16;
/// ...looking at its owner at this turn speed meanwhile.
const LOOK_AT_OWNER_TURN: f32 = 45.0;
/// Vanilla `spaceIsOccupied`: another cat this close to the spot has taken it.
const OCCUPIED_RANGE: f64 = 2.0;
/// Vanilla `stop`: an owner who slept at least this many ticks may get a gift.
const GIFT_MIN_SLEEP_TICKS: i32 = 100;

fn cat(mob: &dyn PathfinderMob) -> Option<&CatEntity> {
    mob.downcast_ref::<CatEntity>()
}

fn is_stray(mob: &dyn PathfinderMob) -> bool {
    cat(mob).is_some_and(|cat| !cat.is_tame())
}

/// Vanilla `Cat.CatAvoidEntityGoal`: a stray shies away from players.
pub(super) struct CatAvoidEntityGoal {
    inner: AvoidEntityGoal,
}

impl CatAvoidEntityGoal {
    pub(super) fn players() -> Self {
        Self {
            inner: AvoidEntityGoal::with_selector(
                AVOID_PLAYER_DISTANCE,
                AVOID_WALK_SPEED,
                AVOID_SPRINT_SPEED,
                |target, _| {
                    target.as_player().is_some()
                        && entity_selector::no_creative_or_spectator(
                            target.as_entity_event_source(),
                        )
                },
            ),
        }
    }
}

impl Goal for CatAvoidEntityGoal {
    fn controls(&self) -> GoalControls {
        self.inner.controls()
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        is_stray(mob) && self.inner.can_use(mob)
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        is_stray(mob) && self.inner.can_continue_to_use(mob)
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        self.inner.start(mob);
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        self.inner.stop(mob);
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, entity: &SharedEntity) {
        self.inner.tick(mob, entity);
    }
}

/// Vanilla `Cat.CatTemptGoal`: fish tempt a stray, which a moving player scares off unless
/// it took to that player for a while.
pub(super) struct CatTemptGoal {
    inner: TemptGoal,
    /// Vanilla `selectedPlayer`: the tempter the stray currently does not shy from.
    selected_player: Option<Uuid>,
}

impl CatTemptGoal {
    pub(super) fn new() -> Self {
        Self {
            inner: TemptGoal::new(TEMPT_SPEED, CatEntity::is_cat_food, true)
                .with_scare_condition(|mob| cat(mob).is_none_or(|cat| !cat.is_tempter_selected())),
            selected_player: None,
        }
    }

    fn tempter(&self) -> Option<Uuid> {
        self.inner.player().map(|player| player.uuid())
    }
}

impl Goal for CatTemptGoal {
    fn controls(&self) -> GoalControls {
        self.inner.controls()
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.inner.can_use(mob) && is_stray(mob)
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        if let Some(cat) = cat(mob) {
            cat.set_tempter_selected(
                self.selected_player.is_some() && self.selected_player == self.tempter(),
            );
        }
        self.inner.can_continue_to_use(mob)
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        self.inner.start(mob);
        if let Some(cat) = cat(mob) {
            cat.set_tempted(true);
        }
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        self.inner.stop(mob);
        if let Some(cat) = cat(mob) {
            cat.set_tempted(false);
        }
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, entity: &SharedEntity) {
        self.inner.tick(mob, entity);
        if self.selected_player.is_none()
            && rand::random_range(0..reduced_tick_delay(SELECT_PLAYER_CHANCE)) == 0
        {
            self.selected_player = self.tempter();
        } else if rand::random_range(0..reduced_tick_delay(DESELECT_PLAYER_CHANCE)) == 0 {
            self.selected_player = None;
        }
    }
}

/// Vanilla `Cat.CatRelaxOnOwnerGoal`: a tamed cat comes to its sleeping owner's bed, settles
/// in, lies down, and may bring a gift when the owner wakes.
pub(super) struct CatRelaxOnOwnerGoal {
    owner: Option<Arc<Player>>,
    goal_pos: Option<BlockPos>,
    on_bed_ticks: i32,
}

impl CatRelaxOnOwnerGoal {
    pub(super) const fn new() -> Self {
        Self {
            owner: None,
            goal_pos: None,
            on_bed_ticks: 0,
        }
    }

    /// Vanilla `spaceIsOccupied`: another cat lies or settles in at the spot.
    fn space_is_occupied(cat: &CatEntity, goal_pos: BlockPos) -> bool {
        let Some(world) = cat.level() else {
            return false;
        };
        let area = WorldAabb::single(goal_pos.0).inflate(OCCUPIED_RANGE);
        world.has_entity_in_aabb_matching(&area, |entity| {
            entity.id() != cat.id()
                && entity
                    .downcast_ref::<CatEntity>()
                    .is_some_and(|other| other.is_lying() || other.is_relax_state_one())
        })
    }

    fn move_to_goal(cat: &CatEntity, goal_pos: BlockPos) {
        cat.move_to_pos(
            DVec3::new(
                f64::from(goal_pos.x()),
                f64::from(goal_pos.y()),
                f64::from(goal_pos.z()),
            ),
            RELAX_SPEED,
        );
    }
}

impl Goal for CatRelaxOnOwnerGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::EMPTY
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        let (Some(cat), Some(world)) = (cat(mob), mob.level()) else {
            return false;
        };
        if !cat.is_tame() || cat.is_ordered_to_sit() {
            return false;
        }
        let Some(owner) = cat.owner() else {
            return false;
        };
        let Some(owner) = owner
            .as_player()
            .and_then(|player| world.players.get_by_uuid(&player.uuid()))
        else {
            return false;
        };
        self.owner = Some(Arc::clone(&owner));
        if !owner.is_sleeping()
            || cat.position().distance_squared(owner.position()) > RELAX_RANGE_SQR
        {
            return false;
        }
        let owner_pos = owner.block_position();
        let owner_state = world.get_block_state(owner_pos);
        if !owner_state.get_block().has_tag(&BlockTag::CATS_CAN_LIE_ON) {
            return false;
        }
        let goal_pos = owner_state
            .try_get_value(&BlockStateProperties::HORIZONTAL_FACING)
            .map_or(owner_pos, |facing| owner_pos.relative(facing.opposite()));
        self.goal_pos = Some(goal_pos);
        !Self::space_is_occupied(cat, goal_pos)
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        let Some(cat) = cat(mob) else {
            return false;
        };
        cat.is_tame()
            && !cat.is_ordered_to_sit()
            && self.owner.as_ref().is_some_and(|owner| owner.is_sleeping())
            && self
                .goal_pos
                .is_some_and(|goal_pos| !Self::space_is_occupied(cat, goal_pos))
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        let (Some(cat), Some(goal_pos)) = (cat(mob), self.goal_pos) else {
            return;
        };
        cat.set_in_sitting_pose(false);
        Self::move_to_goal(cat, goal_pos);
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        let Some(cat) = cat(mob) else {
            return;
        };
        cat.set_lying(false);
        let slept_long_enough = self
            .owner
            .as_ref()
            .is_some_and(|owner| owner.sleep_counter() >= GIFT_MIN_SLEEP_TICKS);
        if slept_long_enough
            && let Some(world) = cat.level()
            && rand::random::<f32>() < world.cat_waking_up_gift_chance()
        {
            cat.give_morning_gift(&mut runtime_random());
        }
        self.on_bed_ticks = 0;
        cat.set_relax_state_one(false);
        cat.mob_base().navigation().lock().stop();
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, _entity: &SharedEntity) {
        let (Some(cat), Some(owner), Some(goal_pos)) = (cat(mob), &self.owner, self.goal_pos)
        else {
            return;
        };
        cat.set_in_sitting_pose(false);
        Self::move_to_goal(cat, goal_pos);
        if cat.position().distance_squared(owner.position()) < ON_BED_DISTANCE_SQR {
            self.on_bed_ticks += 1;
            if self.on_bed_ticks > reduced_tick_delay(ON_BED_TICKS_BEFORE_LYING) {
                cat.set_lying(true);
                cat.set_relax_state_one(false);
            } else {
                cat.look_at_turning(owner.as_ref(), LOOK_AT_OWNER_TURN, LOOK_AT_OWNER_TURN);
                cat.set_relax_state_one(true);
            }
        } else {
            cat.set_lying(false);
        }
    }
}
