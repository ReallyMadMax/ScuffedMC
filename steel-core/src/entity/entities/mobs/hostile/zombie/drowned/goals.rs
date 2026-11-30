//! Vanilla `Drowned.addBehaviourGoals` and the drowned's own goals.

use std::f64::consts::FRAC_PI_2;

use glam::DVec3;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::shapes::is_face_full;
use steel_registry::{vanilla_blocks, vanilla_entities, vanilla_items};
use steel_utils::types::InteractionHand;
use steel_utils::{BlockPos, Direction, Downcast as _, DowncastType as _};

use super::DrownedEntity;
use crate::behavior::{BLOCK_BEHAVIORS, BlockCollisionContext};
use crate::entity::ai::goal::random_pos::default_random_pos_towards;
use crate::entity::ai::goal::{
    Goal, GoalControls, HurtByTargetGoal, MoveToBlockGoal, NearestAttackableTargetGoal,
    RandomStrollGoal, RangedAttackGoal, ZombieAttackGoal,
};
use crate::entity::entities::TurtleEntity;
use crate::entity::entities::ZombifiedPiglinEntity;
use crate::entity::{Entity, MobBase, PathfinderMob, SharedEntity, mob_item_use};
use crate::inventory::equipment::EquipmentSlot;
use crate::world::{LevelReader as _, World};

const GO_TO_WATER_PRIORITY: i32 = 1;
const ATTACK_PRIORITY: i32 = 2;
const GO_TO_BEACH_PRIORITY: i32 = 5;
const SWIM_UP_PRIORITY: i32 = 6;
const STROLL_PRIORITY: i32 = 7;
const TRIDENT_ATTACK_INTERVAL: i32 = 40;
const TRIDENT_ATTACK_RADIUS: f32 = 10.0;
const TARGET_INTERVAL: i32 = 10;
/// Water is searched up to this many blocks away horizontally...
const WATER_SEARCH_HORIZONTAL: i32 = 10;
/// ...from two blocks above to five below...
const WATER_SEARCH_TOP: i32 = 2;
const WATER_SEARCH_DEPTH_BOUND: i32 = 8;
/// ...in this many tries.
const WATER_SEARCH_TRIES: usize = 10;
const BEACH_SEARCH_RANGE: i32 = 8;
const BEACH_VERTICAL_SEARCH_RANGE: i32 = 2;
/// Drowned look for the beach from at most this far below sea level.
const BEACH_MAX_DEPTH: i32 = 3;
/// Drowned swim up from deeper than this below sea level...
const SWIM_UP_MIN_DEPTH: i32 = 2;
/// ...towards one block below it, in steps this big.
const SWIM_UP_TARGET_DEPTH: i32 = 1;
const SWIM_UP_HORIZONTAL_DIST: i32 = 4;
const SWIM_UP_VERTICAL_DIST: i32 = 8;

fn drowned(mob: &dyn PathfinderMob) -> Option<&DrownedEntity> {
    mob.as_entity_event_source().downcast_ref::<DrownedEntity>()
}

/// Vanilla `Drowned.addBehaviourGoals`.
pub(super) fn add_behaviour_goals(mob_base: &MobBase) {
    {
        let mut goals = mob_base.goal_selector().lock();
        goals.add_goal(GO_TO_WATER_PRIORITY, DrownedGoToWaterGoal::new(1.0));
        goals.add_goal(
            ATTACK_PRIORITY,
            DrownedTridentAttackGoal {
                inner: RangedAttackGoal::new(1.0, TRIDENT_ATTACK_INTERVAL, TRIDENT_ATTACK_RADIUS),
            },
        );
        goals.add_goal(
            ATTACK_PRIORITY,
            DrownedAttackGoal {
                inner: ZombieAttackGoal::new(1.0, false),
            },
        );
        goals.add_goal(GO_TO_BEACH_PRIORITY, DrownedGoToBeachGoal::new(1.0));
        goals.add_goal(SWIM_UP_PRIORITY, DrownedSwimUpGoal::new(1.0));
        goals.add_goal(STROLL_PRIORITY, RandomStrollGoal::new(1.0));
    }

    let mut targets = mob_base.target_selector().lock();
    targets.add_goal(
        1,
        HurtByTargetGoal::new()
            .with_ignored_damage_types([DrownedEntity::TYPE_KEY])
            .set_alert_others([ZombifiedPiglinEntity::TYPE_KEY]),
    );
    targets.add_goal(
        2,
        NearestAttackableTargetGoal::new_for_players_with_interval(
            TARGET_INTERVAL,
            true,
            false,
            |target, world| ok_target(world, target),
        ),
    );
    // Vanilla `AbstractVillager`; every Steel merchant is one.
    targets.add_goal(
        3,
        NearestAttackableTargetGoal::new(false, |target, _| target.as_merchant().is_some()),
    );
    targets.add_goal(
        3,
        NearestAttackableTargetGoal::new(true, |target, _| {
            target.entity_type() == &vanilla_entities::IRON_GOLEM
        }),
    );
    targets.add_goal(
        3,
        NearestAttackableTargetGoal::new_with_interval(
            TARGET_INTERVAL,
            true,
            false,
            |target, _| target.entity_type() == &vanilla_entities::AXOLOTL,
        ),
    );
    targets.add_goal(
        5,
        NearestAttackableTargetGoal::new_with_interval(
            TARGET_INTERVAL,
            true,
            false,
            |target, _| TurtleEntity::is_baby_on_land(target),
        ),
    );
}

