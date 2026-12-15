//! Per-archer marks stay attached to the struck entity, including across blinks.
use super::{
    Arc, Archer, Cast, DVec3, Entity, Player, PowerBook, SECOND, SharedEntity, Weak, World, effect,
    push, shared::report,
};
use steel_registry::vanilla_blocks;

const MARK_DURATION: u64 = 60 * SECOND;
const TETHER: u64 = 5 * SECOND;
const MAX_TRAIL: usize = 48;
#[derive(Default)]
pub(super) struct Marks(Vec<(Weak<dyn Entity>, u64)>);
impl Marks {
    pub(super) fn live(&mut self, now: u64) -> bool {
        self.0.retain(|(e, until)| {
            *until > now && e.upgrade().is_some_and(|m| m.is_alive() && !m.is_removed())
        });
        !self.0.is_empty()
    }
    fn add(&mut self, mob: &SharedEntity, now: u64) {
        self.0.retain(|(m, _)| !m.ptr_eq(&Arc::downgrade(mob)));
        self.0.insert(0, (Arc::downgrade(mob), now + MARK_DURATION));
        self.0.truncate(2);
    }
}

struct Track {
    arrow: Weak<dyn Entity>,
    last: DVec3,
    target: Option<Weak<dyn Entity>>,
}

#[derive(Default)]
pub(super) struct Aim {
    tracks: Vec<Track>,
    pair: Option<[Weak<dyn Entity>; 2]>,
    guided: bool,
    dots: usize,
}

impl PowerBook {
    pub(crate) fn arrow_mark(&self, p: &Player, target: &SharedEntity) {
        if !target.is_enemy() && !target.is_monster() {
            return;
        }
        if !self.running.lock().iter().any(|c| {
            c.class == Archer
                && matches!(c.id, 0 | 5 | 9)
                && c.owner.upgrade().is_some_and(|pl| pl.id() == p.id())
        }) {
            return;
        }
        if let Some(l) = target.as_living_entity()
            && target.is_alive()
        {
            self.marks
                .lock()
                .entry(p.uuid())
                .or_default()
                .add(target, p.server().current_tick());
            effect(l, effect::GLOWING, MARK_DURATION as i32, 0);
            report(p, "Marked · 60s");
        }
    }
    pub(super) fn marked(&self, p: &Player, now: u64) -> Vec<SharedEntity> {
        let mut marks = self.marks.lock();
        let Some(m) = marks.get_mut(&p.uuid()) else {
            return vec![];
        };
        m.live(now);
        m.0.iter()
            .filter_map(|(e, _)| e.upgrade())
            .filter(|e| e.level().is_some_and(|w| Arc::ptr_eq(&w, &p.get_world())))
            .collect()
    }
}

