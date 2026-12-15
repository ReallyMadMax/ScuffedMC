//! A fuse follows an entity. A blink crosses its target and leaves a physical
//! decoy at the departure point. Firebrand shares measured health loss.
use super::{
    Arc, Cast, DVec3, Entity, FxHashMap, Mage, Player, PowerBook, SECOND, SharedEntity, Weak,
    World, allies, effect, hit, message, nearby, push, shared::report, techniques,
};
use crate::entity::RemovalReason;
use std::fmt::Write as _;
use steel_registry::vanilla_entities;
use steel_utils::BlockPos;

const FUSE: u64 = 8 * SECOND;
const SMALL: f64 = 5.;
const MAX_LINKS: usize = 8;
const MAX_BLINKS: usize = 4;
const RANGE: f64 = 18.;

#[derive(Default)]
pub(super) struct Fire {
    fuse: Option<(i32, f64)>,
    pub(super) sun_spent: bool,
    down: bool,
    next: u64,
    afterimages: Vec<(Weak<dyn Entity>, DVec3, f32)>,
    health: FxHashMap<i32, f32>,
    loop_path: Option<(DVec3, DVec3)>,
}

pub(super) fn trace(w: &World, id: u8, a: DVec3, b: DVec3, r: f64) {
    let cue = format!(
        "ember {id} {:.2} {:.2} {:.2} {:.2} {:.2} {:.2} {r}",
        a.x, a.y, a.z, b.x, b.y, b.z
    );
    for v in allies(w, a, super::FX_RANGE) {
        v.send_packet(message(&cue));
    }
}
fn blast(p: &Arc<Player>, w: &World, at: DVec3, r: f64) {
    trace(w, 13, at, at, r);
    let mut count = 0;
    for e in nearby(w, at, r) {
        if e.as_living_entity().is_none() {
            continue;
        }
        e.ignite_for_ticks(160);
        hit(p, w, e.as_ref(), 16.);
        push(
            e.as_ref(),
            (e.position() - at).normalize_or_zero() * 0.85 + DVec3::Y * 0.4,
        );
        count += 1;
    }
    report(p, &format!("Fire burst · {count} caught · {r} blocks"));
}

impl PowerBook {
    fn take_fuse(&self, p: &Player, id: i32) -> Option<f64> {
        for c in self.running.lock().iter_mut() {
            if c.class != Mage || !c.owner.upgrade().is_some_and(|o| o.id() == p.id()) {
                continue;
            }
            if c.fire.fuse.is_some_and(|(target, _)| target == id) {
                return c.fire.fuse.take().map(|(_, r)| r);
            }
            if c.id == 23
                && let Some(i) = c.seen.iter().position(|&n| n == id)
            {
                c.seen.swap_remove(i);
                c.fire.sun_spent = c.seen.is_empty();
                return Some(7.);
            }
        }
        None
    }
}

fn choose(cast: &Cast, p: &Player, w: &World, burning: bool, skip: &[i32]) -> Option<SharedEntity> {
    if let Some(at) = cast.anchor {
        return nearby(w, at, RANGE).into_iter().find(|e| {
            e.as_living_entity().is_some()
                && (!burning || e.is_on_fire())
                && !skip.contains(&e.id())
        });
    }
    let (eye, aim) = if cast.replayed && cast.age == 0 {
        (cast.origin, cast.aim)
    } else {
        (p.position() + DVec3::Y * p.get_eye_height(), p.look_angle())
    };
    nearby(w, eye, RANGE)
        .into_iter()
        .filter(|e| {
            e.as_living_entity().is_some()
                && (!burning || e.is_on_fire())
                && !skip.contains(&e.id())
        })
        .filter_map(|e| {
            let v = e.position() + DVec3::Y * e.get_eye_height() * 0.75 - eye;
            let dot = v.normalize_or_zero().dot(aim);
            (dot > 0.6 || v.length_squared() < 9.).then_some((dot - v.length() * 0.005, e))
        })
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, e)| e)
}