/// Vanilla `Drowned.okTarget`: at night anything, by day only targets in water.
fn ok_target(world: &World, target: &dyn Entity) -> bool {
    !world.is_bright_outside() || target.is_in_water()
}

/// Vanilla `Drowned.DrownedAttackGoal`: melee, while the target is fair game.
struct DrownedAttackGoal {
    inner: ZombieAttackGoal,
}

impl DrownedAttackGoal {
    fn target_ok(mob: &dyn PathfinderMob) -> bool {
        let Some(world) = mob.level() else {
            return false;
        };
        mob.target()
            .is_some_and(|target| ok_target(&world, target.as_ref()))
    }
}

impl Goal for DrownedAttackGoal {
    fn controls(&self) -> GoalControls {
        self.inner.controls()
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.inner.can_use(mob) && Self::target_ok(mob)
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.inner.can_continue_to_use(mob) && Self::target_ok(mob)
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

/// Vanilla `Drowned.DrownedTridentAttackGoal`: ranged attack while holding a trident.
struct DrownedTridentAttackGoal {
    inner: RangedAttackGoal,
}

impl Goal for DrownedTridentAttackGoal {
    fn controls(&self) -> GoalControls {
        self.inner.controls()
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.inner.can_use(mob)
            && mob
                .equipment_in_slot(EquipmentSlot::MainHand)
                .is(&vanilla_items::TRIDENT)
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.inner.can_continue_to_use(mob)
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        self.inner.start(mob);
        mob.set_aggressive(true);
        mob_item_use::start_using_item(mob, InteractionHand::MainHand);
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        self.inner.stop(mob);
        mob_item_use::stop_using_item(mob);
        mob.set_aggressive(false);
    }

    fn requires_update_every_tick(&self) -> bool {
        self.inner.requires_update_every_tick()
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, entity: &SharedEntity) {
        self.inner.tick(mob, entity);
    }
}

/// Vanilla `Drowned.DrownedGoToWaterGoal`: by day, a drowned on land walks to water.
struct DrownedGoToWaterGoal {
    wanted: DVec3,
    speed_modifier: f64,
}

impl DrownedGoToWaterGoal {
    const fn new(speed_modifier: f64) -> Self {
        Self {
            wanted: DVec3::ZERO,
            speed_modifier,
        }
    }

    /// Vanilla `getWaterPos`: one of ten random nearby water blocks.
    fn water_pos(mob: &dyn PathfinderMob, world: &World) -> Option<DVec3> {
        let pos = mob.block_position();
        (0..WATER_SEARCH_TRIES).find_map(|_| {
            let random_pos = pos.offset(
                rand::random_range(0..2 * WATER_SEARCH_HORIZONTAL) - WATER_SEARCH_HORIZONTAL,
                WATER_SEARCH_TOP - rand::random_range(0..WATER_SEARCH_DEPTH_BOUND),
                rand::random_range(0..2 * WATER_SEARCH_HORIZONTAL) - WATER_SEARCH_HORIZONTAL,
            );
            (world.get_block_state(random_pos).get_block() == &vanilla_blocks::WATER)
                .then(|| random_pos.get_bottom_center())
        })
    }
}

impl Goal for DrownedGoToWaterGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::MOVE
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        let Some(world) = mob.level() else {
            return false;
        };
        if !world.is_bright_outside() || mob.is_in_water() {
            return false;
        }
        let Some(wanted) = Self::water_pos(mob, &world) else {
            return false;
        };
        self.wanted = wanted;
        true
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        !mob.mob_base().navigation().lock().is_done()
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        mob.move_to_pos(self.wanted, self.speed_modifier);
    }
}

