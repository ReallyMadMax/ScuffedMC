//! Vanilla `Bee`'s own goals: attacking, entering, finding and flying to hives,
//! pollinating and revisiting flowers, growing crops, wandering, and the hive and flower
//! checks.

use std::f64::consts::PI;
use std::sync::Arc;

use glam::DVec3;
use rustc_hash::FxHashMap;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::BlockStateProperties;
use steel_registry::vanilla_block_tags::BlockTag;
use steel_registry::vanilla_poi_type_tags::PoiTag;
use steel_registry::{
    REGISTRY, RegistryExt as _, TaggedRegistryExt as _, level_events, sound_events, vanilla_blocks,
};
use steel_utils::types::UpdateFlags;
use steel_utils::{BlockPos, BlockStateId, Downcast as _};

use super::{
    BeeEntity, COOLDOWN_BEFORE_LOCATING_NEW_FLOWER, COOLDOWN_BEFORE_LOCATING_NEW_HIVE,
    MAX_CROPS_GROWABLE, TICKS_BEFORE_GOING_TO_KNOWN_FLOWER, TOO_FAR_DISTANCE,
};
use crate::behavior::BLOCK_BEHAVIORS;
use crate::block_entity::entities::BeehiveBlockEntity;
use crate::entity::ai::goal::random_pos::{
    QUARTER_TURN_F32_RADIANS, air_and_water_random_pos, air_random_pos_towards, hover_random_pos,
};
use crate::entity::ai::goal::{
    BreedGoal, FloatGoal, FollowParentGoal, Goal, GoalControls, HurtByTargetGoal, MeleeAttackGoal,
    NearestAttackableTargetGoal, ResetUniversalAngerTargetGoal, TemptGoal, reduced_tick_delay,
};
use crate::entity::ai::path::Path;
use crate::entity::{Entity, LivingEntity, Mob, MobBase, NeutralMob, PathfinderMob, SharedEntity};
use crate::poi::OccupationStatus;
use crate::world::{LevelReader as _, World};

/// Vanilla `Bee.registerGoals` priorities and speeds.
const ATTACK_PRIORITY: i32 = 0;
const ATTACK_SPEED: f64 = 1.4_f32 as f64;
const ENTER_HIVE_PRIORITY: i32 = 1;
const BREED_PRIORITY: i32 = 2;
const TEMPT_PRIORITY: i32 = 3;
const TEMPT_SPEED: f64 = 1.25;
const VALIDATE_PRIORITY: i32 = 3;
const POLLINATE_PRIORITY: i32 = 4;
const FOLLOW_PARENT_PRIORITY: i32 = 5;
const FOLLOW_PARENT_SPEED: f64 = 1.25;
const LOCATE_HIVE_PRIORITY: i32 = 5;
const GO_TO_HIVE_PRIORITY: i32 = 5;
const GO_TO_KNOWN_FLOWER_PRIORITY: i32 = 6;
const GROW_CROP_PRIORITY: i32 = 7;
const WANDER_PRIORITY: i32 = 8;
const FLOAT_PRIORITY: i32 = 9;
const HURT_BY_PRIORITY: i32 = 1;
const BECOME_ANGRY_PRIORITY: i32 = 2;
const RESET_ANGER_PRIORITY: i32 = 3;
const DEFAULT_SPEED: f64 = 1.0;
/// Vanilla `BeeBecomeAngryTargetGoal`'s player search interval.
const ANGRY_TARGET_INTERVAL: i32 = 10;

/// Vanilla `BeeEnterHiveGoal` and `HIVE_CLOSE_ENOUGH_DISTANCE`: a bee enters within this.
const HIVE_CLOSE_ENOUGH_DISTANCE: f64 = 2.0;
/// Vanilla `BeeGoToHiveGoal.MAX_TRAVELLING_TICKS`, also the known-flower trip limit.
const MAX_TRAVELLING_TICKS: i32 = 2400;
/// Vanilla `BeeGoToHiveGoal.MAX_BLACKLISTED_TARGETS`.
const MAX_BLACKLISTED_TARGETS: usize = 3;
/// Vanilla `BeeGoToHiveGoal.TICKS_BEFORE_HIVE_DROP`: stuck this long, the bee gives up.
const TICKS_BEFORE_HIVE_DROP: i32 = 60;
/// Vanilla `PATHFIND_TO_HIVE_WHEN_CLOSER_THAN`.
const PATHFIND_TO_HIVE_WHEN_CLOSER_THAN: f64 = 16.0;
/// Vanilla `pathfindDirectlyTowards`: closer than this, the bee must reach the hive's
/// block itself; farther, a neighbour will do.
const DIRECT_PATH_CLOSE_DISTANCE: f64 = 3.0;
const DIRECT_PATH_CLOSE_REACH: i32 = 1;
const DIRECT_PATH_FAR_REACH: i32 = 2;
const DIRECT_PATH_VISITED_NODES_MULTIPLIER: f32 = 10.0;
/// Vanilla `pathfindRandomlyTowards`: each hop is this far, shorter when close...
const RANDOM_HOP_HORIZONTAL: i32 = 6;
const RANDOM_HOP_VERTICAL: i32 = 8;
const RANDOM_HOP_SHORTEN_WITHIN: i32 = 15;
/// ...steering up or down by this many blocks when the target is more than
/// [`RANDOM_HOP_STEER_THRESHOLD`] higher or lower...
const RANDOM_HOP_STEER: i32 = 4;
const RANDOM_HOP_STEER_THRESHOLD: i32 = 2;
/// ...within `(float) (Math.PI / 10)` of the target's direction.
const RANDOM_HOP_SPREAD: f64 = (PI / 10.0) as f32 as f64;
const RANDOM_HOP_VISITED_NODES_MULTIPLIER: f32 = 0.5;

