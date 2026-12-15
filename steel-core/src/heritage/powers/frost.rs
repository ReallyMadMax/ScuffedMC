//! Short-lived projectile captures retain the original entity and velocity.
use super::{
    Arc, Cast, DVec3, Entity, Mage, Player, PowerBook, SECOND, SharedEntity, Weak, World, allies,
    effect, hit, message, nearby, push, shared::report,
};
use std::f64::consts::TAU;

struct Shot {
    entity: Weak<dyn Entity>,
    velocity: DVec3,
}
impl Drop for Shot {
    fn drop(&mut self) {
        if let Some(e) = self
            .entity
            .upgrade()
            .filter(|e| e.is_alive() && e.velocity() == DVec3::ZERO)
        {
            push(e.as_ref(), self.velocity);
        }
    }
}

#[derive(Default)]
pub(super) struct Frost {
    shots: Vec<Shot>,
    direction: Option<DVec3>,
    down: bool,
    bank: Vec<super::reactions::Spell>,
    pub(super) skater: Option<DVec3>,
}

fn cue(w: &World, at: DVec3, id: u8, target: i32, dir: DVec3) {
    let msg = format!(
        "frost {id} {target} {:.2} {:.2} {:.2} {:.3} {:.3} {:.3}",
        at.x, at.y, at.z, dir.x, dir.y, dir.z
    );
    for v in allies(w, at, super::FX_RANGE) {
        v.send_packet(message(&msg));
    }
}

fn redirect(velocity: DVec3, dir: DVec3, multiplier: f64) -> DVec3 {
    dir.normalize_or_zero() * velocity.length() * multiplier
}

