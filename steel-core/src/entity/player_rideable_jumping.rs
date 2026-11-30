//! Vanilla `PlayerRideableJumping`: a mount whose rider charges a jump or dash with the
//! jump key.

/// The client's jump charge at which a jump reaches full strength.
const FULL_JUMP_AMOUNT: i32 = 90;
/// Vanilla `getPlayerJumpPendingScale`: an uncharged jump's strength, and how much a full
/// charge adds.
const MIN_JUMP_SCALE: f32 = 0.4;
const CHARGED_JUMP_SCALE: f32 = 0.4;
const FULL_JUMP_SCALE: f32 = 1.0;

/// A mount the controlling player makes jump.
pub trait PlayerRideableJumping: Send + Sync {
    /// The rider released a jump charged to `jump_amount` (0 to 100).
    fn on_player_jump(&self, jump_amount: i32);

    /// Whether the rider may jump now.
    fn can_jump(&self) -> bool;

    /// The rider started a jump of `jump_scale` (vanilla `START_RIDING_JUMP`).
    fn handle_start_jump(&self, jump_scale: i32);

    /// The rider stopped jumping (vanilla `STOP_RIDING_JUMP`).
    fn handle_stop_jump(&self);

    /// Ticks until the mount can jump again.
    fn jump_cooldown(&self) -> i32 {
        0
    }

    /// The strength of a jump charged to `jump_amount`.
    fn player_jump_pending_scale(&self, jump_amount: i32) -> f32 {
        player_jump_pending_scale(jump_amount)
    }
}

/// Vanilla `PlayerRideableJumping.getPlayerJumpPendingScale`: the strength of a jump
/// charged to `jump_amount`.
#[must_use]
pub fn player_jump_pending_scale(jump_amount: i32) -> f32 {
    if jump_amount >= FULL_JUMP_AMOUNT {
        FULL_JUMP_SCALE
    } else {
        MIN_JUMP_SCALE + CHARGED_JUMP_SCALE * jump_amount as f32 / FULL_JUMP_AMOUNT as f32
    }
}
