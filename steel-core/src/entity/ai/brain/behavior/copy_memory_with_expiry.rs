use steel_utils::value_providers::UniformIntProvider;

use super::{BehaviorBuilder, BehaviorContext, BehaviorControl, BehaviorUtils, absent, present};
use crate::entity::LivingEntity;
use crate::entity::ai::brain::memory::{MemoryModuleType, MemoryValue};

/// Copies one memory into another for a while (vanilla `CopyMemoryWithExpiry`).
pub struct CopyMemoryWithExpiry;

impl CopyMemoryWithExpiry {
    /// Copies `source` into an empty `target` for `duration` ticks while `copy_if` holds.
    pub fn create<E: LivingEntity, T: MemoryValue + Clone>(
        copy_if: impl Fn(&E) -> bool + Send + Sync,
        source: &'static MemoryModuleType<T>,
        target: &'static MemoryModuleType<T>,
        duration: UniformIntProvider,
    ) -> impl BehaviorControl<E> {
        BehaviorBuilder::create(
            (present(source), absent(target)),
            move |ctx: &BehaviorContext<'_, E>, (source, target)| {
                if !copy_if(ctx.body) {
                    return false;
                }
                target.set_with_expiry(
                    ctx.brain(),
                    source.get().clone(),
                    i64::from(BehaviorUtils::sample(duration)),
                );
                true
            },
        )
    }
}
