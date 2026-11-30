//! Vanilla `TriggerGate`.

use super::gate::ShufflingList;
use super::{BehaviorContext, BehaviorControl, BehaviorStatus, OrderPolicy, RunningPolicy};
use crate::entity::LivingEntity;
use crate::entity::ai::brain::memory::MemoryKey;

/// One-shot gates that trigger other one-shots (vanilla `TriggerGate`).
///
/// Vanilla's children are `Trigger`s, called without changing their status. Steel's
/// one-shots expose their trigger as [`BehaviorControl::try_start`], so each child is
/// started and at once stopped again, leaving it stopped. Children must therefore be
/// one-shot behaviors built with [`BehaviorBuilder`](super::BehaviorBuilder).
pub struct TriggerGate;

impl TriggerGate {
    /// Vanilla `triggerOneShuffled`: triggers the weighted children in shuffled order
    /// until one fires.
    pub fn trigger_one_shuffled<E: LivingEntity>(
        weighted_triggers: Vec<(Box<dyn BehaviorControl<E>>, i32)>,
    ) -> impl BehaviorControl<E> {
        Self::trigger_gate(
            weighted_triggers,
            OrderPolicy::Shuffled,
            RunningPolicy::RunOne,
        )
    }

    /// Vanilla `triggerGate`: triggers the weighted children in `order_policy` order,
    /// stopping at the first that fires under [`RunningPolicy::RunOne`].
    pub fn trigger_gate<E: LivingEntity>(
        weighted_behaviors: Vec<(Box<dyn BehaviorControl<E>>, i32)>,
        order_policy: OrderPolicy,
        running_policy: RunningPolicy,
    ) -> impl BehaviorControl<E> {
        let mut triggers = ShufflingList::new();
        for (behavior, weight) in weighted_behaviors {
            triggers.add(behavior, weight);
        }
        TriggeringOneShot {
            triggers,
            order_policy,
            running_policy,
            status: BehaviorStatus::Stopped,
        }
    }
}

/// The one-shot [`TriggerGate`] builds.
struct TriggeringOneShot<E: ?Sized> {
    triggers: ShufflingList<Box<dyn BehaviorControl<E>>>,
    order_policy: OrderPolicy,
    running_policy: RunningPolicy,
    status: BehaviorStatus,
}

impl<E: LivingEntity> BehaviorControl<E> for TriggeringOneShot<E> {
    fn status(&self) -> BehaviorStatus {
        self.status
    }

    fn required_memories(&self) -> Vec<MemoryKey> {
        self.triggers
            .iter()
            .flat_map(|trigger| trigger.required_memories())
            .collect()
    }

    fn try_start(&mut self, ctx: &BehaviorContext<'_, E>) -> bool {
        if self.order_policy == OrderPolicy::Shuffled {
            self.triggers.shuffle();
        }
        for trigger in self.triggers.iter_mut() {
            let fired = trigger.try_start(ctx);
            if fired {
                trigger.do_stop(ctx);
                if self.running_policy == RunningPolicy::RunOne {
                    break;
                }
            }
        }
        self.status = BehaviorStatus::Running;
        true
    }

    fn tick_or_stop(&mut self, ctx: &BehaviorContext<'_, E>) {
        self.do_stop(ctx);
    }

    fn do_stop(&mut self, _ctx: &BehaviorContext<'_, E>) {
        self.status = BehaviorStatus::Stopped;
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use glam::DVec3;
    use steel_registry::{init_vanilla_registry, vanilla_entities};

    use super::TriggerGate;
    use crate::entity::ai::brain::behavior::{
        BehaviorBuilder, BehaviorContext, BehaviorControl, BehaviorStatus, OrderPolicy,
        RunningPolicy, absent,
    };
    use crate::entity::ai::brain::memory::{self, MemoryKey};
    use crate::entity::ai::brain::{ActivityData, BrainProvider};
    use crate::entity::entities::CowEntity;
    use crate::entity::{LivingEntity as _, SharedEntity, next_entity_id};
    use crate::test_support::test_world;

    static MEMORIES: [MemoryKey; 1] = [memory::WALK_TARGET.key()];
    static PROVIDER: BrainProvider<CowEntity> =
        BrainProvider::with_memories(&MEMORIES, &[], Vec::<ActivityData<_>>::new);

    /// A one-shot that counts its triggers and fires when `fires`.
    fn counting(fires: bool, count: &Arc<AtomicUsize>) -> Box<dyn BehaviorControl<CowEntity>> {
        let count = Arc::clone(count);
        Box::new(BehaviorBuilder::create(
            (absent(&memory::WALK_TARGET),),
            move |_: &BehaviorContext<'_, CowEntity>, _| {
                count.fetch_add(1, Ordering::Relaxed);
                fires
            },
        ))
    }

    fn with_ctx(test: impl FnOnce(&BehaviorContext<'_, CowEntity>)) {
        init_vanilla_registry();
        let world = test_world();
        let body = Arc::new(CowEntity::new(
            &vanilla_entities::COW,
            next_entity_id(),
            DVec3::ZERO,
            Arc::downgrade(world),
        ));
        PROVIDER.make_brain(body.living_base().brain());
        let entity: SharedEntity = Arc::<CowEntity>::clone(&body);
        test(&BehaviorContext {
            world,
            body: body.as_ref(),
            entity: &entity,
            game_time: world.game_time(),
        });
    }

    #[test]
    fn run_one_stops_at_the_first_trigger_that_fires() {
        with_ctx(|ctx| {
            let idle = Arc::new(AtomicUsize::new(0));
            let firing = Arc::new(AtomicUsize::new(0));
            let mut gate = TriggerGate::trigger_gate(
                vec![
                    (counting(false, &idle), 1),
                    (counting(true, &firing), 1),
                    (counting(true, &firing), 1),
                ],
                OrderPolicy::Ordered,
                RunningPolicy::RunOne,
            );

            assert!(gate.try_start(ctx), "the gate itself always runs");
            assert_eq!(idle.load(Ordering::Relaxed), 1);
            assert_eq!(firing.load(Ordering::Relaxed), 1, "the third never runs");

            gate.tick_or_stop(ctx);
            assert_eq!(gate.status(), BehaviorStatus::Stopped, "a one-shot");
            assert!(gate.try_start(ctx));
            assert_eq!(
                firing.load(Ordering::Relaxed),
                2,
                "the triggered child was left stopped and fires again"
            );
        });
    }

    #[test]
    fn try_all_triggers_every_child_and_reports_their_memories() {
        with_ctx(|ctx| {
            let count = Arc::new(AtomicUsize::new(0));
            let mut gate = TriggerGate::trigger_gate(
                vec![(counting(true, &count), 1), (counting(false, &count), 1)],
                OrderPolicy::Shuffled,
                RunningPolicy::TryAll,
            );

            assert_eq!(
                gate.required_memories(),
                vec![memory::WALK_TARGET.key(), memory::WALK_TARGET.key()]
            );
            assert!(gate.try_start(ctx));
            assert_eq!(count.load(Ordering::Relaxed), 2);

            let shuffled = Arc::new(AtomicUsize::new(0));
            let mut one = TriggerGate::trigger_one_shuffled(vec![
                (counting(true, &shuffled), 1),
                (counting(true, &shuffled), 1),
            ]);
            assert!(one.try_start(ctx));
            assert_eq!(shuffled.load(Ordering::Relaxed), 1);
        });
    }
}
