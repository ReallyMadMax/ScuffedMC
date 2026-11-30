use glam::DVec3;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::vanilla_damage_type_tags;
use steel_utils::{BlockPos, Identifier};

use super::random_pos::default_random_pos;
use super::selector::{Goal, GoalControls};
use crate::behavior::{BLOCK_BEHAVIORS, BlockCollisionContext};
use crate::entity::PathfinderMob;
use crate::fluid::FluidStateExt as _;

const WATER_CHECK_DISTANCE_VERTICAL: i32 = 1;
/// Vanilla `PanicGoal.canUse`: a burning mob looks for water this far away.
const BURNING_WATER_SEARCH_DISTANCE: i32 = 5;

/// When a panicking mob runs for water before fleeing at random.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WaterSearch {
    /// Vanilla `PanicGoal`: only while burning.
    WhenBurning,
    /// Vanilla `Turtle.TurtlePanicGoal`: always, this far away.
    Always(i32),
}

/// Vanilla `PanicGoal`'s default panic causes.
static DEFAULT_PANIC_CAUSES: Identifier = vanilla_damage_type_tags::DamageTypeTag::PANIC_CAUSES;

/// Vanilla's `Function<PathfinderMob, TagKey<DamageType>>`: the damage that makes the mob
/// panic.
pub(crate) type PanicCauses = fn(mob: &dyn PathfinderMob) -> &'static Identifier;

pub struct PanicGoal {
    wanted_position: Option<DVec3>,
    speed_modifier: f64,
    is_running: bool,
    water_search: WaterSearch,
    panic_causes: PanicCauses,
}

impl PanicGoal {
    #[must_use]
    pub(crate) const fn new(speed_modifier: f64) -> Self {
        Self::with_water_search(speed_modifier, WaterSearch::WhenBurning)
    }

    /// Vanilla `Turtle.TurtlePanicGoal`: flees into water within `water_search_distance`
    /// blocks whether burning or not, otherwise to a random spot.
    #[must_use]
    pub(crate) const fn seeking_water(speed_modifier: f64, water_search_distance: i32) -> Self {
        Self::with_water_search(speed_modifier, WaterSearch::Always(water_search_distance))
    }

    /// Vanilla `PanicGoal(mob, speedModifier, panicCausingDamageTypes)`: panics at the
    /// damage `panic_causes` names instead of the default `panic_causes` tag.
    #[must_use]
    pub(crate) const fn with_panic_causes(speed_modifier: f64, panic_causes: PanicCauses) -> Self {
        Self {
            panic_causes,
            ..Self::new(speed_modifier)
        }
    }

    const fn with_water_search(speed_modifier: f64, water_search: WaterSearch) -> Self {
        Self {
            wanted_position: None,
            speed_modifier,
            is_running: false,
            water_search,
            panic_causes: |_| &DEFAULT_PANIC_CAUSES,
        }
    }

    #[must_use]
    pub const fn is_running(&self) -> bool {
        self.is_running
    }

    fn should_panic(&self, mob: &dyn PathfinderMob) -> bool {
        let panic_causes = (self.panic_causes)(mob);
        mob.last_damage_source()
            .is_some_and(|source| source.is(panic_causes))
    }

    fn find_random_position(&mut self, mob: &dyn PathfinderMob) -> bool {
        let Some(position) = default_random_pos(mob, 5, 4) else {
            return false;
        };

        self.wanted_position = Some(position);
        true
    }
}

impl Goal for PanicGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::MOVE
    }

    fn is_panic_goal(&self) -> bool {
        true
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        if !self.should_panic(mob) {
            return false;
        }

        let water_search_distance = match self.water_search {
            WaterSearch::WhenBurning => mob.is_on_fire().then_some(BURNING_WATER_SEARCH_DISTANCE),
            WaterSearch::Always(distance) => Some(distance),
        };
        if let Some(distance) = water_search_distance
            && let Some(water_pos) = look_for_water(mob, distance)
        {
            self.wanted_position = Some(block_pos_corner(water_pos));
            return true;
        }

        self.find_random_position(mob)
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        !mob.mob_base().navigation().lock().is_done()
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        if let Some(wanted_position) = self.wanted_position {
            mob.move_to_pos(wanted_position, self.speed_modifier);
        }
        self.is_running = true;
    }

    fn stop(&mut self, _mob: &dyn PathfinderMob) {
        self.is_running = false;
    }
}

fn look_for_water(mob: &dyn PathfinderMob, xz_dist: i32) -> Option<BlockPos> {
    let world = mob.level()?;
    let mob_position = mob.block_position();
    let block_state = world.get_block_state(mob_position);
    let behavior = BLOCK_BEHAVIORS.get_behavior(block_state.get_block());
    if !behavior
        .get_collision_shape(
            block_state,
            world.as_ref(),
            mob_position,
            BlockCollisionContext::empty(),
        )
        .is_empty()
    {
        return None;
    }

    mob_position.find_closest_match(xz_dist, WATER_CHECK_DISTANCE_VERTICAL, |pos| {
        world.get_block_state(pos).get_fluid_state().is_water()
    })
}

fn block_pos_corner(pos: BlockPos) -> DVec3 {
    DVec3::new(f64::from(pos.x()), f64::from(pos.y()), f64::from(pos.z()))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use steel_registry::{init_vanilla_registry, vanilla_damage_types, vanilla_entities};

    use super::*;
    use crate::entity::LivingEntity;
    use crate::entity::damage::DamageSource;
    use crate::entity::entities::PigEntity;
    use crate::test_support::test_world;

    #[test]
    fn panic_goal_uses_move_control() {
        let goal = PanicGoal::new(1.25);

        assert_eq!(goal.controls(), GoalControls::MOVE);
        assert!(!goal.is_running());
    }

    #[test]
    fn panic_goal_uses_vanilla_panic_damage_tag() {
        init_vanilla_registry();
        let pig = PigEntity::new(
            &vanilla_entities::PIG,
            1,
            DVec3::ZERO,
            Arc::downgrade(test_world()),
        );

        let goal = PanicGoal::new(1.0);
        assert!(!goal.should_panic(&pig));

        assert!(pig.hurt_server(
            test_world(),
            &DamageSource::environment(&vanilla_damage_types::GENERIC),
            1.0
        ));
        assert!(!goal.should_panic(&pig));

        assert!(pig.hurt_server(
            test_world(),
            &DamageSource::environment(&vanilla_damage_types::PLAYER_ATTACK),
            2.0
        ));
        assert!(goal.should_panic(&pig));
    }

    /// Vanilla's environmental panic causes leave out attacks: pandas and polar bears do
    /// not run from a fight.
    #[test]
    fn a_panic_goal_can_panic_at_other_damage() {
        static ENVIRONMENTAL: Identifier =
            vanilla_damage_type_tags::DamageTypeTag::PANIC_ENVIRONMENTAL_CAUSES;
        init_vanilla_registry();
        let pig = PigEntity::new(
            &vanilla_entities::PIG,
            1,
            DVec3::ZERO,
            Arc::downgrade(test_world()),
        );
        let goal = PanicGoal::with_panic_causes(1.0, |_| &ENVIRONMENTAL);

        assert!(pig.hurt_server(
            test_world(),
            &DamageSource::environment(&vanilla_damage_types::PLAYER_ATTACK),
            2.0
        ));
        assert!(!goal.should_panic(&pig));

        assert!(pig.hurt_server(
            test_world(),
            &DamageSource::environment(&vanilla_damage_types::ON_FIRE),
            3.0
        ));
        assert!(goal.should_panic(&pig));
    }
}
