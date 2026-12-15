//! Spectral arrows are transient sweeps. They pierce terrain without leaving
//! entities or pickups behind. A volley may strike a given hostile only once.
use super::{
    Arc, Cast, ClipBlockShape, ClipFluid, DVec3, Entity, Player, World, WorldAabb, allies, effect,
    hit, message, shared::report,
};
use std::{f64::consts::TAU, fmt::Write as _, sync::atomic::Ordering};

#[derive(Default)]
pub(super) struct Barrage {
    paths: Vec<Flight>,
    stars: Vec<Star>,
}
struct Flight {
    start: DVec3,
    end: DVec3,
}
impl Flight {
    fn segment(&self, beat: u64) -> (DVec3, DVec3) {
        (
            self.start.lerp(self.end, beat as f64 / 10.),
            self.start.lerp(self.end, (beat + 1) as f64 / 10.),
        )
    }
}

pub(super) fn crosses(bounds: WorldAabb, from: DVec3, to: DVec3) -> bool {
    let mut enter = 0_f64;
    let mut exit = 1_f64;
    let delta = to - from;
    for axis in 0..3 {
        let low = bounds.min_corner()[axis] - from[axis];
        let high = bounds.max_corner()[axis] - from[axis];
        if delta[axis].abs() < 1e-9 {
            if low > 0. || high < 0. {
                return false;
            }
        } else {
            let a = low / delta[axis];
            let b = high / delta[axis];
            enter = enter.max(a.min(b));
            exit = exit.min(a.max(b));
            if enter > exit {
                return false;
            }
        }
    }
    true
}

pub(super) fn hostile(e: &dyn Entity) -> bool {
    (e.is_enemy() || e.is_monster())
        && e.is_alive()
        && !e.base().temporary_summon.load(Ordering::Relaxed)
}

// The client uses the same concentric ranks and launch angle.
fn launch(at: DVec3, i: usize, phase: f64) -> DVec3 {
    let row = (i / 20) as f64;
    let angle = TAU * ((i % 20) as f64 + row * 0.5) / 20. + phase;
    at + DVec3::new(angle.sin(), 0., angle.cos()) * (8. + row * 1.95) + DVec3::Y * (6. + row * 2.1)
}

