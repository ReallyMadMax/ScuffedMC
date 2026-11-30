use super::{Behavior, BehaviorContext, BehaviorHooks};
use crate::entity::LivingEntity;

/// Gets off whatever the body rides (vanilla `ForceUnmount`).
pub struct ForceUnmount;

impl ForceUnmount {
    /// The behavior, with no entry conditions.
    #[must_use]
    pub const fn create() -> Behavior<Self> {
        Behavior::new(Vec::new(), Self)
    }
}

impl<E: LivingEntity + ?Sized> BehaviorHooks<E> for ForceUnmount {
    fn check_extra_start_conditions(&mut self, ctx: &BehaviorContext<'_, E>) -> bool {
        ctx.body.is_passenger()
    }

    /// Vanilla `Entity.unRide`.
    fn start(&mut self, ctx: &BehaviorContext<'_, E>) {
        if ctx.body.is_vehicle() {
            ctx.body.eject_passengers();
        }
        if ctx.body.is_passenger() {
            ctx.body.stop_riding();
        }
    }
}