/// Vanilla `BeeGrowCropGoal`: the goal skips this share of checks...
const GROW_CROP_SKIP_CHANCE: f32 = 0.3;
/// ...and grows a crop one goal tick in this many.
const GROW_CHANCE: i32 = 30;
/// Vanilla's grow-crop level event data: fifteen particles.
const GROWTH_PARTICLES: i32 = 15;
/// The bee grows crops up to this many blocks under it.
const GROW_CROP_DEPTH: i32 = 2;
const MAX_STEM_AGE: u8 = 7;
const MAX_SWEET_BERRY_AGE: u8 = 3;

/// Vanilla `BeePollinateGoal.MIN_POLLINATION_TICKS`.
const MIN_POLLINATION_TICKS: i32 = 400;
/// Vanilla `MAX_POLLINATING_TICKS`.
const MAX_POLLINATING_TICKS: i32 = 600;
/// Vanilla `ARRIVAL_THRESHOLD`.
const ARRIVAL_THRESHOLD: f64 = 0.1;
/// The bee hovers round a flower once within this of its hover spot.
const HOVER_RANGE: f64 = 1.0;
/// Vanilla `POSITION_CHANGE_CHANCE`.
const POSITION_CHANGE_CHANCE: i32 = 25;
/// Vanilla `SPEED_MODIFIER`.
const POLLINATE_SPEED: f64 = 0.35_f32 as f64;
/// Vanilla `canBeeUse` flies to a flower at `1.2F`.
const FLY_TO_FLOWER_SPEED: f64 = 1.2_f32 as f64;
/// Vanilla `HOVER_HEIGHT_WITHIN_FLOWER`.
const HOVER_HEIGHT_WITHIN_FLOWER: f64 = 0.6_f32 as f64;
/// Vanilla `HOVER_POS_OFFSET`.
const HOVER_POS_OFFSET: f32 = 0.333_333_34;
/// Vanilla `FLOWER_SEARCH_RADIUS`.
const FLOWER_SEARCH_RADIUS: i32 = 5;
/// Vanilla `findNearbyFlower` skips a flower it could not reach for this many ticks.
const UNREACHABLE_FLOWER_TICKS: i64 = 600;
/// Vanilla `canBeeContinueToUse`: past the minimum, a bee carries on this often.
const KEEP_POLLINATING_CHANCE: f32 = 0.2;
/// Vanilla's pollinate sound plays this often, at least this many ticks apart.
const POLLINATE_SOUND_CHANCE: f32 = 0.05;
const POLLINATE_SOUND_INTERVAL: i32 = 60;
const SOUND_VOLUME: f32 = 1.0;
const SOUND_PITCH: f32 = 1.0;

/// Vanilla `BeeWanderGoal` starts once in this many idle checks...
const WANDER_CHANCE: i32 = 10;
/// ...with hops this far, this far up or down, within `(float) (Math.PI / 2)`...
const WANDER_HORIZONTAL: i32 = 8;
const WANDER_HOVER_VERTICAL: i32 = 7;
const WANDER_HOVER_MAX_HEIGHT: i32 = 3;
const WANDER_HOVER_MIN_HEIGHT: i32 = 1;
const WANDER_AIR_VERTICAL: i32 = 4;
const WANDER_AIR_FLYING_HEIGHT: i32 = -2;
/// ...heading home when farther than this from the hive.
const DEFAULT_WANDER_DISTANCE_REDUCTION: f64 = 16.0;
const RESTRICTED_WANDER_DISTANCE_REDUCTION: f64 = 24.0;
const WANDER_REACH: i32 = 1;

/// Vanilla `ValidateFlowerGoal` and `ValidateHiveGoal` look again every 20 to 40 ticks.
const MIN_VALIDATE_COOLDOWN: i64 = 20;
const MAX_VALIDATE_COOLDOWN: i64 = 40;
/// Vanilla `findNearbyHivesWithSpace`'s search radius.
const HIVE_SEARCH_DISTANCE: i32 = 20;

fn bee(mob: &dyn PathfinderMob) -> Option<&BeeEntity> {
    mob.downcast_ref::<BeeEntity>()
}

