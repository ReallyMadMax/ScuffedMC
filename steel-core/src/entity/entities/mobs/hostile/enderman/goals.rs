//! The enderman's goals: it freezes when stared at, angers at whoever stares, and moves
//! blocks around.

use glam::DVec3;
use steel_math::fast_floor;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::vanilla_block_tags::BlockTag;
use steel_registry::vanilla_game_rules::MOB_GRIEFING;
use steel_registry::{vanilla_attributes, vanilla_blocks, vanilla_game_events};
use steel_utils::types::UpdateFlags;
use steel_utils::{BlockPos, Downcast as _, WorldAabb};

use super::EndermanEntity;
use crate::behavior::BLOCK_BEHAVIORS;
use crate::entity::ai::goal::{
    Goal, GoalControls, NearestAttackableTargetGoal, reduced_tick_delay,
};
use crate::entity::ai::targeting::TargetingConditions;
use crate::entity::{Entity, NeutralMob as _, PathfinderMob, SharedEntity};
use crate::player::Player;
use crate::world::game_event::GameEventContext;
use crate::world::{ClipBlockShape, ClipFluid, World};

/// Vanilla `getHeadRotSpeed` / `getMaxHeadXRot` defaults, which `setLookAt(x, y, z)` uses.
const DEFAULT_HEAD_ROT_SPEED: f32 = 10.0;
const DEFAULT_MAX_HEAD_X_ROT: f32 = 40.0;
/// A staring player this close (squared) freezes the enderman.
const FREEZE_DISTANCE_SQR: f64 = 256.0;
/// Vanilla `reducedTickDelay(2000)` / `reducedTickDelay(20)`: how rarely blocks move.
const LEAVE_BLOCK_CHANCE: i32 = 2000;
const TAKE_BLOCK_CHANCE: i32 = 20;
/// The stare-aggro delay and the stalking teleport delay, before tick reduction.
const AGGRO_DELAY: i32 = 5;
const TELEPORT_TOWARDS_DELAY: i32 = 30;
/// Stared at from closer than this (squared), the enderman teleports away.
const STARED_TELEPORT_DISTANCE_SQR: f64 = 16.0;
/// A target further than this (squared) is stalked by teleporting.
const STALK_DISTANCE_SQR: f64 = 256.0;
const LOOK_AT_STARER_MAX_ROT: f32 = 10.0;
const LOOK_FOR_PLAYER_INTERVAL: i32 = 10;

fn enderman(mob: &dyn PathfinderMob) -> Option<&EndermanEntity> {
    mob.downcast_ref::<EndermanEntity>()
}

/// Vanilla `AABB.unitCubeFromLowerCorner`.
fn unit_cube(pos: BlockPos) -> WorldAabb {
    let corner = DVec3::new(f64::from(pos.x()), f64::from(pos.y()), f64::from(pos.z()));
    WorldAabb::from_min_max(corner, corner + DVec3::ONE)
}

fn mob_griefing(world: &World) -> bool {
    world.get_game_rule(&MOB_GRIEFING)
}

/// Vanilla `Enderman.EndermanFreezeWhenLookedAt`: holds still and stares back.
pub(super) struct EndermanFreezeWhenLookedAt {
    target: Option<SharedEntity>,
}

impl EndermanFreezeWhenLookedAt {
    pub(super) const fn new() -> Self {
        Self { target: None }
    }
}

impl Goal for EndermanFreezeWhenLookedAt {
    fn controls(&self) -> GoalControls {
        GoalControls::JUMP | GoalControls::MOVE
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.target = mob.target();
        let (Some(enderman), Some(target)) = (enderman(mob), self.target.as_ref()) else {
            return false;
        };
        let Some(player) = target.as_player() else {
            return false;
        };
        target.position().distance_squared(mob.position()) <= FREEZE_DISTANCE_SQR
            && enderman.is_being_stared_by(player)
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        mob.mob_base().navigation().lock().stop();
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, _entity: &SharedEntity) {
        let Some(target) = &self.target else {
            return;
        };
        let position = target.position();
        mob.mob_base().controls().lock().look_control.set_look_at(
            DVec3::new(position.x, target.get_eye_y(), position.z),
            DEFAULT_HEAD_ROT_SPEED,
            DEFAULT_MAX_HEAD_X_ROT,
        );
    }
}

/// Vanilla `Enderman.EndermanLeaveBlockGoal`: now and then sets the carried block down.
pub(super) struct EndermanLeaveBlockGoal;

