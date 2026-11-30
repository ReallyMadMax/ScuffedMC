//! Vanilla `TradeWithPlayerGoal`: a merchant stands still while a nearby player trades.

use super::selector::{Goal, GoalControls};
use crate::entity::{Entity, LivingEntity, PathfinderMob};
use crate::trading::Merchant;

/// Vanilla `canUse`: the trading player must be within four blocks.
const MAX_TRADING_DISTANCE_SQR: f64 = 16.0;

pub struct TradeWithPlayerGoal;

impl TradeWithPlayerGoal {
    #[must_use]
    pub(crate) const fn new() -> Self {
        Self
    }
}

impl Goal for TradeWithPlayerGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::JUMP | GoalControls::MOVE
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        if !LivingEntity::is_alive(mob)
            || mob.is_in_water()
            || !mob.on_ground()
            || mob.hurt_time() > 0
        {
            return false;
        }
        let Some(trader) = mob.as_merchant().and_then(Merchant::trading_player) else {
            return false;
        };
        mob.position()
            .distance_squared(Entity::position(trader.as_ref()))
            <= MAX_TRADING_DISTANCE_SQR
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        mob.mob_base().navigation().lock().stop();
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        if let Some(merchant) = mob.as_merchant() {
            merchant.set_trading_player(None);
        }
    }
}