/// Vanilla `Bee.registerGoals`.
pub(super) fn register_goals(mob_base: &MobBase) {
    {
        let mut goal_selector = mob_base.goal_selector().lock();
        goal_selector.add_goal(
            ATTACK_PRIORITY,
            BeeAttackGoal {
                inner: MeleeAttackGoal::new(ATTACK_SPEED, true),
            },
        );
        goal_selector.add_goal(ENTER_HIVE_PRIORITY, BeeEnterHiveGoal);
        goal_selector.add_goal(BREED_PRIORITY, BreedGoal::new(DEFAULT_SPEED));
        goal_selector.add_goal(
            TEMPT_PRIORITY,
            TemptGoal::new(TEMPT_SPEED, BeeEntity::is_bee_food, false),
        );
        goal_selector.add_goal(VALIDATE_PRIORITY, ValidateHiveGoal::new());
        goal_selector.add_goal(VALIDATE_PRIORITY, ValidateFlowerGoal::new());
        goal_selector.add_goal(POLLINATE_PRIORITY, BeePollinateGoal::new());
        goal_selector.add_goal(
            FOLLOW_PARENT_PRIORITY,
            FollowParentGoal::new(FOLLOW_PARENT_SPEED),
        );
        goal_selector.add_goal(LOCATE_HIVE_PRIORITY, BeeLocateHiveGoal);
        goal_selector.add_goal(GO_TO_HIVE_PRIORITY, BeeGoToHiveGoal::new());
        goal_selector.add_goal(GO_TO_KNOWN_FLOWER_PRIORITY, BeeGoToKnownFlowerGoal::new());
        goal_selector.add_goal(GROW_CROP_PRIORITY, BeeGrowCropGoal);
        goal_selector.add_goal(WANDER_PRIORITY, BeeWanderGoal);
        goal_selector.add_goal(FLOAT_PRIORITY, FloatGoal::new(mob_base));
    }
    let mut target_selector = mob_base.target_selector().lock();
    target_selector.add_goal(
        HURT_BY_PRIORITY,
        BeeHurtByOtherGoal {
            inner: HurtByTargetGoal::new()
                .set_alert_others([])
                .with_alert_other(BeeHurtByOtherGoal::alert_other),
        },
    );
    target_selector.add_goal(
        BECOME_ANGRY_PRIORITY,
        BeeBecomeAngryTargetGoal {
            inner: NearestAttackableTargetGoal::new_for_players_with_targeter_selector(
                ANGRY_TARGET_INTERVAL,
                true,
                false,
                |target, world, bee| {
                    bee.and_then(Entity::as_neutral_mob)
                        .is_some_and(|bee| bee.is_angry_at(target, world))
                },
            ),
        },
    );
    target_selector.add_goal(
        RESET_ANGER_PRIORITY,
        ResetUniversalAngerTargetGoal::new(true),
    );
}

impl BeeEntity {
    /// Vanilla `pathfindRandomlyTowards`: a hop of up to a few blocks towards `target`.
    fn pathfind_randomly_towards(&self, target: BlockPos) {
        let target_vec = target.get_bottom_center();
        let bee_pos = self.block_position();
        let y_delta = target_vec.y as i32 - bee_pos.y();
        let y_adjust = if y_delta > RANDOM_HOP_STEER_THRESHOLD {
            RANDOM_HOP_STEER
        } else if y_delta < -RANDOM_HOP_STEER_THRESHOLD {
            -RANDOM_HOP_STEER
        } else {
            0
        };
        let distance = manhattan_distance(bee_pos, target);
        let (xz_dist, y_dist) = if distance < RANDOM_HOP_SHORTEN_WITHIN {
            (distance / 2, distance / 2)
        } else {
            (RANDOM_HOP_HORIZONTAL, RANDOM_HOP_VERTICAL)
        };
        let Some(next_pos) = air_random_pos_towards(
            self,
            xz_dist,
            y_dist,
            y_adjust,
            target_vec,
            RANDOM_HOP_SPREAD,
        ) else {
            return;
        };
        self.mob_base
            .navigation()
            .lock()
            .set_max_visited_nodes_multiplier(RANDOM_HOP_VISITED_NODES_MULTIPLIER);
        self.move_to_pos(next_pos, DEFAULT_SPEED);
    }

    fn navigation_in_progress(&self) -> bool {
        !self.mob_base.navigation().lock().is_done()
    }

    fn stop_navigation(&self) {
        let mut navigation = self.mob_base.navigation().lock();
        navigation.stop();
        navigation.reset_max_visited_nodes_multiplier();
    }

    fn is_hive_blacklisted(&self, pos: BlockPos) -> bool {
        self.state.lock().blacklisted_hives.contains(&pos)
    }

    /// Vanilla `BeeGoToHiveGoal.dropAndBlacklistHive`.
    fn drop_and_blacklist_hive(&self) {
        if let Some(hive_pos) = self.hive_pos() {
            let mut state = self.state.lock();
            state.blacklisted_hives.push(hive_pos);
            while state.blacklisted_hives.len() > MAX_BLACKLISTED_TARGETS {
                state.blacklisted_hives.remove(0);
            }
        }
        self.drop_hive();
    }
}

/// Vanilla `Vec3i.distManhattan`.
const fn manhattan_distance(a: BlockPos, b: BlockPos) -> i32 {
    (a.x() - b.x()).abs() + (a.y() - b.y()).abs() + (a.z() - b.z()).abs()
}

/// Vanilla `BeeAttackGoal`: an angry bee that still has its stinger goes for its target.
struct BeeAttackGoal {
    inner: MeleeAttackGoal,
}

impl BeeAttackGoal {
    fn bee_can_attack(mob: &dyn PathfinderMob) -> bool {
        bee(mob).is_some_and(|bee| bee.is_angry() && !bee.has_stung())
    }
}

impl Goal for BeeAttackGoal {
    fn controls(&self) -> GoalControls {
        self.inner.controls()
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.inner.can_use(mob) && Self::bee_can_attack(mob)
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.inner.can_continue_to_use(mob) && Self::bee_can_attack(mob)
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        self.inner.start(mob);
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        self.inner.stop(mob);
    }