impl EndermanLeaveBlockGoal {
    pub(super) const fn new() -> Self {
        Self
    }

    fn can_place_block(
        world: &World,
        enderman: &EndermanEntity,
        pos: BlockPos,
        carried: steel_utils::BlockStateId,
    ) -> bool {
        let below = pos.below();
        let below_state = world.get_block_state(below);
        world.get_block_state(pos).is_air()
            && !below_state.is_air()
            && below_state.get_block() != &vanilla_blocks::BEDROCK
            && world.is_collision_shape_full_block_at(below, below_state)
            && BLOCK_BEHAVIORS
                .get_behavior(carried.get_block())
                .can_survive(carried, world, pos)
            && world
                .get_entities_in_aabb_matching(&unit_cube(pos), |entity| {
                    entity.id() != enderman.id()
                })
                .is_empty()
    }
}

impl Goal for EndermanLeaveBlockGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::EMPTY
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        enderman(mob).is_some_and(|enderman| enderman.carried_block().is_some())
            && mob.level().is_some_and(|world| mob_griefing(&world))
            && rand::random_range(0..reduced_tick_delay(LEAVE_BLOCK_CHANCE)) == 0
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, _entity: &SharedEntity) {
        let (Some(enderman), Some(world)) = (enderman(mob), mob.level()) else {
            return;
        };
        let position = mob.position();
        let pos = BlockPos::new(
            fast_floor(position.x - 1.0 + rand::random::<f64>() * 2.0),
            fast_floor(position.y + rand::random::<f64>() * 2.0),
            fast_floor(position.z - 1.0 + rand::random::<f64>() * 2.0),
        );
        let Some(carried) = enderman.carried_block() else {
            return;
        };
        let carried = world.update_from_neighbor_shapes(carried, pos);
        if Self::can_place_block(&world, enderman, pos, carried) {
            world.set_block(pos, carried, UpdateFlags::UPDATE_ALL);
            world.game_event(
                &vanilla_game_events::BLOCK_PLACE,
                pos,
                &GameEventContext::new(Some(enderman), Some(carried)),
            );
            enderman.set_carried_block(None);
        }
    }
}

/// Vanilla `Enderman.EndermanTakeBlockGoal`: now and then picks up a holdable block in
/// reach.
pub(super) struct EndermanTakeBlockGoal;

impl EndermanTakeBlockGoal {
    pub(super) const fn new() -> Self {
        Self
    }
}

impl Goal for EndermanTakeBlockGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::EMPTY
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        enderman(mob).is_some_and(|enderman| enderman.carried_block().is_none())
            && mob.level().is_some_and(|world| mob_griefing(&world))
            && rand::random_range(0..reduced_tick_delay(TAKE_BLOCK_CHANCE)) == 0
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, _entity: &SharedEntity) {
        let (Some(enderman), Some(world)) = (enderman(mob), mob.level()) else {
            return;
        };
        let position = mob.position();
        let xt = fast_floor(position.x - 2.0 + rand::random::<f64>() * 4.0);
        let yt = fast_floor(position.y + rand::random::<f64>() * 3.0);
        let zt = fast_floor(position.z - 2.0 + rand::random::<f64>() * 4.0);
        let pos = BlockPos::new(xt, yt, zt);
        let state = world.get_block_state(pos);
        let block_pos = mob.block_position();
        let from = DVec3::new(
            f64::from(block_pos.x()) + 0.5,
            f64::from(yt) + 0.5,
            f64::from(block_pos.z()) + 0.5,
        );
        let to = DVec3::new(
            f64::from(xt) + 0.5,
            f64::from(yt) + 0.5,
            f64::from(zt) + 0.5,
        );
        let reachable = world
            .clip(from, to, ClipBlockShape::Outline, ClipFluid::None)
            .block_pos
            == pos;
        if state.get_block().has_tag(&BlockTag::ENDERMAN_HOLDABLE) && reachable {
            let _ = world.remove_block(pos, false);
            world.game_event(
                &vanilla_game_events::BLOCK_DESTROY,
                pos,
                &GameEventContext::new(Some(enderman), Some(state)),
            );
            enderman.set_carried_block(Some(state.get_block().default_state()));
        }
    }
}

