use super::{BehaviorBuilder, BehaviorContext, BehaviorControl, present};
use crate::entity::LivingEntity;
use crate::entity::ai::brain::memory::{MemoryModuleType, MemoryValue};

/// Erases a memory while a predicate holds for the body (vanilla `EraseMemoryIf`).
pub struct EraseMemoryIf;

impl EraseMemoryIf {
    /// Erases `memory` whenever `predicate` holds.
    pub fn create<E: LivingEntity, T: MemoryValue>(
        predicate: impl Fn(&E) -> bool + Send + Sync,
        memory: &'static MemoryModuleType<T>,
    ) -> impl BehaviorControl<E> {
        BehaviorBuilder::create(
            (present(memory),),
            move |ctx: &BehaviorContext<'_, E>, (memory,)| {
                if !predicate(ctx.body) {
                    return false;
                }
                memory.erase(ctx.brain());
                true
            },
        )
    }
}
