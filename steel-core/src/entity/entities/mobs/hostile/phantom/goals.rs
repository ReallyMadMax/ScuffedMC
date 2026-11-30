//! The phantom's goals: it circles an anchor high over its prey, swoops to bite, and
//! flees cats.

use std::f32::consts::PI;
use std::sync::Arc;

use glam::DVec3;
use steel_math::trig;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::{level_events, sound_events, vanilla_entities};
use steel_utils::types::GameType;
use steel_utils::{BlockPos, Downcast as _};

use super::{AttackPhase, PhantomEntity};
use crate::chunk::heightmap::HeightmapType;
use crate::entity::ai::goal::{Goal, GoalControls, reduced_tick_delay};
use crate::entity::ai::targeting::TargetingConditions;
use crate::entity::entities::CatEntity;
use crate::entity::{Entity, LivingEntity, Mob, PathfinderMob, SharedEntity};

/// Vanilla `touchingTarget`: within this (squared) of the move target.
const TOUCHING_DISTANCE_SQR: f64 = 4.0;
const CAT_SEARCH_TICK_DELAY: i32 = 20;
const CAT_SEARCH_RADIUS: f64 = 16.0;
/// The attacker scans for players this often (before tick reduction), in this box.
const FIRST_SCAN_DELAY: i32 = 20;
const SCAN_DELAY: i32 = 60;
const SCAN_RANGE: f64 = 64.0;
const SCAN_HORIZONTAL: f64 = 16.0;
const SCAN_VERTICAL: f64 = 64.0;
const BITE_REACH: f64 = 0.2_f32 as f64;

fn phantom(mob: &dyn PathfinderMob) -> Option<&PhantomEntity> {
    mob.downcast_ref::<PhantomEntity>()
}

/// Vanilla `canAttack(level, target, TargetingConditions.DEFAULT)`.
fn can_attack(mob: &dyn PathfinderMob, target: &SharedEntity) -> bool {
    let (Some(world), Some(target)) = (mob.level(), target.as_living_entity()) else {
        return false;
    };
    TargetingConditions::for_combat().test(&world, Some(mob), target)
}

/// Vanilla `Phantom.PhantomAttackStrategyGoal`: switches between circling and swooping
/// while it has a target.
pub(super) struct PhantomAttackStrategyGoal {
    next_sweep_tick: i32,
}

impl PhantomAttackStrategyGoal {
    pub(super) const fn new() -> Self {
        Self { next_sweep_tick: 0 }
    }

    /// Vanilla `setAnchorAboveTarget`: 20 to 39 blocks over the target, at least above sea
    /// level.
    fn set_anchor_above_target(phantom: &PhantomEntity) {
        let (Some(_), Some(target), Some(world)) = (
            phantom.anchor_point(),
            Mob::target(phantom),
            phantom.level(),
        ) else {
            return;
        };
        let mut anchor = target
            .block_position()
            .above_n(20 + rand::random_range(0..20));
        if anchor.y() < world.sea_level {
            anchor = BlockPos::new(anchor.x(), world.sea_level + 1, anchor.z());
        }
        phantom.set_anchor_point(Some(anchor));
    }
}

impl Goal for PhantomAttackStrategyGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::EMPTY
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        mob.target().is_some_and(|target| can_attack(mob, &target))
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        let Some(phantom) = phantom(mob) else {
            return;
        };
        self.next_sweep_tick = reduced_tick_delay(10);
        phantom.set_attack_phase(AttackPhase::Circle);
        Self::set_anchor_above_target(phantom);
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        let (Some(phantom), Some(world)) = (phantom(mob), mob.level()) else {
            return;
        };
        if let Some(anchor) = phantom.anchor_point() {
            let top = world.heightmap_pos(HeightmapType::MotionBlocking, anchor);
            phantom.set_anchor_point(Some(top.above_n(10 + rand::random_range(0..20))));
        }
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, _entity: &SharedEntity) {
        let Some(phantom) = phantom(mob) else {
            return;
        };
        if phantom.attack_phase() != AttackPhase::Circle {
            return;
        }
        self.next_sweep_tick -= 1;
        if self.next_sweep_tick <= 0 {
            phantom.set_attack_phase(AttackPhase::Swoop);
            Self::set_anchor_above_target(phantom);
            self.next_sweep_tick = reduced_tick_delay((8 + rand::random_range(0..4)) * 20);
            phantom.play_sound(
                &sound_events::ENTITY_PHANTOM_SWOOP,
                10.0,
                0.95 + rand::random::<f32>() * 0.1,
            );
        }
    }
}