    fn requires_update_every_tick(&self) -> bool {
        self.inner.requires_update_every_tick()
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, entity: &SharedEntity) {
        self.inner.tick(mob, entity);
    }
}

/// Vanilla `BeeBecomeAngryTargetGoal`: an angry bee with its stinger targets the player it
/// is angry at.
struct BeeBecomeAngryTargetGoal {
    inner: NearestAttackableTargetGoal,
}

impl BeeBecomeAngryTargetGoal {
    fn bee_can_target(mob: &dyn PathfinderMob) -> bool {
        bee(mob).is_some_and(|bee| bee.is_angry() && !bee.has_stung())
    }
}

impl Goal for BeeBecomeAngryTargetGoal {
    fn controls(&self) -> GoalControls {
        self.inner.controls()
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        Self::bee_can_target(mob) && self.inner.can_use(mob)
    }

    /// Vanilla also clears `targetMob` when it gives up; stopping clears it anyway.
    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        Self::bee_can_target(mob) && mob.target().is_some() && self.inner.can_continue_to_use(mob)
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

/// Vanilla `BeeHurtByOtherGoal`: a hurt bee turns on its attacker, and so do the bees
/// around it while it can see the attacker.
struct BeeHurtByOtherGoal {
    inner: HurtByTargetGoal,
}

impl BeeHurtByOtherGoal {
    /// Vanilla `alertOther`: only bees join in, and only while the hurt bee can see the
    /// attacker.
    fn alert_other(mob: &dyn PathfinderMob, other: &dyn Mob, hurt_by_mob: &SharedEntity) {
        if other.is::<BeeEntity>() && mob.has_line_of_sight(hurt_by_mob.as_ref()) {
            let _ = other.set_target(Some(hurt_by_mob));
        }
    }
}

impl Goal for BeeHurtByOtherGoal {
    fn controls(&self) -> GoalControls {
        self.inner.controls()
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.inner.can_use(mob)
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        bee(mob).is_some_and(BeeEntity::is_angry) && self.inner.can_continue_to_use(mob)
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

/// Vanilla `BeeEnterHiveGoal`: a bee that wants to go in and is at its hive goes in.
struct BeeEnterHiveGoal;

impl BeeEnterHiveGoal {
    /// Forgets a full hive the bee reached, even when it is angry, as vanilla does.
    fn can_bee_use(bee: &BeeEntity) -> bool {
        let Some(hive_pos) = bee.hive_pos() else {
            return false;
        };
        if !bee.wants_to_enter_hive()
            || !hive_pos.closer_to_center_than(bee.position(), HIVE_CLOSE_ENOUGH_DISTANCE)
        {
            return false;
        }
        match bee.with_beehive(BeehiveBlockEntity::is_full) {
            Some(false) => true,
            Some(true) => {
                bee.clear_hive_pos();
                false
            }
            None => false,
        }
    }
}

impl Goal for BeeEnterHiveGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::EMPTY
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        bee(mob).is_some_and(|bee| Self::can_bee_use(bee) && !bee.is_angry())
    }

    fn can_continue_to_use(&mut self, _mob: &dyn PathfinderMob) -> bool {
        false
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        if let Some(bee) = bee(mob) {
            bee.with_beehive(|hive| hive.add_occupant(bee));
        }
    }
}

/// Vanilla `BeeGoToHiveGoal`: a bee that wants to go in flies to its hive, giving up on
/// hives it cannot reach.
pub(super) struct BeeGoToHiveGoal {
    travelling_ticks: i32,
    last_path: Option<Path>,
    ticks_stuck: i32,
}

impl BeeGoToHiveGoal {
    pub(super) const fn new() -> Self {
        Self {
            travelling_ticks: 0,
            last_path: None,
            ticks_stuck: 0,
        }
    }

    fn can_bee_use(bee: &BeeEntity) -> bool {
        let Some(hive_pos) = bee.hive_pos() else {
            return false;
        };
        !bee.is_too_far_away(hive_pos)
            && !bee.has_home()
            && bee.wants_to_enter_hive()
            && !Self::has_reached_target(bee, hive_pos)
            && bee.level().is_some_and(|world| {
                world
                    .get_block_state(hive_pos)
                    .get_block()
                    .has_tag(&BlockTag::BEEHIVES)
            })
    }

    fn has_reached_target(bee: &BeeEntity, target: BlockPos) -> bool {
        if bee.closer_than(target, HIVE_CLOSE_ENOUGH_DISTANCE) {
            return true;
        }
        bee.mob_base
            .navigation()
            .lock()
            .path()
            .is_some_and(|path| path.target() == target && path.can_reach() && path.is_done())
    }