impl Cast {
    pub(super) fn stillwater(&mut self, p: &Arc<Player>, w: &World) {
        let storage = self.id == 17;
        let cap = if storage { 6 } else { 1 };
        let down = p.is_crouching();
        let tap = down && !self.frost.down;
        self.frost.down = down;
        if self.age == 0 {
            report(
                p,
                if storage {
                    "Cold Storage · gather six arrows · crouch to fire"
                } else {
                    "Stillwater · catch a shot · crouch to aim, again to release"
                },
            );
        }
        self.frost.shots.retain(|shot| {
            shot.entity
                .upgrade()
                .is_some_and(|e| e.is_alive() && !e.is_removed())
        });
        if (tap && (storage || self.frost.direction.is_some()) && !self.frost.shots.is_empty())
            || self.age >= self.duration
        {
            let owner: SharedEntity = Arc::<Player>::clone(p);
            let dir = self.frost.direction.unwrap_or_else(|| p.look_angle());
            for shot in self.frost.shots.drain(..) {
                if let Some(e) = shot.entity.upgrade()
                    && let Some(proj) = e.as_projectile()
                {
                    proj.projectile_set_owner_entity(Some(&owner));
                    let aim = if storage {
                        p.position() + DVec3::Y * p.get_eye_height() + dir * 16. - e.position()
                    } else {
                        dir
                    };
                    push(
                        e.as_ref(),
                        redirect(shot.velocity, aim, if storage { 1. } else { 2. }),
                    );
                    cue(w, e.position(), 0, e.id(), aim.normalize_or_zero());
                }
            }
            self.duration = self.age;
            return;
        }
        if self.frost.shots.len() < cap {
            for e in nearby(w, self.anchor.unwrap_or_else(|| p.position()), 16.) {
                if (!storage && e.tick_count() < 1)
                    || e.as_projectile().is_none()
                    || e.velocity().length_squared() < 0.0001
                    || e.as_abstract_arrow().is_some_and(|a| a.is_in_ground())
                    || (storage && e.as_abstract_arrow().is_none())
                    || self.seen.contains(&e.id())
                {
                    continue;
                }
                self.seen.push(e.id());
                self.frost.shots.push(Shot {
                    entity: Arc::downgrade(&e),
                    velocity: e.velocity(),
                });
                push(e.as_ref(), DVec3::ZERO);
                if !storage {
                    self.duration = (self.age + 5 * SECOND).min(self.duration);
                    report(p, "Stillwater · crouch to lock direction, again to release");
                } else {
                    report(
                        p,
                        &format!(
                            "Cold Storage · {}/6 · crouch to fire",
                            self.frost.shots.len()
                        ),
                    );
                }
                if self.frost.shots.len() == cap {
                    break;
                }
            }
        }
        if tap && !storage && !self.frost.shots.is_empty() {
            self.frost.direction = Some(p.look_angle());
            report(p, "Stillwater · aim locked · crouch to release");
        }
        for (i, shot) in self.frost.shots.iter().enumerate() {
            let Some(e) = shot.entity.upgrade() else {
                continue;
            };
            if storage {
                let angle = self.age as f64 * 0.05 + i as f64 * TAU / 6.;
                let dest = self.anchor.unwrap_or_else(|| p.position())
                    + DVec3::new(angle.sin() * 1.6, 1.85, angle.cos() * 1.6);
                if e.is_free(dest - e.position())
                    && let Err(err) = e.try_set_position(dest)
                {
                    log::debug!("Cold Storage move failed: {err}");
                }
            }
            w.entity_manager().stasis.write().insert(e.id());
            if self.age.is_multiple_of(4) {
                cue(
                    w,
                    e.position(),
                    self.id,
                    e.id(),
                    self.frost.direction.unwrap_or_default(),
                );
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stored_arrow_retains_speed_and_stillwater_doubles_it() {
        let original = DVec3::new(0., 3., 4.);
        assert_eq!(redirect(original, DVec3::X * 16., 1.), DVec3::X * 5.);
        assert_eq!(redirect(original, -DVec3::Z, 2.), -DVec3::Z * 10.);
    }
}

fn facing(cast: &Cast, e: &dyn Entity) -> bool {
    let delta = e.position() + DVec3::Y * e.get_eye_height() * 0.8 - cast.origin;
    let along = delta.dot(cast.aim);
    (0.0..=16.).contains(&along) && (delta - along * cast.aim).length_squared() < 1.44
}
impl PowerBook {
    pub(super) fn bank_spell(&self, p: &Arc<Player>, w: &Arc<World>, spell: &Cast) -> bool {
        if !super::reactions::imprintable(spell.id) {
            return false;
        }
        for shell in self.running.lock().iter_mut() {
            if shell.class != Mage
                || !matches!(shell.id, 18 | 22)
                || shell.frost.bank.len() >= 32
                || !shell
                    .level
                    .upgrade()
                    .is_some_and(|world| Arc::ptr_eq(w, &world))
            {
                continue;
            }
            if let Some(e) = shell.seen.last().and_then(|id| w.get_entity_by_id(*id))
                && e.is_alive()
                && facing(spell, e.as_ref())
            {
                shell
                    .frost
                    .bank
                    .push(super::reactions::Spell::capture(spell, shell.duration));
                cue(w, e.position(), 1, e.id(), DVec3::ZERO);
                report(
                    p,
                    &format!("Spell banked · {} on shatter", shell.frost.bank.len()),
                );
                return true;
            }
        }
        false
    }
}
impl Cast {
    pub(super) fn glass_hour(&mut self, p: &Arc<Player>, w: &Arc<World>) {
        if self.age == 0 {
            let Some(e) = nearby(w, self.origin, 16.).into_iter().find(|e| {
                e.as_living_entity().is_some()
                    && (self.anchor.is_some() || facing(self, e.as_ref()))
            }) else {
                report(p, "Aim directly at a hostile mob within 16 blocks");
                self.duration = 0;
                return;
            };
            self.seen.push(e.id());
            report(p, "Shell frozen · aim spells into the shell");
        }
        let Some(e) = self
            .seen
            .last()
            .and_then(|id| w.get_entity_by_id(*id))
            .filter(|e| e.is_alive())
        else {
            self.duration = self.age;
            return;
        };
        let at = e.position();
        if self.age < self.duration {
            w.entity_manager().stasis.write().insert(e.id());
            if self.age.is_multiple_of(4) {
                cue(w, at, self.id, e.id(), DVec3::ZERO);
            }
            return;
        }
        cue(w, at, 0, e.id(), DVec3::ZERO);
        // Route the actual spells through the same dispatcher as normal
        // casts, including long-lived effects and the original contributor.
        let count = self.frost.bank.len();
        self.replays
            .extend(self.frost.bank.drain(..).map(|mut spell| {
                spell.shell = Some(e.id());
                spell.at(at, self.age)
            }));
        if count > 0 {
            report(p, &format!("Shatter · {count} spells released"));
        }
        if self.id == 22
            && self.seen.len() == 1
            && let Some(second) = nearby(w, at, 8.)
                .into_iter()
                .find(|other| other.as_living_entity().is_some() && other.id() != e.id())
        {
            self.seen.push(second.id());
            self.duration += 4 * SECOND;
            w.entity_manager().stasis.write().insert(second.id());
            report(p, "Echo Chamber · second shell frozen");
        }
    }
}

impl PowerBook {
    pub(crate) fn hailstone(&self, p: &Player, w: &Arc<World>, at: DVec3, fall_speed: f64) {
        if fall_speed <= 0. {
            return;
        }
        let owner = self.running.lock().iter().find_map(|c| {
            if c.class != Mage
                || c.id != 11
                || !c
                    .level
                    .upgrade()
                    .is_some_and(|world| Arc::ptr_eq(w, &world))
            {
                return None;
            }
            c.owner.upgrade().filter(|a| a.id() == p.id())
        });
        let Some(caster) = owner else {
            return;
        };
        let radius = (2. + fall_speed * 3.).min(6.);
        for e in nearby(w, at, radius) {
            if let Some(l) = e.as_living_entity() {
                e.clear_fire();
                effect(l, effect::SLOWNESS, 60, 3);
                hit(&caster, w, e.as_ref(), (radius * 2.) as f32);
            }
        }
        for v in allies(w, at, super::FX_RANGE) {
            v.send_packet(message(&format!(
                "hail {:.2} {:.2} {:.2} {radius:.2}",
                at.x, at.y, at.z
            )));
        }
        report(p, &format!("Hailstone · {radius:.1} block impact"));
    }
}
