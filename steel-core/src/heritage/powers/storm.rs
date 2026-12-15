//! Paladin marks only live hostiles visible to the caster. A party hit
//! discharges the current marks, even when the triggering hit was lethal.
use super::{
    Arc, Cast, DVec3, Entity, LivingEntity, Player, SECOND, World, allies, effect, hit, message,
    nearby, push,
};
use std::fmt::Write as _;

impl Cast {
    pub(super) fn storm(&mut self, p: &Arc<Player>, w: &World) {
        if self.age >= self.duration {
            return;
        }
        if self.age.is_multiple_of(5) {
            self.seen.clear();
            for target in nearby(w, p.position(), 32.) {
                if let Some(l) = target.as_living_entity()
                    && p.has_line_of_sight(target.as_ref())
                {
                    self.seen.push(target.id());
                    if self.age.is_multiple_of(SECOND) {
                        effect(l, effect::GLOWING, 25, 0);
                    }
                }
            }
        }
        if self.id == 26 {
            p.reset_fall_distance();
            if self.age.is_multiple_of(SECOND) {
                effect(p.as_ref(), effect::SLOW_FALLING, 60, 0);
                if let Some(target) = self
                    .seen
                    .iter()
                    .filter_map(|id| w.get_entity_by_id(*id))
                    .max_by(|a, b| {
                        let aim =
                            |at: DVec3| (at - p.position()).normalize_or_zero().dot(p.look_angle());
                        aim(a.position()).total_cmp(&aim(b.position()))
                    })
                {
                    if !p.is_crouching() {
                        let delta = target.position() + DVec3::Y * 2. - p.position();
                        push(p.as_ref(), (delta * 0.28).clamp_length_max(1.8));
                    }
                    self.discharge(p, w, 8.);
                }
            }
        }
    }

    pub(super) fn discharge(&self, p: &Arc<Player>, w: &World, damage: f32) {
        let mut chain = format!("chain {} {}", p.id(), self.id);
        let mut count = 0;
        for id in &self.seen {
            if let Some(e) = w.get_entity_by_id(*id)
                && e.is_alive()
                && (e.is_enemy() || e.is_monster())
            {
                if count < 32 {
                    let _ = write!(chain, " {id}");
                }
                count += 1;
                hit(p, w, e.as_ref(), damage);
            }
        }
        if count > 0 {
            for viewer in allies(w, p.position(), 96.) {
                viewer.send_packet(message(&chain));
            }
        }
        if self.id == 24
            && let Some(ally) = self.bound.upgrade()
            && ally.has_joined_world()
            && Entity::is_alive(ally.as_ref())
            && !ally.is_spectator()
            && Arc::ptr_eq(&p.get_world(), &ally.get_world())
            && ally.position().distance_squared(p.position()) <= 32. * 32.
        {
            ally.heal_from(p, 2.);
        }
    }
}