/// Vanilla `Drowned.DrownedGoToBeachGoal`: at night, a drowned near the surface walks
/// onto a nearby shore.
struct DrownedGoToBeachGoal {
    inner: MoveToBlockGoal,
}

impl DrownedGoToBeachGoal {
    fn new(speed_modifier: f64) -> Self {
        // The searches go through `can_use_with`/`can_continue_to_use_with`, which can
        // test standing room for this drowned; the plain predicate is never used.
        Self {
            inner: MoveToBlockGoal::with_vertical_search_range(
                speed_modifier,
                BEACH_SEARCH_RANGE,
                BEACH_VERTICAL_SEARCH_RANGE,
                |_, _| false,
            ),
        }
    }

    /// Vanilla `isValidTarget`: two free blocks above a top the drowned can stand on.
    fn is_valid_target(world: &World, pos: BlockPos, mob: &dyn PathfinderMob) -> bool {
        let above = pos.above();
        if !world.get_block_state(above).is_air() || !world.get_block_state(above.above()).is_air()
        {
            return false;
        }
        let state = world.get_block_state(pos);
        let shape = BLOCK_BEHAVIORS
            .get_behavior(state.get_block())
            .get_collision_shape(
                state,
                world,
                pos,
                BlockCollisionContext::entity(mob.position().y, mob.is_descending()),
            );
        is_face_full(shape, Direction::Up)
    }
}

impl Goal for DrownedGoToBeachGoal {
    fn controls(&self) -> GoalControls {
        self.inner.controls()
    }

    fn requires_update_every_tick(&self) -> bool {
        self.inner.requires_update_every_tick()
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.inner
            .can_use_with(mob, |world, pos| Self::is_valid_target(world, pos, mob))
            && mob.level().is_some_and(|world| {
                !world.is_bright_outside()
                    && mob.is_in_water()
                    && mob.position().y >= f64::from(world.sea_level() - BEACH_MAX_DEPTH)
            })
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.inner
            .can_continue_to_use_with(mob, |world, pos| Self::is_valid_target(world, pos, mob))
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        if let Some(drowned) = drowned(mob) {
            drowned.set_searching_for_land(false);
        }
        self.inner.start(mob);
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        self.inner.stop(mob);
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, entity: &SharedEntity) {
        self.inner.tick(mob, entity);
    }
}

/// Vanilla `Drowned.DrownedSwimUpGoal`: at night, a deep drowned swims to the surface.
struct DrownedSwimUpGoal {
    speed_modifier: f64,
    stuck: bool,
}

impl DrownedSwimUpGoal {
    const fn new(speed_modifier: f64) -> Self {
        Self {
            speed_modifier,
            stuck: false,
        }
    }

    fn should_swim_up(mob: &dyn PathfinderMob) -> bool {
        mob.level().is_some_and(|world| {
            !world.is_bright_outside()
                && mob.is_in_water()
                && mob.position().y < f64::from(world.sea_level() - SWIM_UP_MIN_DEPTH)
        })
    }
}

impl Goal for DrownedSwimUpGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::EMPTY
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        Self::should_swim_up(mob)
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        Self::should_swim_up(mob) && !self.stuck
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        if let Some(drowned) = drowned(mob) {
            drowned.set_searching_for_land(true);
        }
        self.stuck = false;
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        if let Some(drowned) = drowned(mob) {
            drowned.set_searching_for_land(false);
        }
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, _entity: &SharedEntity) {
        let (Some(world), Some(drowned)) = (mob.level(), drowned(mob)) else {
            return;
        };
        let surface_y = world.sea_level() - SWIM_UP_TARGET_DEPTH;
        let position = mob.position();
        if position.y >= f64::from(surface_y)
            || !(mob.mob_base().navigation().lock().is_done() || drowned.close_to_next_pos())
        {
            return;
        }
        let Some(next_pos) = default_random_pos_towards(
            mob,
            SWIM_UP_HORIZONTAL_DIST,
            SWIM_UP_VERTICAL_DIST,
            DVec3::new(position.x, f64::from(surface_y), position.z),
            FRAC_PI_2,
        ) else {
            self.stuck = true;
            return;
        };
        mob.move_to_pos(next_pos, self.speed_modifier);
    }
}
