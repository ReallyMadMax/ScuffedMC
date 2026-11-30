use super::{BehaviorContext, BehaviorHooks};

/// Behavior hooks that refuse to start unless a predicate holds, checked before the
/// wrapped hooks' own start conditions, built by [`super::Behavior::only_start_if`].
pub struct OnlyStartIf<B, E: ?Sized> {
    hooks: B,
    predicate: fn(&E) -> bool,
}

impl<B, E: ?Sized> OnlyStartIf<B, E> {
    pub(super) const fn new(hooks: B, predicate: fn(&E) -> bool) -> Self {
        Self { hooks, predicate }
    }
}

impl<E: ?Sized, B: BehaviorHooks<E>> BehaviorHooks<E> for OnlyStartIf<B, E> {
    fn check_extra_start_conditions(&mut self, ctx: &BehaviorContext<'_, E>) -> bool {
        (self.predicate)(ctx.body) && self.hooks.check_extra_start_conditions(ctx)
    }

    fn start(&mut self, ctx: &BehaviorContext<'_, E>) {
        self.hooks.start(ctx);
    }

    fn tick(&mut self, ctx: &BehaviorContext<'_, E>) {
        self.hooks.tick(ctx);
    }

    fn stop(&mut self, ctx: &BehaviorContext<'_, E>) {
        self.hooks.stop(ctx);
    }

    fn stop_with_timeout(&mut self, ctx: &BehaviorContext<'_, E>, timed_out: bool) {
        self.hooks.stop_with_timeout(ctx, timed_out);
    }

    fn can_still_use(&mut self, ctx: &BehaviorContext<'_, E>) -> bool {
        self.hooks.can_still_use(ctx)
    }

    fn timed_out(&self, end_timestamp: i64, timestamp: i64) -> bool {
        self.hooks.timed_out(end_timestamp, timestamp)
    }
}
