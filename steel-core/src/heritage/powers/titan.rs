//! Server-guided Titanfall crossings. The route is fixed before entering a
//! wall, so no client gets unrestricted movement or an in-wall save position.
use super::{Arc, DVec3, Entity, Player, World, message, shared::report};
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_utils::{BlockPos, Direction};

const MAX_DEPTH: u32 = 192;
const STEP: f64 = 0.65;
const PROBE: f64 = 0.32;
const EXTERNAL_MOVE: f64 = 3.;

pub(super) struct Crossing {
    entrance: DVec3,
    direction: DVec3,
    length: f64,
    distance: f64,
}

fn safe_exit(p: &Player, w: &World, at: DVec3) -> bool {
    let floor = BlockPos::from(at).below();
    w.is_loaded(floor)
        && w.get_block_state(floor)
            .is_face_sturdy_at(floor, Direction::Up)
        && p.is_free(at - p.position())
}
fn position(p: &Player, at: DVec3) -> bool {
    let (yaw, pitch) = p.rotation();
    if let Err(err) = p.teleport(at, yaw, pitch) {
        log::warn!("Titanfall crossing failed: {err}");
        return false;
    }
    p.reset_fall_distance();
    true
}
pub(super) fn return_to_entry(p: &Player) {
    if let Some(at) = p.titan_return() {
        // A departing player may still be awaiting their final save.
        // Retain the safe point on that incarnation until storage reads it.
        if !p.has_joined_world() {
            return;
        }
        if Entity::is_alive(p) && !position(p, at) {
            report(p, "Titanfall · unable to return to the entrance");
        }
        p.send_packet(message("phase 0 0"));
    }
    *p.titan_entry.lock() = None;
}
impl Crossing {
    pub(super) fn start(p: &Player, w: &Arc<World>) -> Option<Self> {
        if !p.on_ground() || p.is_passenger() || p.is_awaiting_teleport() {
            return None;
        }
        let direction = p.look_angle().with_y(0.).try_normalize()?;
        if p.is_free(direction * PROBE) {
            return None;
        }
        let entrance = p.position();
        let border = w.world_border_snapshot();
        for depth in 1..=MAX_DEPTH {
            let length = f64::from(depth);
            let at = entrance + direction * length;
            let block = BlockPos::from(at);
            if !w.is_in_world_bounds(block)
                || !w.is_loaded(block)
                || !border.is_within_bounds(p.bounding_box().translate(at - entrance))
            {
                break;
            }
            if safe_exit(p, w, at) {
                *p.titan_entry.lock() = Some((Arc::downgrade(w), entrance));
                return Some(Self {
                    entrance,
                    direction,
                    length,
                    distance: 0.,
                });
            }
        }
        report(p, "Titanfall · no clear landing across the wall");
        None
    }
    pub(super) fn advance(&mut self, p: &Player, w: &World) -> bool {
        let expected = self.entrance + self.direction * self.distance;
        if expected.distance_squared(p.position()) > EXTERNAL_MOVE * EXTERNAL_MOVE {
            // An external teleport takes precedence.
            *p.titan_entry.lock() = None;
            p.send_packet(message("phase 0 0"));
            return false;
        }
        if p.is_awaiting_teleport() {
            return true;
        }
        self.distance = (self.distance + STEP).min(self.length);
        let at = self.entrance + self.direction * self.distance;
        let last = self.distance >= self.length;
        if !w.is_loaded(BlockPos::from(at))
            || !w
                .world_border_snapshot()
                .is_within_bounds(p.bounding_box().translate(at - p.position()))
            || (last && !safe_exit(p, w, at))
            || !position(p, at)
        {
            return_to_entry(p);
            report(p, "Titanfall · path closed · returned to entrance");
            return false;
        }
        if last {
            *p.titan_entry.lock() = None;
            p.send_packet(message("phase 0 0"));
        } else {
            p.send_packet(message(&format!(
                "phase {:.2} {:.2}",
                self.distance, self.length
            )));
        }
        !last
    }
}