/// Vanilla `Phantom.PhantomSweepAttackGoal`: dives at the target and bites, unless a cat
/// is near.
pub(crate) struct PhantomSweepAttackGoal {
    is_scared_of_cat: bool,
    cat_search_tick: i32,
}

impl PhantomSweepAttackGoal {
    pub(crate) const fn new() -> Self {
        Self {
            is_scared_of_cat: false,
            cat_search_tick: 0,
        }
    }
}

impl Goal for PhantomSweepAttackGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::MOVE
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        mob.target().is_some()
            && phantom(mob).is_some_and(|phantom| phantom.attack_phase() == AttackPhase::Swoop)
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        let Some(target) = mob.target() else {
            return false;
        };
        let Some(living) = target.as_living_entity() else {
            return false;
        };
        if !LivingEntity::is_alive(living) {
            return false;
        }
        if let Some(player) = target.as_player()
            && (player.is_spectator() || player.game_mode() == GameType::Creative)
        {
            return false;
        }
        if !self.can_use(mob) {
            return false;
        }
        if mob.tick_count() > self.cat_search_tick {
            self.cat_search_tick = mob.tick_count() + CAT_SEARCH_TICK_DELAY;
            let cats = mob.level().map_or_else(Vec::new, |world| {
                world.get_entities_in_aabb_matching(
                    &mob.bounding_box().inflate(CAT_SEARCH_RADIUS),
                    |entity| {
                        entity.entity_type() == &vanilla_entities::CAT
                            && entity
                                .as_living_entity()
                                .is_some_and(LivingEntity::is_alive)
                    },
                )
            });
            for cat in &cats {
                if let Some(cat) = cat.downcast_ref::<CatEntity>() {
                    cat.hiss();
                }
            }
            self.is_scared_of_cat = !cats.is_empty();
        }
        !self.is_scared_of_cat
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        let _ = mob.set_target(None);
        if let Some(phantom) = phantom(mob) {
            phantom.set_attack_phase(AttackPhase::Circle);
        }
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, entity: &SharedEntity) {
        let (Some(phantom), Some(target), Some(world)) = (phantom(mob), mob.target(), mob.level())
        else {
            return;
        };
        let position = target.position();
        let height = f64::from(target.base().dimensions().height);
        phantom.set_move_target_point(DVec3::new(
            position.x,
            position.y + height * 0.5,
            position.z,
        ));
        if mob
            .bounding_box()
            .inflate(BITE_REACH)
            .intersects(target.bounding_box())
        {
            let _ = mob.do_hurt_target(entity, &world, &target);
            phantom.set_attack_phase(AttackPhase::Circle);
            if !mob.is_silent() {
                world.level_event(
                    level_events::SOUND_PHANTOM_BITE,
                    mob.block_position(),
                    0,
                    None,
                );
            }
        } else if mob.horizontal_collision() || mob.hurt_time() > 0 {
            phantom.set_attack_phase(AttackPhase::Circle);
        }
    }
}

/// Vanilla `Phantom.PhantomCircleAroundAnchorGoal`: glides in a wobbling ring around the
/// anchor.
pub(super) struct PhantomCircleAroundAnchorGoal {
    angle: f32,
    distance: f32,
    height: f32,
    clockwise: f32,
}

impl PhantomCircleAroundAnchorGoal {
    pub(super) const fn new() -> Self {
        Self {
            angle: 0.0,
            distance: 0.0,
            height: 0.0,
            clockwise: 0.0,
        }
    }

    fn touching_target(phantom: &PhantomEntity) -> bool {
        phantom
            .move_target_point()
            .distance_squared(phantom.position())
            < TOUCHING_DISTANCE_SQR
    }