    /// Vanilla `pathfindDirectlyTowards`: whether the path reaches all the way.
    fn pathfind_directly_towards(bee: &BeeEntity, target: BlockPos) -> bool {
        let reach = if bee.closer_than(target, DIRECT_PATH_CLOSE_DISTANCE) {
            DIRECT_PATH_CLOSE_REACH
        } else {
            DIRECT_PATH_FAR_REACH
        };
        bee.mob_base
            .navigation()
            .lock()
            .set_max_visited_nodes_multiplier(DIRECT_PATH_VISITED_NODES_MULTIPLIER);
        let target_vec = DVec3::new(
            f64::from(target.x()),
            f64::from(target.y()),
            f64::from(target.z()),
        );
        bee.move_to_pos_with_reach(target_vec, reach, DEFAULT_SPEED);
        bee.mob_base
            .navigation()
            .lock()
            .path()
            .is_some_and(Path::can_reach)
    }
}

impl Goal for BeeGoToHiveGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::MOVE
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        bee(mob).is_some_and(|bee| Self::can_bee_use(bee) && !bee.is_angry())
    }

    fn start(&mut self, _mob: &dyn PathfinderMob) {
        self.travelling_ticks = 0;
        self.ticks_stuck = 0;
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        self.travelling_ticks = 0;
        self.ticks_stuck = 0;
        if let Some(bee) = bee(mob) {
            bee.stop_navigation();
        }
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, _entity: &SharedEntity) {
        let Some(bee) = bee(mob) else {
            return;
        };
        let Some(hive_pos) = bee.hive_pos() else {
            return;
        };
        self.travelling_ticks += 1;
        if self.travelling_ticks > reduced_tick_delay(MAX_TRAVELLING_TICKS) {
            bee.drop_and_blacklist_hive();
            return;
        }
        if bee.navigation_in_progress() {
            return;
        }
        if !bee.closer_than(hive_pos, PATHFIND_TO_HIVE_WHEN_CLOSER_THAN) {
            if bee.is_too_far_away(hive_pos) {
                bee.drop_hive();
            } else {
                bee.pathfind_randomly_towards(hive_pos);
            }
            return;
        }
        if !Self::pathfind_directly_towards(bee, hive_pos) {
            bee.drop_and_blacklist_hive();
            return;
        }
        let current_path = bee.mob_base.navigation().lock().path().cloned();
        let stuck = self
            .last_path
            .as_ref()
            .zip(current_path.as_ref())
            .is_some_and(|(last, current)| current.same_as(last));
        if stuck {
            self.ticks_stuck += 1;
            if self.ticks_stuck > TICKS_BEFORE_HIVE_DROP {
                bee.drop_hive();
                self.ticks_stuck = 0;
            }
        } else {
            self.last_path = current_path;
        }
    }
}

/// Vanilla `BeeGoToKnownFlowerGoal`: a bee long out of nectar flies back to a flower it
/// remembers.
struct BeeGoToKnownFlowerGoal {
    travelling_ticks: i32,
}

impl BeeGoToKnownFlowerGoal {
    const fn new() -> Self {
        Self {
            travelling_ticks: 0,
        }
    }

    fn can_bee_use(bee: &BeeEntity) -> bool {
        bee.saved_flower_pos().is_some_and(|flower_pos| {
            !bee.has_home()
                && bee.ticks_without_nectar_since_exiting_hive()
                    > TICKS_BEFORE_GOING_TO_KNOWN_FLOWER
                && !bee.closer_than(flower_pos, HIVE_CLOSE_ENOUGH_DISTANCE)
        })
    }
}

impl Goal for BeeGoToKnownFlowerGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::MOVE
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        bee(mob).is_some_and(|bee| Self::can_bee_use(bee) && !bee.is_angry())
    }

    fn start(&mut self, _mob: &dyn PathfinderMob) {
        self.travelling_ticks = 0;
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        self.travelling_ticks = 0;
        if let Some(bee) = bee(mob) {
            bee.stop_navigation();
        }
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, _entity: &SharedEntity) {
        let Some(bee) = bee(mob) else {
            return;
        };
        let Some(flower_pos) = bee.saved_flower_pos() else {
            return;
        };
        self.travelling_ticks += 1;
        if self.travelling_ticks > reduced_tick_delay(MAX_TRAVELLING_TICKS) {
            bee.drop_flower();
        } else if !bee.navigation_in_progress() {
            if bee.is_too_far_away(flower_pos) {
                bee.drop_flower();
            } else {
                bee.pathfind_randomly_towards(flower_pos);
            }
        }
    }
}

/// Vanilla `BeeGrowCropGoal`: a bee carrying pollen home grows the crops it flies over.
struct BeeGrowCropGoal;

impl BeeGrowCropGoal {
    fn can_bee_use(bee: &BeeEntity) -> bool {
        if bee.crops_grown_since_pollination() >= MAX_CROPS_GROWABLE {
            return false;
        }
        if rand::random::<f32>() < GROW_CROP_SKIP_CHANCE {
            return false;
        }
        bee.has_nectar() && bee.is_hive_valid()
    }

    /// The state a bee grows `state` into, if it grows it.
    fn grown_state(world: &Arc<World>, pos: BlockPos, state: BlockStateId) -> Option<BlockStateId> {
        let block = state.get_block();
        let behavior = BLOCK_BEHAVIORS.get_behavior(block);
        if let Some(crop) = behavior.as_crop_block() {
            return (!crop.is_max_age(state))
                .then(|| crop.get_state_for_age(crop.get_age(state) + 1));
        }
        if behavior.as_stem_block().is_some() {
            let age = state.get_value(&BlockStateProperties::AGE_7);
            return (age < MAX_STEM_AGE)
                .then(|| state.set_value(&BlockStateProperties::AGE_7, age + 1));
        }
        if block == &vanilla_blocks::SWEET_BERRY_BUSH {
            let age = state.get_value(&BlockStateProperties::AGE_3);
            return (age < MAX_SWEET_BERRY_AGE)
                .then(|| state.set_value(&BlockStateProperties::AGE_3, age + 1));
        }
        if block == &vanilla_blocks::CAVE_VINES || block == &vanilla_blocks::CAVE_VINES_PLANT {
            let bonemealable = behavior.as_bonemealable()?;
            if !bonemealable.is_valid_bonemeal_target(state, world.as_ref(), pos) {
                return None;
            }
            bonemealable.perform_bonemeal(state, world, &mut rand::rng(), pos);
            return Some(world.get_block_state(pos));
        }
        None
    }
}

