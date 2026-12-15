//! Keep the original projectile and its pickup policy throughout recall.
use super::{
    Arc, Cast, DVec3, Entity, Player, PowerBook, SharedEntity, Weak, World, hit, nearby, push,
    shared::report,
};
use crate::entity::{
    AbstractArrow as _, ArrowPickup, Projectile as _, entities::ArrowEntity, next_entity_id,
};
use std::{collections::VecDeque, fmt::Write as _};
use steel_registry::{item_stack::ItemStack, vanilla_entities, vanilla_items};

const CAP: usize = 6;
const TAP_WINDOW: u64 = 14;
const RETURN_WINDOW: u64 = 60;
const SPEED: f64 = 1.5;

#[derive(Default)]
pub(super) struct History(VecDeque<Weak<dyn Entity>>);
impl History {
    fn remember(&mut self, arrow: &SharedEntity) {
        if self.0.len() == CAP {
            self.0.pop_front();
        }
        self.0.push_back(Arc::downgrade(arrow));
    }
    pub(super) fn live(&self) -> bool {
        self.0.iter().any(|a| a.strong_count() > 0)
    }
}

#[derive(Default)]
struct DoubleTap {
    down: bool,
    first: Option<u64>,
}
impl DoubleTap {
    fn input(&mut self, t: u64, down: bool) -> bool {
        if std::mem::replace(&mut self.down, down) || !down {
            return false;
        }
        if self.first.is_some_and(|first| t - first <= TAP_WINDOW) {
            self.first = None;
            return true;
        }
        self.first = Some(t);
        false
    }
}

struct Flight {
    body: Weak<dyn Entity>,
    last: DVec3,
    struck: Vec<i32>,
    split: bool,
    critical: bool,
}
impl Drop for Flight {
    fn drop(&mut self) {
        if let Some(e) = self.body.upgrade()
            && !e.is_removed()
            && let Some(a) = e.as_abstract_arrow()
        {
            a.set_arrow_no_physics(false);
            a.set_crit_arrow(self.critical);
            push(e.as_ref(), DVec3::ZERO);
        }
    }
}
#[derive(Default)]
pub(super) struct Quiver {
    taps: DoubleTap,
    flying: Vec<Flight>,
    started: bool,
    returned: usize,
    fragments: usize,
}

impl PowerBook {
    pub(crate) fn collecting(&self, id: i32) -> bool {
        self.running.lock().iter().any(|cast| {
            cast.quiver
                .flying
                .iter()
                .any(|flight| flight.body.upgrade().is_some_and(|e| e.id() == id))
        })
    }

    pub(crate) fn remember_arrow(&self, p: &Player, arrow: &SharedEntity) {
        self.quivers
            .lock()
            .entry(p.uuid())
            .or_default()
            .remember(arrow);
    }
}

fn crosses(from: DVec3, to: DVec3, point: DVec3, r: f64) -> bool {
    let line = to - from;
    let frac = ((point - from).dot(line) / line.length_squared().max(1e-9)).clamp(0., 1.);
    point.distance_squared(from + frac * line) <= r * r
}

fn split(p: &Arc<Player>, w: &Arc<World>, at: DVec3, dir: DVec3) -> usize {
    let side = dir.cross(DVec3::Y).try_normalize().unwrap_or(DVec3::X);
    let owner: SharedEntity = Arc::<Player>::clone(p);
    let mut count = 0;
    for offset in [-0.55, 0., 0.55] {
        let arrow = ArrowEntity::with_pickup_item(
            &vanilla_entities::ARROW,
            next_entity_id(),
            at,
            Arc::downgrade(w),
            &ItemStack::new(&vanilla_items::ARROW),
            None,
        );
        arrow.set_owner_entity(Some(&owner));
        arrow.set_pickup(ArrowPickup::Disallowed);
        arrow.set_crit_arrow(true);
        arrow.set_base_damage(2.5);
        arrow.set_velocity((dir + side * offset + DVec3::Y * 0.12).normalize_or_zero() * 2.);
        if w.try_add_entity(Arc::new(arrow)).is_ok() {
            count += 1;
        }
    }
    count
}
impl Quiver {
    fn collect(&mut self, e: &SharedEntity) {
        if let Some(a) = e.as_abstract_arrow() {
            self.flying.push(Flight {
                body: Arc::downgrade(e),
                last: e.position(),
                struck: vec![],
                split: false,
                critical: a.is_crit_arrow(),
            });
            a.set_in_ground(false);
            a.set_arrow_no_physics(true);
            a.set_crit_arrow(true);
        }
    }

