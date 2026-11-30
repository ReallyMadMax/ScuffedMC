use super::{BehaviorBuilder, BehaviorContext, BehaviorControl, absent, present, registered};
use crate::entity::LivingEntity;
use crate::entity::ai::brain::memory::{self, MemoryModuleType, MemoryValue};

/// Stops attacking and stays passive for a while once a pacifying memory is present
/// (vanilla `BecomePassiveIfMemoryPresent`).
pub struct BecomePassiveIfMemoryPresent;

impl BecomePassiveIfMemoryPresent {
    /// Pacifies for `pacify_duration` ticks while `pacifying_memory` holds a value.
    pub fn create<E: LivingEntity, T: MemoryValue>(
        pacifying_memory: &'static MemoryModuleType<T>,
        pacify_duration: i64,
    ) -> impl BehaviorControl<E> {
        BehaviorBuilder::create(
            (
                registered(&memory::ATTACK_TARGET),
                absent(&memory::PACIFIED),
                present(pacifying_memory),
            ),
            move |ctx: &BehaviorContext<'_, E>, (attack_target, pacified, _)| {
                let brain = ctx.brain();
                pacified.set_with_expiry(brain, true, pacify_duration);
                attack_target.erase(brain);
                true
            },
        )
    }
}