impl Goal for BeeGrowCropGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::EMPTY
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        bee(mob).is_some_and(|bee| Self::can_bee_use(bee) && !bee.is_angry())
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, _entity: &SharedEntity) {
        let Some(bee) = bee(mob) else {
            return;
        };
        if rand::random_range(0..reduced_tick_delay(GROW_CHANCE)) != 0 {
            return;
        }
        let Some(world) = bee.level() else {
            return;
        };
        for depth in 1..=GROW_CROP_DEPTH {
            let below_pos = bee.block_position().below_n(depth);
            let below_state = world.get_block_state(below_pos);
            if !below_state.get_block().has_tag(&BlockTag::BEE_GROWABLES) {
                continue;
            }
            if let Some(grow_state) = Self::grown_state(&world, below_pos, below_state) {
                world.level_event(
                    level_events::PARTICLES_BEE_GROWTH,
                    below_pos,
                    GROWTH_PARTICLES,
                    None,
                );
                world.set_block(below_pos, grow_state, UpdateFlags::UPDATE_ALL);
                bee.increment_crops_grown_since_pollination();
            }
        }
    }
}

/// Vanilla `BeeLocateHiveGoal`: a homeless bee that wants to go in looks for the nearest
/// hive with room.
struct BeeLocateHiveGoal;

impl BeeLocateHiveGoal {
    fn find_nearby_hives_with_space(bee: &BeeEntity, world: &World) -> Vec<BlockPos> {
        let bee_pos = bee.block_position();
        let mut hives = world
            .poi_storage
            .lock()
            .get_in_range(
                &|poi_type| {
                    REGISTRY.poi_types.by_id(poi_type).is_some_and(|poi_type| {
                        REGISTRY.poi_types.is_in_tag(poi_type, &PoiTag::BEE_HOME)
                    })
                },
                bee_pos,
                HIVE_SEARCH_DISTANCE,
                OccupationStatus::Any,
            )
            .into_iter()
            .map(|(pos, _)| pos)
            .collect::<Vec<_>>();
        // The POI lock is released before the hives' block entities are read.
        hives.retain(|&pos| BeeEntity::does_hive_have_space(world, pos));
        hives.sort_by_key(|pos| distance_sqr(*pos, bee_pos));
        hives
    }
}

fn distance_sqr(a: BlockPos, b: BlockPos) -> i64 {
    let delta = a.0 - b.0;
    i64::from(delta.x).pow(2) + i64::from(delta.y).pow(2) + i64::from(delta.z).pow(2)
}

impl Goal for BeeLocateHiveGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::EMPTY
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        bee(mob).is_some_and(|bee| {
            bee.state.lock().remaining_cooldown_before_locating_new_hive == 0
                && !bee.has_hive()
                && bee.wants_to_enter_hive()
                && !bee.is_angry()
        })
    }

    fn can_continue_to_use(&mut self, _mob: &dyn PathfinderMob) -> bool {
        false
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        let Some(bee) = bee(mob) else {
            return;
        };
        bee.state.lock().remaining_cooldown_before_locating_new_hive =
            COOLDOWN_BEFORE_LOCATING_NEW_HIVE;
        let Some(world) = bee.level() else {
            return;
        };
        let hives = Self::find_nearby_hives_with_space(bee, &world);
        let Some(&nearest) = hives.first() else {
            return;
        };
        if let Some(&hive) = hives.iter().find(|&&pos| !bee.is_hive_blacklisted(pos)) {
            bee.set_hive_pos(hive);
            return;
        }
        bee.state.lock().blacklisted_hives.clear();
        bee.set_hive_pos(nearest);
    }
}

/// Vanilla `BeePollinateGoal`: a bee without nectar finds a flower close by, hovers round
/// it, and comes away with nectar once it stayed long enough.
struct BeePollinateGoal {
    successful_pollinating_ticks: i32,
    last_sound_played_tick: i32,
    hover_pos: Option<DVec3>,
    pollinating_ticks: i32,
    /// Flowers found unreachable, and until which game tick they are skipped.
    unreachable_flower_cache: FxHashMap<BlockPos, i64>,
}

impl BeePollinateGoal {
    fn new() -> Self {
        Self {
            successful_pollinating_ticks: 0,
            last_sound_played_tick: 0,
            hover_pos: None,
            pollinating_ticks: 0,
            unreachable_flower_cache: FxHashMap::default(),
        }
    }

    const fn has_pollinated_long_enough(&self) -> bool {
        self.successful_pollinating_ticks > MIN_POLLINATION_TICKS
    }

    fn can_bee_use(&mut self, bee: &BeeEntity) -> bool {
        if bee
            .state
            .lock()
            .remaining_cooldown_before_locating_new_flower
            > 0
            || bee.has_nectar()
            || bee.level().is_none_or(|world| world.is_raining())
        {
            return false;
        }
        let Some(flower_pos) = self.find_nearby_flower(bee) else {
            bee.state
                .lock()
                .remaining_cooldown_before_locating_new_flower = BeeEntity::flower_retry_cooldown();
            return false;
        };
        bee.set_saved_flower_pos(flower_pos);
        bee.move_to_pos(flower_pos.get_center(), FLY_TO_FLOWER_SPEED);
        true
    }