impl Cast {
    pub(super) fn fire_magic(&mut self, p: &Arc<Player>, w: &Arc<World>, book: &PowerBook) {
        let down = p.is_crouching();
        let pressed = down && !self.fire.down;
        self.fire.down = down;
        let start = self.age == 0;
        if let Some((id, radius)) = self.fire.fuse {
            if let Some(e) = w.get_entity_by_id(id).filter(|e| e.is_alive()) {
                if self.age >= self.duration {
                    blast(p, w, e.position(), radius);
                } else if self.age.is_multiple_of(10) {
                    let cue = format!("wick {id} {}", self.duration - self.age);
                    for v in allies(w, e.position(), super::FX_RANGE) {
                        v.send_packet(message(&cue));
                    }
                }
            } else {
                self.duration = self.age;
            }
            return;
        }
        if self.id == 20 {
            if start {
                report(p, "Firebrand · burning mobs share half of incoming damage");
            }
            return;
        }
        if self.id == 13 {
            if !start {
                self.duration = self.age;
                return;
            }
            let Some(e) = choose(self, p, w, false, &[]) else {
                report(p, "Wildfire · face a hostile mob within 18 blocks");
                self.duration = 0;
                return;
            };
            let at = e.position();
            trace(w, 4, self.origin, at + DVec3::Y, 1.);
            if let Some(radius) = book.take_fuse(p, e.id()) {
                blast(p, w, at, radius);
                self.duration = 0;
                return;
            }
            e.ignite_for_ticks(200);
            hit(p, w, e.as_ref(), 4.);
            self.fire.fuse = Some((e.id(), SMALL));
            self.duration = FUSE;
            report(p, "Wildfire · cast again on the fuse to detonate");
            return;
        }
        if self.id == 19 && !start {
            self.duration = self.age;
            return;
        }
        if self.id == 27
            && let Some((from, to)) = self.fire.loop_path
        {
            if self.age.is_multiple_of(10) {
                trace(w, 27, from, from, 1.);
            }
            if pressed && p.position().distance_squared(from) <= 9. && techniques::blink(p, to) {
                trace(w, 15, from, to, 1.);
                report(p, "Ember Loop · blink replayed");
                self.duration = self.age;
            }
            return;
        }
        if self.id == 15 {
            self.fire.afterimages.retain(|(weak, at, hp)| {
                if let Some(body) = weak.upgrade().filter(|e| !e.is_removed()) {
                    if body
                        .as_living_entity()
                        .is_some_and(|l| l.get_health() >= *hp)
                    {
                        if self.age.is_multiple_of(10) {
                            for mob in nearby(w, *at, 8.) {
                                if let Some(m) = mob.as_mob() {
                                    m.set_target(Some(&body));
                                }
                            }
                        }
                        return true;
                    }
                    body.set_removed(RemovalReason::Discarded);
                }
                blast(p, w, *at, SMALL);
                false
            });
        }
        if !start && (!pressed || self.age < self.fire.next || self.seen.len() >= MAX_BLINKS) {
            return;
        }
        let Some(e) = choose(self, p, w, true, &self.seen) else {
            if start {
                report(p, "Face a burning mob · use Wildfire first");
            }
            if self.id == 19 {
                self.duration = 0;
            }
            return;
        };
        let from = self.anchor.unwrap_or_else(|| p.position());
        let at = e.position();
        let dir = (at - from).with_y(0.).normalize_or_zero();
        let Some(to) = [1.6, 1., 0.65]
            .into_iter()
            .map(|d| at + dir * d)
            .find(|v| w.is_loaded(BlockPos::from(*v)) && techniques::blink(p, *v))
        else {
            report(p, "Blink · landing obstructed");
            return;
        };
        self.seen.push(e.id());
        self.fire.next = self.age + 10;
        trace(w, self.id, from, to, 1.);
        effect(p.as_ref(), effect::FIRE_RESISTANCE, 60, 0);
        match self.id {
            15 => {
                if let Some(body) = self.echoes.decoy(w, from, &vanilla_entities::BLAZE) {
                    let hp = body.as_living_entity().map_or(20., |l| l.get_health());
                    self.fire
                        .afterimages
                        .push((Arc::downgrade(&body), from, hp));
                }
                report(p, "Firewalk · crouch facing another burning mob to chain");
            }
            16 => {
                for center in [from, to] {
                    for enemy in nearby(w, center, 6.) {
                        if let Some(l) = enemy.as_living_entity() {
                            effect(l, effect::BLINDNESS, 80, 0);
                            effect(l, effect::SLOWNESS, 60, 4);
                            if let Some(m) = enemy.as_mob() {
                                m.set_target(None);
                            }
                        }
                    }
                }
                report(p, "Ash Cloud · enemies blinded at both ends");
            }
            19 => {
                let r = book.take_fuse(p, e.id()).unwrap_or(SMALL) * 2.;
                let r = r.min(14.);
                self.fire.fuse = Some((e.id(), r));
                self.duration = FUSE;
                e.ignite_for_ticks(200);
                report(p, &format!("Solar Flare · 8s fuse · {r} block radius"));
            }
            27 => {
                self.fire.loop_path = Some((from, to));
                report(p, "Ember Loop · return to the ember and crouch to replay");
            }
            _ => {}
        }
    }
}

// Read every link before dealing damage, then take all baselines together.
// Two casters tethering the same enemies cannot feed each other's damage back.
pub(super) fn share_damage(casts: &mut [Cast]) {
    let mut links = Vec::new();
    let mut hits = FxHashMap::default();
    for cast in casts.iter_mut().filter(|c| c.class == Mage && c.id == 20) {
        let (Some(p), Some(w)) = (cast.owner.upgrade(), cast.level.upgrade()) else {
            continue;
        };
        let connected = nearby(&w, cast.anchor.unwrap_or_else(|| p.position()), RANGE)
            .into_iter()
            .filter(|e| e.is_on_fire() && e.as_living_entity().is_some())
            .take(MAX_LINKS)
            .collect::<Vec<_>>();
        let lost = connected
            .iter()
            .map(|e| {
                let hp = e.as_living_entity().map_or(0., |l| l.get_health());
                (cast.fire.health.get(&e.id()).copied().unwrap_or(hp) - hp).max(0.)
            })
            .collect::<Vec<_>>();
        let total = lost.iter().sum::<f32>();
        let mut cue = String::from("firelinks");
        for (e, own) in connected.iter().zip(lost) {
            let _ = write!(cue, " {}", e.id());
            let amount = (total - own) * 0.5;
            if amount > 0. {
                let entry = hits
                    .entry(e.id())
                    .or_insert_with(|| (Arc::clone(&p), Arc::clone(&w), Arc::clone(e), amount));
                if amount > entry.3 {
                    *entry = (Arc::clone(&p), Arc::clone(&w), Arc::clone(e), amount);
                }
            }
        }
        if connected.len() > 1 && cast.age.is_multiple_of(5) {
            for v in allies(&w, p.position(), super::FX_RANGE) {
                v.send_packet(message(&cue));
            }
        }
        links.push((&mut cast.fire.health, connected));
    }
    for (_, (p, w, e, amount)) in hits {
        hit(&p, &w, e.as_ref(), amount);
    }
    for (health, connected) in links {
        health.clear();
        for e in connected {
            if let Some(l) = e.as_living_entity() {
                health.insert(e.id(), l.get_health());
            }
        }
    }
}