    fn select_next(&mut self, phantom: &PhantomEntity) {
        let anchor = phantom.anchor_point().unwrap_or_else(|| {
            let anchor = phantom.block_position();
            phantom.set_anchor_point(Some(anchor));
            anchor
        });
        self.angle += self.clockwise * 15.0 * (PI / 180.0);
        phantom.set_move_target_point(DVec3::new(
            f64::from(anchor.x()) + f64::from(self.distance * trig::cos(self.angle)),
            f64::from(anchor.y()) + f64::from(-4.0 + self.height),
            f64::from(anchor.z()) + f64::from(self.distance * trig::sin(self.angle)),
        ));
    }
}

impl Goal for PhantomCircleAroundAnchorGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::MOVE
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        mob.target().is_none()
            || phantom(mob).is_some_and(|phantom| phantom.attack_phase() == AttackPhase::Circle)
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        let Some(phantom) = phantom(mob) else {
            return;
        };
        self.distance = 5.0 + rand::random::<f32>() * 10.0;
        self.height = -4.0 + rand::random::<f32>() * 9.0;
        self.clockwise = if rand::random::<bool>() { 1.0 } else { -1.0 };
        self.select_next(phantom);
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, _entity: &SharedEntity) {
        let (Some(phantom), Some(world)) = (phantom(mob), mob.level()) else {
            return;
        };
        if rand::random_range(0..reduced_tick_delay(350)) == 0 {
            self.height = -4.0 + rand::random::<f32>() * 9.0;
        }
        if rand::random_range(0..reduced_tick_delay(250)) == 0 {
            self.distance += 1.0;
            if self.distance > 15.0 {
                self.distance = 5.0;
                self.clockwise = -self.clockwise;
            }
        }
        if rand::random_range(0..reduced_tick_delay(450)) == 0 {
            self.angle = rand::random::<f32>() * 2.0 * PI;
            self.select_next(phantom);
        }
        if Self::touching_target(phantom) {
            self.select_next(phantom);
        }
        let position = mob.position();
        let block_pos = mob.block_position();
        if phantom.move_target_point().y < position.y
            && !world.get_block_state(block_pos.below()).is_air()
        {
            self.height = self.height.max(1.0);
            self.select_next(phantom);
        }
        if phantom.move_target_point().y > position.y
            && !world.get_block_state(block_pos.above()).is_air()
        {
            self.height = self.height.min(-1.0);
            self.select_next(phantom);
        }
    }
}

/// Vanilla `Phantom.PhantomAttackPlayerTargetGoal`: every few seconds, picks the highest
/// attackable player below it.
pub(super) struct PhantomAttackPlayerTargetGoal {
    next_scan_tick: i32,
}

impl PhantomAttackPlayerTargetGoal {
    pub(super) const fn new() -> Self {
        Self {
            next_scan_tick: reduced_tick_delay(FIRST_SCAN_DELAY),
        }
    }
}

impl Goal for PhantomAttackPlayerTargetGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::EMPTY
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        if self.next_scan_tick > 0 {
            self.next_scan_tick -= 1;
            return false;
        }
        self.next_scan_tick = reduced_tick_delay(SCAN_DELAY);
        let Some(world) = mob.level() else {
            return false;
        };
        let attack_targeting = TargetingConditions::for_combat().range(SCAN_RANGE);
        let search =
            mob.bounding_box()
                .inflate_xyz(SCAN_HORIZONTAL, SCAN_VERTICAL, SCAN_HORIZONTAL);
        let mut players = Vec::new();
        world.players.iter_players(|_, player| {
            if search.intersects(player.bounding_box())
                && attack_targeting.test(&world, Some(mob), player.as_ref())
            {
                players.push(Arc::clone(player) as SharedEntity);
            }
            true
        });
        players.sort_by(|a, b| b.position().y.total_cmp(&a.position().y));
        for player in players {
            if can_attack(mob, &player) {
                let _ = mob.set_target(Some(&player));
                return true;
            }
        }
        false
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        mob.target().is_some_and(|target| can_attack(mob, &target))
    }
}