    fn can_bee_continue_to_use(&self, bee: &BeeEntity) -> bool {
        if !bee.is_pollinating()
            || !bee.has_saved_flower_pos()
            || bee.level().is_none_or(|world| world.is_raining())
        {
            return false;
        }
        !self.has_pollinated_long_enough() || rand::random::<f32>() < KEEP_POLLINATING_CHANCE
    }

    /// Vanilla `findNearbyFlower`: the first reachable flower around, skipping those
    /// found unreachable lately.
    fn find_nearby_flower(&mut self, bee: &BeeEntity) -> Option<BlockPos> {
        let world = bee.level()?;
        let game_time = world.game_time();
        let mut temp_cache = FxHashMap::default();
        let result = bee
            .block_position()
            .within_manhattan(
                FLOWER_SEARCH_RADIUS,
                FLOWER_SEARCH_RADIUS,
                FLOWER_SEARCH_RADIUS,
            )
            .filter(|&pos| BeeEntity::attracts_bees(world.get_block_state(pos)))
            .find(|&pos| {
                let unreachable_until = self
                    .unreachable_flower_cache
                    .get(&pos)
                    .copied()
                    .unwrap_or(i64::MIN);
                if game_time < unreachable_until {
                    temp_cache.insert(pos, unreachable_until);
                    return false;
                }
                if bee
                    .create_path_to(pos, 1)
                    .is_some_and(|path| path.can_reach())
                {
                    return true;
                }
                temp_cache.insert(pos, game_time + UNREACHABLE_FLOWER_TICKS);
                false
            });
        self.unreachable_flower_cache = temp_cache;
        result
    }

    fn hover_offset() -> f64 {
        f64::from((rand::random::<f32>() * 2.0 - 1.0) * HOVER_POS_OFFSET)
    }

    fn set_wanted_pos(&self, bee: &BeeEntity) {
        if let Some(hover_pos) = self.hover_pos {
            bee.set_wanted_position(hover_pos, POLLINATE_SPEED);
        }
    }
}

impl Goal for BeePollinateGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::MOVE
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        bee(mob).is_some_and(|bee| self.can_bee_use(bee) && !bee.is_angry())
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        bee(mob).is_some_and(|bee| self.can_bee_continue_to_use(bee) && !bee.is_angry())
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        self.successful_pollinating_ticks = 0;
        self.pollinating_ticks = 0;
        self.last_sound_played_tick = 0;
        if let Some(bee) = bee(mob) {
            bee.set_pollinating(true);
            bee.reset_ticks_without_nectar_since_exiting_hive();
        }
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        let Some(bee) = bee(mob) else {
            return;
        };
        if self.has_pollinated_long_enough() {
            bee.set_has_nectar(true);
        }
        bee.set_pollinating(false);
        bee.mob_base.navigation().lock().stop();
        bee.state
            .lock()
            .remaining_cooldown_before_locating_new_flower = COOLDOWN_BEFORE_LOCATING_NEW_FLOWER;
    }

    fn requires_update_every_tick(&self) -> bool {
        true
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, _entity: &SharedEntity) {
        let Some(bee) = bee(mob) else {
            return;
        };
        let Some(saved_flower_pos) = bee.saved_flower_pos() else {
            return;
        };
        self.pollinating_ticks += 1;
        if self.pollinating_ticks > MAX_POLLINATING_TICKS {
            bee.drop_flower();
            bee.set_pollinating(false);
            bee.state
                .lock()
                .remaining_cooldown_before_locating_new_flower =
                COOLDOWN_BEFORE_LOCATING_NEW_FLOWER;
            return;
        }

        let flower_pos =
            saved_flower_pos.get_bottom_center() + DVec3::new(0.0, HOVER_HEIGHT_WITHIN_FLOWER, 0.0);
        if flower_pos.distance(bee.position()) > HOVER_RANGE {
            self.hover_pos = Some(flower_pos);
            self.set_wanted_pos(bee);
            return;
        }
        let hover_pos = *self.hover_pos.get_or_insert(flower_pos);
        let arrived_at_hover_pos = bee.position().distance(hover_pos) <= ARRIVAL_THRESHOLD;
        if !arrived_at_hover_pos && self.pollinating_ticks > MAX_POLLINATING_TICKS {
            bee.drop_flower();
            return;
        }
        let mut should_set_wanted_pos = true;
        if arrived_at_hover_pos {
            if rand::random_range(0..POSITION_CHANGE_CHANCE) == 0 {
                self.hover_pos = Some(DVec3::new(
                    flower_pos.x + Self::hover_offset(),
                    flower_pos.y,
                    flower_pos.z + Self::hover_offset(),
                ));
                bee.mob_base.navigation().lock().stop();
            } else {
                should_set_wanted_pos = false;
            }
            let (y_max, x_max) = (bee.head_rot_speed(), bee.max_head_x_rot());
            bee.mob_base
                .controls()
                .lock()
                .look_control
                .set_look_at(flower_pos, y_max, x_max);
        }
        if should_set_wanted_pos {
            self.set_wanted_pos(bee);
        }
        self.successful_pollinating_ticks += 1;
        if rand::random::<f32>() < POLLINATE_SOUND_CHANCE
            && self.successful_pollinating_ticks
                > self.last_sound_played_tick + POLLINATE_SOUND_INTERVAL
        {
            self.last_sound_played_tick = self.successful_pollinating_ticks;
            bee.play_sound(
                &sound_events::ENTITY_BEE_POLLINATE,
                SOUND_VOLUME,
                SOUND_PITCH,
            );
        }
    }
}

