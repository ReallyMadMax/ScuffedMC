use super::{BehaviorContext, BehaviorHooks};

/// Behavior hooks that run an extra step before the wrapped hooks start, built by
/// [`super::Behavior::before_start`].
pub struct BeforeStart<B, E: ?Sized> {
    hooks: B,
    hook: fn(&BehaviorContext<'_, E>),
}

impl<B, E: ?Sized> BeforeStart<B, E> {
    pub(super) const fn new(hooks: B, hook: fn(&BehaviorContext<'_, E>)) -> Self {
        Self { hooks, hook }
    }
}

impl<E: ?Sized, B: BehaviorHooks<E>> BehaviorHooks<E> for BeforeStart<B, E> {
    fn check_extra_start_conditions(&mut self, ctx: &BehaviorContext<'_, E>) -> bool {
        self.hooks.check_extra_start_conditions(ctx)
    }

    fn start(&mut self, ctx: &BehaviorContext<'_, E>) {
        (self.hook)(ctx);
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
