use super::{Behavior, BehaviorContext, BehaviorHooks};
use crate::entity::Mob;

/// Jumps at random while in deep enough water or in lava, keeping the body afloat
/// (vanilla `Swim`).
///
/// Only vanilla's default fluid, `ENTITY_FLOATABLE` (water), is supported. Vanilla
/// mobs narrow when it may start by overriding `checkExtraStartConditions` in an
/// anonymous subclass; Steel takes that extra condition as a predicate.
pub struct Swim<E: ?Sized> {
    chance: f32,
    extra_start_condition: fn(&E) -> bool,
}

impl<E: Mob> Swim<E> {
    /// Jumps with probability `chance` per tick while swimming.
    #[must_use]
    pub fn new(chance: f32) -> Behavior<Self> {
        Self::with_extra_start_condition(chance, |_| true)
    }

    /// Like [`Self::new`], but only while `extra_start_condition` also holds.
    #[must_use]
    pub fn with_extra_start_condition(
        chance: f32,
        extra_start_condition: fn(&E) -> bool,
    ) -> Behavior<Self> {
        Behavior::new(
            Vec::new(),
            Self {
                chance,
                extra_start_condition,
            },
        )
    }

    fn is_in_floatable_fluid(body: &E) -> bool {
        body.is_in_water() && body.fluid_contact().water_height() > body.get_fluid_jump_threshold()
            || body.is_in_lava()
    }
}

impl<E: Mob> BehaviorHooks<E> for Swim<E> {
    fn check_extra_start_conditions(&mut self, ctx: &BehaviorContext<'_, E>) -> bool {
        (self.extra_start_condition)(ctx.body) && Self::is_in_floatable_fluid(ctx.body)
    }

    fn can_still_use(&mut self, ctx: &BehaviorContext<'_, E>) -> bool {
        self.check_extra_start_conditions(ctx)
    }

    fn tick(&mut self, ctx: &BehaviorContext<'_, E>) {
        if rand::random::<f32>() < self.chance {
            ctx.body.jump_control_jump();
        }
    }
}