/// Vanilla `BeeWanderGoal`: an idle bee drifts about, back towards its hive when it
/// strayed far. Unlike the other bee goals, it runs while angry too.
struct BeeWanderGoal;

impl BeeWanderGoal {
    fn find_pos(bee: &BeeEntity) -> Option<DVec3> {
        let wander_direction = match bee.hive_pos() {
            Some(hive_pos)
                if bee.is_hive_valid()
                    && !bee.closer_than(hive_pos, Self::wander_threshold(bee)) =>
            {
                (hive_pos.get_center() - bee.position()).normalize_or_zero()
            }
            _ => bee.old_view_vector(),
        };
        hover_random_pos(
            bee,
            WANDER_HORIZONTAL,
            WANDER_HOVER_VERTICAL,
            wander_direction.x,
            wander_direction.z,
            QUARTER_TURN_F32_RADIANS,
            WANDER_HOVER_MAX_HEIGHT,
            WANDER_HOVER_MIN_HEIGHT,
        )
        .or_else(|| {
            air_and_water_random_pos(
                bee,
                WANDER_HORIZONTAL,
                WANDER_AIR_VERTICAL,
                WANDER_AIR_FLYING_HEIGHT,
                wander_direction.x,
                wander_direction.z,
                QUARTER_TURN_F32_RADIANS,
            )
        })
    }

    fn wander_threshold(bee: &BeeEntity) -> f64 {
        let distance_reduction = if !bee.has_hive() && !bee.has_saved_flower_pos() {
            DEFAULT_WANDER_DISTANCE_REDUCTION
        } else {
            RESTRICTED_WANDER_DISTANCE_REDUCTION
        };
        TOO_FAR_DISTANCE - distance_reduction
    }
}

impl Goal for BeeWanderGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::MOVE
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        mob.mob_base().navigation().lock().is_done() && rand::random_range(0..WANDER_CHANCE) == 0
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        !mob.mob_base().navigation().lock().is_done()
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        let Some(bee) = bee(mob) else {
            return;
        };
        let Some(target) = Self::find_pos(bee) else {
            return;
        };
        let path = bee.create_path_to(
            BlockPos::containing(target.x, target.y, target.z),
            WANDER_REACH,
        );
        bee.move_to_path(path, DEFAULT_SPEED);
    }
}

/// Vanilla `ValidateFlowerGoal`: every so often, a bee forgets a flower that is gone.
struct ValidateFlowerGoal {
    validate_flower_cooldown: i64,
    last_validate_tick: i64,
}

impl ValidateFlowerGoal {
    fn new() -> Self {
        Self {
            validate_flower_cooldown: rand::random_range(
                MIN_VALIDATE_COOLDOWN..=MAX_VALIDATE_COOLDOWN,
            ),
            last_validate_tick: -1,
        }
    }
}

impl Goal for ValidateFlowerGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::EMPTY
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        bee(mob).is_some_and(|bee| {
            !bee.is_angry()
                && bee.level().is_some_and(|world| {
                    world.game_time() > self.last_validate_tick + self.validate_flower_cooldown
                })
        })
    }

    fn can_continue_to_use(&mut self, _mob: &dyn PathfinderMob) -> bool {
        false
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        let Some(bee) = bee(mob) else {
            return;
        };
        let Some(world) = bee.level() else {
            return;
        };
        if let Some(flower_pos) = bee.saved_flower_pos()
            && world.has_chunk_at(flower_pos)
            && !BeeEntity::attracts_bees(world.get_block_state(flower_pos))
        {
            bee.drop_flower();
        }
        self.last_validate_tick = world.game_time();
    }
}

/// Vanilla `ValidateHiveGoal`: every so often, a bee forgets a hive that is gone.
struct ValidateHiveGoal {
    validate_hive_cooldown: i64,
    last_validate_tick: i64,
}

impl ValidateHiveGoal {
    fn new() -> Self {
        Self {
            validate_hive_cooldown: rand::random_range(
                MIN_VALIDATE_COOLDOWN..=MAX_VALIDATE_COOLDOWN,
            ),
            last_validate_tick: -1,
        }
    }
}

impl Goal for ValidateHiveGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::EMPTY
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        bee(mob).is_some_and(|bee| {
            !bee.is_angry()
                && bee.level().is_some_and(|world| {
                    world.game_time() > self.last_validate_tick + self.validate_hive_cooldown
                })
        })
    }

    fn can_continue_to_use(&mut self, _mob: &dyn PathfinderMob) -> bool {
        false
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        let Some(bee) = bee(mob) else {
            return;
        };
        let Some(world) = bee.level() else {
            return;
        };
        if let Some(hive_pos) = bee.hive_pos()
            && world.has_chunk_at(hive_pos)
            && !bee.is_hive_valid()
        {
            bee.drop_hive();
        }
        self.last_validate_tick = world.game_time();
    }
}
