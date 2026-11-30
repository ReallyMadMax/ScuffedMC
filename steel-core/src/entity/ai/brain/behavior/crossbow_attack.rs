use std::sync::Arc;

use steel_registry::item_stack::ItemStack;
use steel_registry::vanilla_items;

use super::{Behavior, BehaviorContext, BehaviorHooks, BehaviorUtils, EntityTracker};
use crate::behavior::items::CrossbowItem;
use crate::entity::ai::brain::memory::{self, MemoryStatus};
use crate::entity::{Mob, get_weapon_holding_hand, mob_item_use};

/// Vanilla `CrossbowAttack.TIMEOUT`.
const TIMEOUT: i32 = 1200;
/// Vanilla `20 + nextInt(20)`: the pause between loading and firing.
const ATTACK_DELAY_MIN: i32 = 20;
const ATTACK_DELAY_SPREAD: i32 = 20;
/// Vanilla `performRangedAttack(target, 1.0F)`.
const ATTACK_POWER: f32 = 1.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CrossbowState {
    Uncharged,
    Charging,
    Charged,
    ReadyToAttack,
}

/// Loads a crossbow, waits a moment and fires at its target (vanilla `CrossbowAttack`).
pub struct CrossbowAttack {
    attack_delay: i32,
    state: CrossbowState,
}

impl CrossbowAttack {
    /// The behavior.
    #[must_use]
    pub fn create() -> Behavior<Self> {
        Behavior::with_duration(
            vec![
                (memory::LOOK_TARGET.key(), MemoryStatus::Registered),
                (memory::ATTACK_TARGET.key(), MemoryStatus::ValuePresent),
            ],
            TIMEOUT,
            Self {
                attack_delay: 0,
                state: CrossbowState::Uncharged,
            },
        )
    }

    fn holding_crossbow<E: Mob>(body: &E) -> bool {
        body.is_holding(&mut |stack| stack.is(&vanilla_items::CROSSBOW))
    }

    fn set_charging<E: Mob>(body: &E, charging: bool) {
        if let Some(crossbow_mob) = body.as_crossbow_attack_mob() {
            crossbow_mob.set_charging_crossbow(charging);
        }
    }

    fn crossbow_attack<E: Mob>(
        &mut self,
        ctx: &BehaviorContext<'_, E>,
        target: &memory::LivingEntityHandle,
    ) {
        let body = ctx.body;
        match self.state {
            CrossbowState::Uncharged => {
                mob_item_use::start_using_item(
                    body,
                    get_weapon_holding_hand(body, &vanilla_items::CROSSBOW),
                );
                self.state = CrossbowState::Charging;
                Self::set_charging(body, true);
            }
            CrossbowState::Charging => {
                let active = body.living_base().active_item_use();
                if active.is_none() {
                    self.state = CrossbowState::Uncharged;
                }
                let pull_time =
                    active.map_or(0, |active| active.duration() - active.remaining_ticks());
                let use_item = active.map_or_else(ItemStack::empty, |active| {
                    body.equipment_in_slot(active.hand().into())
                });
                if pull_time >= CrossbowItem::charge_duration(&use_item, body) {
                    mob_item_use::release_using_item(body, ctx.entity);
                    self.state = CrossbowState::Charged;
                    self.attack_delay =
                        ATTACK_DELAY_MIN + rand::random_range(0..ATTACK_DELAY_SPREAD);
                    Self::set_charging(body, false);
                }
            }
            CrossbowState::Charged => {
                self.attack_delay -= 1;
                if self.attack_delay == 0 {
                    self.state = CrossbowState::ReadyToAttack;
                }
            }
            CrossbowState::ReadyToAttack => {
                if let Some(ranged) = body.as_ranged_attack_mob() {
                    ranged.perform_ranged_attack(ctx.entity, target.entity(), ATTACK_POWER);
                }
                self.state = CrossbowState::Uncharged;
            }
        }
    }
}

impl<E: Mob> BehaviorHooks<E> for CrossbowAttack {
    fn check_extra_start_conditions(&mut self, ctx: &BehaviorContext<'_, E>) -> bool {
        let Some(target) = ctx.brain().get_memory(&memory::ATTACK_TARGET) else {
            return false;
        };
        let Some(living) = target.living() else {
            return false;
        };
        Self::holding_crossbow(ctx.body)
            && BehaviorUtils::entity_is_visible(ctx.body, living.as_entity_event_source())
            && BehaviorUtils::is_within_attack_range(ctx.body, living, 0)
    }

    fn can_still_use(&mut self, ctx: &BehaviorContext<'_, E>) -> bool {
        ctx.brain().has_memory_value(&memory::ATTACK_TARGET)
            && self.check_extra_start_conditions(ctx)
    }

    fn tick(&mut self, ctx: &BehaviorContext<'_, E>) {
        let Some(target) = ctx.brain().get_memory(&memory::ATTACK_TARGET) else {
            return;
        };
        ctx.brain().set_memory(
            &memory::LOOK_TARGET,
            EntityTracker::new(Arc::clone(target.entity()), true).into(),
        );
        self.crossbow_attack(ctx, &target);
    }

    /// Vanilla `stop`. Vanilla then clears the charge of `getUseItem()`, which
    /// `stopUsingItem` has just emptied, so the crossbow keeps its charge.
    fn stop(&mut self, ctx: &BehaviorContext<'_, E>) {
        let body = ctx.body;
        if body.living_base().active_item_use().is_some() {
            mob_item_use::stop_using_item(body);
        }
        if Self::holding_crossbow(body) {
            Self::set_charging(body, false);
        }
    }
}