fn between(from: DVec3, to: DVec3, a: DVec3, b: DVec3) -> bool {
    let axis = (b - a).with_y(0.);
    let normal = axis.cross(DVec3::Y);
    let denom = (to - from).dot(normal);
    if denom.abs() < 1e-7 {
        return false;
    }
    let along = (a - from).dot(normal) / denom;
    if !(0.0..=1.0).contains(&along) {
        return false;
    }
    let hit = from + (to - from) * along;
    let fraction = (hit - a).dot(axis) / axis.length_squared();
    (0.03..0.97).contains(&fraction) && (hit.y - (a.y + (b.y - a.y) * fraction)).abs() <= 1.5
}
fn chest(mob: &dyn Entity) -> DVec3 {
    mob.position() + DVec3::Y * mob.get_eye_height() * 0.7
}
impl Cast {
    pub(super) fn follow_arrow(&mut self, book: &PowerBook, p: &Player, arrow: &SharedEntity) {
        if self.class != Archer
            || !matches!(self.id, 0 | 5 | 9)
            || self.tracking.guided
            || self.tracking.pair.is_some()
            || self.tracking.tracks.len() >= 8
            || !self.owner.upgrade().is_some_and(|pl| pl.id() == p.id())
        {
            return;
        }
        let target = if self.id == 9 {
            let Some(mob) = book.marked(p, p.server().current_tick()).into_iter().next() else {
                return;
            };
            self.tracking.guided = true;
            report(p, "Dead Reckoning · tracking target");
            Some(Arc::downgrade(&mob))
        } else {
            None
        };
        self.tracking.tracks.push(Track {
            arrow: Arc::downgrade(arrow),
            last: arrow.position(),
            target,
        });
    }
    pub(super) fn tracking(&mut self, p: &Arc<Player>, w: &Arc<World>, book: &PowerBook, now: u64) {
        if self.age == 0 {
            report(
                p,
                match self.id {
                    0 => "Trail Mark · fire arrows to paint a trail",
                    5 => "Thread the Gap · mark two enemies, fire between them",
                    _ => "Dead Reckoning · hit a mob to mark it, then fire again",
                },
            );
        }
        if let Some([a, b]) = &self.tracking.pair {
            let (Some(a), Some(b)) = (a.upgrade(), b.upgrade()) else {
                self.duration = self.age;
                return;
            };
            if [&a, &b]
                .iter()
                .any(|e| !e.is_alive() || !e.level().is_some_and(|l| Arc::ptr_eq(w, &l)))
            {
                self.duration = self.age;
                return;
            }
            let gap = b.position() - a.position();
            if gap.length_squared() > 2.25 {
                let pull = gap.normalize_or_zero() * 0.36;
                push(a.as_ref(), pull);
                push(b.as_ref(), -pull);
            }
            if self.age.is_multiple_of(4) {
                let cue = format!("tether {} {} {}", p.id(), a.id(), b.id());
                for viewer in super::allies(w, p.position(), super::FX_RANGE) {
                    viewer.send_packet(super::message(&cue));
                }
            }
            return;
        }
        if self.tracking.tracks.is_empty() {
            return;
        }
        let marks = if self.id == 5 {
            book.marked(p, now)
        } else {
            vec![]
        };
        self.tracking.tracks.retain_mut(|track| {
            let Some(e) = track.arrow.upgrade().filter(|e| {
                !e.is_removed() && !e.no_physics() && e.level().is_some_and(|l| Arc::ptr_eq(w, &l))
            }) else {
                return false;
            };
            let at = e.position();
            let grounded = e.as_abstract_arrow().is_none_or(|a| a.is_in_ground());
            match self.id {
                0 if self.tracking.dots < MAX_TRAIL && at.distance_squared(track.last) > 0.5 => {
                    self.landmark.trail_dot(w, at, &vanilla_blocks::SEA_LANTERN);
                    self.tracking.dots += 1;
                }
                5 if marks.len() == 2
                    && between(
                        track.last,
                        at,
                        chest(marks[0].as_ref()),
                        chest(marks[1].as_ref()),
                    ) =>
                {
                    self.tracking.pair =
                        Some([Arc::downgrade(&marks[0]), Arc::downgrade(&marks[1])]);
                    self.duration = self.age + TETHER;
                    report(p, "Thread the Gap · tethered for 5s");
                    return false;
                }
                9 if !grounded => {
                    let Some(target) =
                        track.target.as_ref().and_then(Weak::upgrade).filter(|m| {
                            m.is_alive() && m.level().is_some_and(|l| Arc::ptr_eq(w, &l))
                        })
                    else {
                        return false;
                    };
                    let delta = chest(target.as_ref()) - at;
                    let v = e.velocity();
                    let direction = v.normalize_or_zero().lerp(
                        delta.normalize_or_zero(),
                        if delta.length_squared() < 36. {
                            0.82
                        } else {
                            0.36
                        },
                    );
                    push(e.as_ref(), direction.normalize_or_zero() * v.length());
                }
                _ => {}
            }
            track.last = at;
            !grounded
        });
        if self.tracking.guided && self.tracking.tracks.is_empty() {
            self.duration = self.age;
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tether_requires_crossing_inside_span_and_height() {
        let a = -DVec3::X * 3.;
        let b = -a;
        assert!(between(-DVec3::Z, DVec3::Z, a, b));
        assert!(!between(-DVec3::Z, -DVec3::Z * 0.1, a, b));
        assert!(!between(
            -DVec3::Z + DVec3::Y * 3.,
            DVec3::Z + DVec3::Y * 3.,
            a,
            b
        ));
        assert!(!between(-DVec3::Z, DVec3::Z, a, a));
    }
}