    fn roost(&mut self, p: &Player, w: &World, perch: DVec3, age: u64) -> bool {
        self.flying
            .retain(|f| f.body.upgrade().is_some_and(|e| !e.is_removed()));
        if self.flying.len() < CAP && age.is_multiple_of(5) {
            for e in nearby(w, perch, 24.) {
                if !e.no_physics()
                    && e.projectile_owner_uuid() == Some(p.uuid())
                    && e.as_abstract_arrow().is_some_and(|a| a.is_in_ground())
                {
                    self.collect(&e);
                    if self.flying.len() == CAP {
                        break;
                    }
                }
            }
        }
        for (i, f) in self.flying.iter_mut().enumerate() {
            if let Some(e) = f.body.upgrade() {
                let phase = i as f64 * std::f64::consts::TAU / CAP as f64 + age as f64 * 0.07;
                let dest = perch + DVec3::new(phase.cos() * 0.85, 0.5, phase.sin() * 0.85);
                f.last = e.position();
                push(e.as_ref(), (dest - f.last).clamp_length_max(1.));
            }
        }
        let down = p.is_crouching();
        !std::mem::replace(&mut self.taps.down, down) && down && !self.flying.is_empty()
    }
}
impl Cast {
    pub(super) fn recall(&mut self, p: &Arc<Player>, w: &Arc<World>, book: &PowerBook, now: u64) {
        let q = &mut self.quiver;
        if self.age == 0 {
            q.taps.down = p.is_crouching();
            if self.id == 17 {
                self.end += DVec3::Y * 0.25 - self.aim * 0.45;
                self.echoes
                    .body(w, self.end, &vanilla_entities::PARROT, true);
                report(p, "Roost · crouch to whistle for collected arrows");
                return;
            }
            report(
                p,
                if self.id == 10 {
                    "Needle Rain · double crouch to recall through a pinned mob"
                } else {
                    "Quiver Recall · double crouch to retrieve your last six shots"
                },
            );
            return;
        }
        if !q.started {
            if self.id == 17 {
                if !q.roost(p, w, self.end, self.age) {
                    return;
                }
            } else {
                if !q.taps.input(self.age, p.is_crouching()) {
                    return;
                }
                let arrows = book
                    .quivers
                    .lock()
                    .get(&p.uuid())
                    .map(|h| h.0.iter().filter_map(Weak::upgrade).collect::<Vec<_>>())
                    .unwrap_or_default();
                for e in arrows {
                    if e.is_removed()
                        || e.no_physics()
                        || e.projectile_owner_uuid() != Some(p.uuid())
                        || !e.level().is_some_and(|l| Arc::ptr_eq(&l, w))
                    {
                        continue;
                    }
                    q.collect(&e);
                }
            }
            if q.flying.is_empty() {
                report(p, "No shots to recall · fire and double crouch again");
                return;
            }
            self.duration = self.age + RETURN_WINDOW;
            q.started = true;
            let mut cue = format!("recall {} {}", p.id(), self.id);
            for f in &q.flying {
                let v = f.last;
                let _ = write!(cue, " {:.2} {:.2} {:.2}", v.x, v.y, v.z);
            }
            for viewer in super::allies(w, p.position(), super::FX_RANGE) {
                viewer.send_packet(super::message(&cue));
            }
            report(p, &format!("Recalling {} arrows", q.flying.len()));
        }
        let dest = p.position() + DVec3::Y * 0.95;
        q.flying.retain_mut(|f| {
            let Some(e) = f.body.upgrade().filter(|e| !e.is_removed()) else {
                return false;
            };
            let Some(arrow) = e.as_abstract_arrow() else {
                return false;
            };
            let at = e.position();
            let delta = dest - at;
            if self.id != 17 {
                for mob in nearby(w, at, 3.) {
                    if mob.as_living_entity().is_none()
                        || f.struck.contains(&mob.id())
                        || !crosses(
                            f.last,
                            at,
                            mob.position() + DVec3::Y * mob.get_eye_height() * 0.5,
                            1.05,
                        )
                    {
                        continue;
                    }
                    f.struck.push(mob.id());
                    if self.id == 10
                        && !f.split
                        && book
                            .pins
                            .lock()
                            .get(&mob.id())
                            .is_some_and(|end| *end > now)
                    {
                        let forward = (mob.position() - p.position())
                            .with_y(0.)
                            .try_normalize()
                            .unwrap_or(p.look_angle());
                        q.fragments +=
                            split(p, w, mob.position() + DVec3::Y + forward * 0.9, forward);
                        let v = mob.position() + DVec3::Y;
                        let cue = format!("fx Archer 10 -1 {:.2} {:.2} {:.2} 8", v.x, v.y, v.z);
                        for viewer in super::allies(w, v, super::FX_RANGE) {
                            viewer.send_packet(super::message(&cue));
                        }
                        f.split = true;
                    }
                    hit(p, w, mob.as_ref(), 5.);
                }
            }
            f.last = at;
            if delta.length() < 0.8 && arrow.shake_time() <= 0 {
                arrow.arrow_player_touch(p);
                if e.is_removed() {
                    q.returned += 1;
                }
                return false;
            }
            push(e.as_ref(), delta.clamp_length_max(SPEED));
            true
        });
        if q.flying.is_empty() || self.age >= self.duration {
            if self.id == 10 {
                report(
                    p,
                    &format!("{} returned · {} fragments", q.returned, q.fragments),
                );
            } else {
                report(p, &format!("{} arrows returned", q.returned));
            }
            self.duration = self.age;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn double_tap_requires_release_and_expires() {
        let mut t = DoubleTap::default();
        assert!(!t.input(1, true));
        assert!(!t.input(2, true));
        assert!(!t.input(3, false));
        assert!(!t.input(20, true));
        assert!(!t.input(21, false));
        assert!(t.input(23, true));
        assert!(!t.input(24, true));
    }
    #[test]
    fn recall_checks_the_swept_segment() {
        assert!(crosses(DVec3::ZERO, DVec3::X * 1.5, DVec3::X * 0.75, 0.2));
        assert!(!crosses(DVec3::ZERO, DVec3::X * 1.5, -DVec3::X, 0.2));
        assert!(!crosses(DVec3::ZERO, DVec3::X * 1.5, DVec3::X * 2., 0.2));
    }
}