/// Vanilla `Enderman.EndermanLookForPlayerGoal`: a player who stares (or angered it)
/// becomes the target after a short delay; it then teleports away from a close stare
/// and stalks a far target by teleporting.
pub(crate) struct EndermanLookForPlayerGoal {
    inner: NearestAttackableTargetGoal,
    pending_target: Option<SharedEntity>,
    aggro_time: i32,
    teleport_time: i32,
}

impl EndermanLookForPlayerGoal {
    pub(crate) fn new() -> Self {
        Self {
            // Vanilla's super conditions only matter to the search this goal replaces.
            inner: NearestAttackableTargetGoal::new_for_players_with_interval(
                LOOK_FOR_PLAYER_INTERVAL,
                false,
                false,
                |_, _| true,
            ),
            pending_target: None,
            aggro_time: 0,
            teleport_time: 0,
        }
    }

    /// Vanilla `isAngerInducing`: staring at it, or a player it is angry at, unless riding
    /// it.
    fn is_anger_inducing(enderman: &EndermanEntity, player: &Player, world: &World) -> bool {
        (enderman.is_being_stared_by(player) || enderman.is_angry_at(player, world))
            && !enderman.has_indirect_passenger(player)
    }

    fn follow_distance(mob: &dyn PathfinderMob) -> f64 {
        mob.attributes()
            .lock()
            .get_value(vanilla_attributes::FOLLOW_RANGE)
            .unwrap_or(0.0)
    }
}

impl Goal for EndermanLookForPlayerGoal {
    fn controls(&self) -> GoalControls {
        self.inner.controls()
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        let (Some(enderman), Some(world)) = (enderman(mob), mob.level()) else {
            return false;
        };
        let conditions = TargetingConditions::for_combat().range(Self::follow_distance(mob));
        let level = world.as_ref();
        self.pending_target = level
            .nearest_player(mob.position(), Self::follow_distance(mob), |player| {
                player.as_player().is_some_and(|starer| {
                    conditions.test(level, Some(mob), player)
                        && Self::is_anger_inducing(enderman, starer, level)
                })
            })
            .map(|player| -> SharedEntity { player });
        self.pending_target.is_some()
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        self.aggro_time = reduced_tick_delay(AGGRO_DELAY);
        self.teleport_time = 0;
        if let Some(enderman) = enderman(mob) {
            enderman.set_being_stared_at();
        }
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        self.pending_target = None;
        self.inner.stop(mob);
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        let (Some(enderman), Some(world)) = (enderman(mob), mob.level()) else {
            return false;
        };
        if let Some(pending) = &self.pending_target {
            let Some(player) = pending.as_player() else {
                return false;
            };
            if !Self::is_anger_inducing(enderman, player, &world) {
                return false;
            }
            mob.look_at_turning(
                pending.as_ref(),
                LOOK_AT_STARER_MAX_ROT,
                LOOK_AT_STARER_MAX_ROT,
            );
            return true;
        }
        if let Some(target) = self.inner.target().cloned() {
            if enderman.has_indirect_passenger(target.as_ref()) {
                return false;
            }
            let continue_conditions = TargetingConditions::for_combat().ignore_line_of_sight();
            if let Some(living) = target.as_living_entity()
                && continue_conditions.test(&world, Some(mob), living)
            {
                return true;
            }
        }
        self.inner.can_continue_to_use(mob)
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, entity: &SharedEntity) {
        let Some(enderman) = enderman(mob) else {
            return;
        };
        if mob.target().is_none() {
            self.inner.set_target(None);
        }
        if let Some(pending) = self.pending_target.clone() {
            self.aggro_time -= 1;
            if self.aggro_time <= 0 {
                self.inner.set_target(Some(pending));
                self.pending_target = None;
                self.inner.start(mob);
            }
            return;
        }
        if let Some(target) = self.inner.target().cloned()
            && !mob.is_passenger()
            && let Some(player) = target.as_player()
        {
            let distance_sqr = target.position().distance_squared(mob.position());
            if enderman.is_being_stared_by(player) {
                if distance_sqr < STARED_TELEPORT_DISTANCE_SQR {
                    let _ = enderman.teleport();
                }
                self.teleport_time = 0;
            } else if distance_sqr > STALK_DISTANCE_SQR {
                let waited = self.teleport_time >= reduced_tick_delay(TELEPORT_TOWARDS_DELAY);
                self.teleport_time += 1;
                if waited && enderman.teleport_towards(target.as_ref()) {
                    self.teleport_time = 0;
                }
            }
        }
        self.inner.tick(mob, entity);
    }
}