impl Cast {
    pub(super) fn volley(&mut self, p: &Arc<Player>, w: &World) {
        let crown = self.id == 26;
        let eye = p.position() + DVec3::Y * p.get_eye_height();
        let at = if crown {
            p.position()
        } else {
            w.clip(
                eye,
                eye + p.look_angle() * 48.,
                ClipBlockShape::Collider,
                ClipFluid::None,
            )
            .location
        };
        let radius = if crown { 32. } else { 16. };
        let count = if crown {
            100 + self.recruits as usize
        } else {
            60
        };
        let area = WorldAabb::of_size(at, radius * 2., 96., radius * 2.);
        let mut targets = w.get_entities_in_aabb_matching(&area, |e| {
            let delta = e.position() - at;
            hostile(e) && delta.x * delta.x + delta.z * delta.z <= radius * radius
        });
        targets.sort_unstable_by_key(|e| e.id());
        if targets.len() > count {
            let offset = (self.age as usize / 10 * count) % targets.len();
            targets.rotate_left(offset);
        }
        self.seen.clear();
        let paths = &mut self.barrage.paths;
        paths.clear();
        let phase = self.age as f64 * 0.004;
        for i in 0..count {
            let end = if let Some(e) = targets.get(i) {
                if let Some(l) = e.as_living_entity() {
                    effect(l, effect::GLOWING, 40, 0);
                }
                e.bounding_box().center()
            } else {
                let angle = phase * 8. + i as f64 * 2.399963229728653;
                let r = radius * ((i as f64 + 0.5) / count as f64).sqrt();
                at + DVec3::new(angle.sin() * r, 0., angle.cos() * r)
            };
            let start = launch(at, i, phase);
            paths.push(Flight { start, end });
        }
        // Keep each message below Fabric's 2048-character payload string limit.
        let viewers = allies(w, p.position(), 96.);
        for (batch, part) in paths.chunks(48).enumerate() {
            let mut packet = format!(
                "volley {} {} {count} {:.3} {:.3} {:.3} {phase:.3} {}",
                p.id(),
                self.id,
                at.x,
                at.y,
                at.z,
                batch * 48
            );
            for arrow in part {
                let offset = ((arrow.end - at) * 256.).round().as_ivec3();
                let _ = write!(packet, " {} {} {}", offset.x, offset.y, offset.z);
            }
            for viewer in &viewers {
                viewer.send_packet(message(&packet));
            }
        }
    }
    pub(super) fn advance_volley(&mut self, p: &Arc<Player>, w: &World) {
        let beat = (self.age - 1) % 10;
        let paths = &self.barrage.paths;
        if paths.is_empty() {
            return;
        }
        let mut low = DVec3::splat(f64::INFINITY);
        let mut high = -low;
        for arrow in paths {
            let (a, b) = arrow.segment(beat);
            low = low.min(a).min(b);
            high = high.max(a).max(b);
        }
        let area = WorldAabb::new(low.x, low.y, low.z, high.x, high.y, high.z).inflate(0.35);
        let mut kills = 0;
        let crown = self.id == 26;
        for e in w.get_entities_in_aabb_matching(&area, hostile) {
            if self.seen.contains(&e.id()) {
                continue;
            }
            let bounds = e.bounding_box().inflate(0.35);
            if !paths.iter().any(|arrow| {
                let (a, b) = arrow.segment(beat);
                crosses(bounds, a, b)
            }) {
                continue;
            }
            self.seen.push(e.id());
            let damage = if crown {
                14. + self.recruits as f32 * 0.14
            } else {
                8.
            };
            if hit(p, w, e.as_ref(), damage) && !e.is_alive() {
                kills += 1;
            }
        }
        if crown && kills > 0 {
            self.recruits += kills;
            report(
                p,
                &format!("The Wild Sky · {} archers · +{kills}", 100 + self.recruits),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn piercing_segments_hit_each_crossed_box_but_miss_dodges() {
        let shot = Flight {
            start: DVec3::Y * 20.,
            end: DVec3::ZERO,
        };
        for y in [1., 11., 19.] {
            let target = WorldAabb::of_size(DVec3::Y * y, 0.6, 1.8, 0.6);
            let mut hits = 0;
            for beat in 0..10 {
                let (a, b) = shot.segment(beat);
                if crosses(target, a, b) {
                    hits += 1;
                }
                assert!(!crosses(target, a + DVec3::X, b + DVec3::X));
            }
            assert_eq!(hits, 1);
        }
    }
    #[test]
    fn diagonal_segments_only_intersect_inside_their_tick() {
        let bounds = WorldAabb::of_size(DVec3::ZERO, 1., 1., 1.);
        assert!(crosses(bounds, DVec3::ONE, -DVec3::ONE));
        assert!(!crosses(bounds, DVec3::ONE, DVec3::splat(0.6)));
        assert!(!crosses(
            bounds,
            DVec3::new(-2., 0., 0.),
            DVec3::new(0., 2., 0.)
        ));
    }
}

// A homing column begins above the terrain. Its last five ticks descend 25 blocks.
// No block clip is performed, so a roof cannot intercept a marked shot.
struct Star {
    target: i32,
    tip: DVec3,
    due: u64,
    damage: f32,
}
impl Cast {
    pub(super) fn starfall(
        &mut self,
        p: &Arc<Player>,
        w: &World,
        book: &super::PowerBook,
        now: u64,
        damage: f32,
    ) {
        let at = self.end;
        let mut targets = w
            .get_entities_in_aabb_matching(&WorldAabb::of_size(at, 48., 48., 48.), |e| {
                hostile(e) && e.position().distance_squared(at) <= 24. * 24.
            });
        for marked in book.marked(p, now) {
            if hostile(marked.as_ref()) && !targets.iter().any(|e| e.id() == marked.id()) {
                targets.push(marked);
            }
        }
        let due = self.age + 6;
        let mut cues = std::collections::BTreeMap::new();
        for e in targets {
            let Some(l) = e.as_living_entity() else {
                continue;
            };
            let center = e.bounding_box().center();
            let tip = center.with_y((f64::from(w.get_max_y()) + 1.).max(center.y + 25.));
            self.barrage.stars.push(Star {
                target: e.id(),
                tip,
                due,
                damage,
            });
            self.duration = self.duration.max(due);
            effect(l, effect::GLOWING, 60, 0);
            for viewer in allies(w, center, 96.) {
                let (_, ids) = cues
                    .entry(viewer.id())
                    .or_insert_with(|| (viewer, Vec::new()));
                ids.push(e.id());
            }
        }
        for (_, (viewer, ids)) in cues {
            for batch in ids.chunks(96) {
                let mut cue = String::from("starfall");
                for id in batch {
                    let _ = write!(cue, " {id}");
                }
                viewer.send_packet(message(&cue));
            }
        }
    }
    pub(super) fn advance_stars(&mut self, p: &Arc<Player>, w: &World) {
        self.barrage.stars.retain_mut(|star| {
            let Some(e) = w.get_entity_by_id(star.target) else {
                return false;
            };
            if !hostile(e.as_ref()) {
                return false;
            }
            let left = star.due.saturating_sub(self.age);
            if left == 6 {
                return true;
            }
            let bounds = e.bounding_box();
            let next = bounds.center() + DVec3::Y * (left * left) as f64;
            if crosses(bounds, star.tip, next) {
                hit(p, w, e.as_ref(), star.damage);
                return false;
            }
            star.tip = next;
            left > 0
        });
    }
}
