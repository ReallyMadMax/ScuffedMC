//! Bow and impact triggers for the Archer tree.
use super::{
    Arc, Archer, Cast, DVec3, Entity, LivingEntity, Player, PowerBook, SECOND, World, allies,
    effect, nearby, push,
    shared::{mark, report},
};
use crate::behavior::items::BowItem;
use steel_registry::{vanilla_blocks, vanilla_items};
use steel_utils::BlockPos;

const JUMP_GRACE: u64 = 5;
#[derive(Default)]
pub(super) struct Shot {
    impact: Option<DVec3>,
    release: Option<u64>,
    pub(super) launched: bool,
}

impl PowerBook {
    pub(crate) fn arrow_contact(&self, p: &Player, at: DVec3, normal: Option<DVec3>) {
        for c in self.running.lock().iter_mut() {
            if c.class == Archer
                && (if normal.is_none() {
                    c.id == 4
                } else {
                    matches!(c.id, 1 | 6 | 7)
                })
                && !c.shot.launched
                && c.shot.impact.is_none()
                && c.owner.upgrade().is_some_and(|a| a.id() == p.id())
                && c.level
                    .upgrade()
                    .is_some_and(|w| Arc::ptr_eq(&w, &p.get_world()))
            {
                c.shot.impact = Some(if c.id == 6 {
                    at + normal.unwrap_or_default() * 0.17
                } else {
                    at
                });
            }
        }
    }
}
impl Cast {
    fn signal(&self, w: &World, at: DVec3, ticks: u64) {
        let cue = format!(
            "fx Archer {} -1 {:.2} {:.2} {:.2} {ticks}",
            self.id, at.x, at.y, at.z
        );
        for viewer in allies(w, at, super::FX_RANGE) {
            viewer.send_packet(super::message(&cue));
        }
    }

    pub(super) fn full_draw_release(&mut self, p: &Player) {
        if self.class == Archer
            && matches!(self.id, 3 | 12)
            && !self.shot.launched
            && self.owner.upgrade().is_some_and(|a| a.id() == p.id())
        {
            self.shot.release = Some(self.age);
        }
    }
    pub(super) fn archery(&mut self, p: &Arc<Player>, w: &Arc<World>, book: &PowerBook, now: u64) {
        if self.age == 0 {
            report(
                p,
                match self.id {
                    1 => "Brambles · shoot the ground beside a hostile mob",
                    3 => "Windstep · jump as you release a full draw",
                    4 => "Echo Ping · ring a bell",
                    6 => "Firefly · shoot a surface, crouch nearby to retrieve",
                    7 => "Gale Force · shoot the ground underfoot",
                    8 => "Featherfall · hold a full draw while falling",
                    _ => "Slipstream · jump on a full shot to leave an updraft",
                },
            );
        }
        let here = p.position();
        if let Some(at) = self.shot.impact.take() {
            match self.id {
                1 => {
                    for mob in nearby(w, at, 1.6) {
                        if let Some(l) = mob.as_living_entity() {
                            effect(l, effect::SLOWNESS, 40, 10);
                            push(mob.as_ref(), DVec3::ZERO);
                            self.seen.push(mob.id());
                            book.pins.lock().insert(mob.id(), now + 2 * SECOND);
                        }
                    }
                    if !self.seen.is_empty() {
                        self.shot.launched = true;
                        self.duration = self.age + 2 * SECOND;
                        report(p, "Brambles · pinned for 2s");
                    }
                }
                4 => {
                    self.signal(w, at, 24);
                    let mut count = 0;
                    for mob in nearby(w, at, 24.) {
                        if let Some(l) = mob.as_living_entity() {
                            effect(l, effect::GLOWING, 10 * SECOND as i32, 0);
                            count += 1;
                        }
                    }
                    report(p, &format!("Echo Ping · {count} enemies revealed"));
                    self.duration = self.age;
                }
                6 => {
                    self.end = at;
                    self.landmark.part(
                        w,
                        at - DVec3::splat(0.15),
                        &vanilla_blocks::SHROOMLIGHT,
                        glam::Vec3::splat(0.3),
                    );
                    self.shot.launched = true;
                    self.duration = self.age + 60 * SECOND;
                    report(p, "Firefly · crouch within 3 blocks to retrieve");
                }
                7 if here.distance_squared(at) <= 4. && at.y <= here.y + 0.25 => {
                    self.signal(w, here, 25);
                    push(p.as_ref(), DVec3::Y * 1.35);
                    p.reset_fall_distance();
                    effect(p.as_ref(), effect::SLOW_FALLING, 100, 0);
                    self.duration = self.age;
                }
                _ => {}
            }
        }
        match self.id {
            1 if self.shot.launched && self.age < self.duration => {
                w.entity_manager()
                    .stasis
                    .write()
                    .extend(self.seen.iter().copied());
            }
            3 | 12 => {
                let input = p.last_client_input();
                if !self.shot.launched
                    && self
                        .shot
                        .release
                        .is_some_and(|t| self.age <= t + JUMP_GRACE)
                    && (input.jump() || !p.on_ground() && p.velocity().y > 0.)
                    && !p.is_passenger()
                {
                    let sign = if input.left_intent() > 0. { -1. } else { 1. };
                    let side = p.look_angle().cross(DVec3::Y).normalize_or_zero();
                    self.origin = here;
                    self.signal(w, here, if self.id == 12 { 4 * SECOND } else { 12 });
                    push(p.as_ref(), side * sign * 0.88 + DVec3::Y * 0.32);
                    self.shot.launched = true;
                    self.duration = self.age + if self.id == 12 { 4 * SECOND } else { 0 };
                    report(
                        p,
                        if self.id == 12 {
                            "Slipstream · updraft for 4s"
                        } else {
                            "Windstep · dash"
                        },
                    );
                }
                if self.shot.launched && self.id == 12 {
                    for a in allies(w, self.origin, 4.) {
                        if a.id() != p.id() && !a.is_passenger() && !self.seen.contains(&a.id()) {
                            push(a.as_ref(), DVec3::Y * 1.1);
                            effect(a.as_ref(), effect::SLOW_FALLING, 80, 0);
                            self.seen.push(a.id());
                        }
                    }
                }
            }
            6 if self.shot.launched => {
                let pos = BlockPos::from(self.end);
                if p.is_crouching() && here.distance_squared(self.end) <= 9. {
                    self.duration = self.age;
                    if let Some(timers) = book.timers.lock().get_mut(&p.uuid()) {
                        timers.ready.remove(&6);
                    }
                    p.send_packet(super::message("cool 6 0"));
                    report(p, "Firefly · retrieved and ready");
                }
                let left = self.duration.saturating_sub(self.age);
                if left.is_multiple_of(SECOND) {
                    if left > 0 {
                        mark(p, pos);
                    }
                    // Short leases also clean up when a caster disconnects mid-cast.
                    let cue = format!(
                        "firefly {} {} {} {} {}",
                        p.id(),
                        pos.x(),
                        pos.y(),
                        pos.z(),
                        left.min(2 * SECOND)
                    );
                    for viewer in allies(w, self.end, super::FX_RANGE) {
                        viewer.send_packet(super::message(&cue));
                    }
                }
            }
            8 if !p.on_ground()
                && p.fall_distance() > 0.
                && p.living_base().active_item_use().is_some_and(|u| {
                    *u.item() == *vanilla_items::BOW && BowItem::fully_drawn(u.remaining_ticks())
                }) =>
            {
                p.reset_fall_distance();
                effect(p.as_ref(), effect::SLOW_FALLING, 60, 0);
                self.signal(w, here, 18);
                report(p, "Featherfall · glide for 3s");
                self.duration = self.age;
            }
            _ => {}
        }
    }
}

impl Cast {
    pub(super) fn horizon(&mut self, p: &Arc<Player>, w: &Arc<World>, book: &PowerBook, now: u64) {
        const DRAW: u64 = 3 * SECOND;
        if self.age == 0 {
            report(p, "Horizon Splitter · draw and hold a bow for 3s");
            return;
        }
        let drawing = p
            .living_base()
            .active_item_use()
            .is_some_and(|u| *u.item() == *vanilla_items::BOW);
        let cooldown = |ticks: u64| {
            if let Some(timer) = book.timers.lock().get_mut(&p.uuid()) {
                timer.ready.insert(23, now + ticks);
            }
            p.send_packet(super::message(&format!("cool 23 {ticks}")));
        };
        if !drawing {
            if self.shot.launched || self.age >= self.duration {
                self.duration = self.age;
                cooldown(SECOND);
                report(p, "Horizon Splitter · draw cancelled");
            }
            return;
        }
        self.origin = p.position() + DVec3::Y * p.get_eye_height();
        self.aim = p.look_angle();
        if !self.shot.launched {
            self.shot.launched = true;
            self.duration = self.age + DRAW;
            self.emit(p, w);
            cooldown(DRAW + 5 * SECOND);
        }
        if self.age < self.duration {
            let left = self.duration - self.age;
            if left.is_multiple_of(SECOND) {
                report(p, &format!("Horizon Splitter · {}s", left / SECOND));
            }
            return;
        }
        p.stop_using_item();
        let to = self.origin + self.aim * 128.;
        let from = self.origin;
        let cue = format!(
            "horizon {:.3} {:.3} {:.3} {:.3} {:.3} {:.3}",
            from.x, from.y, from.z, to.x, to.y, to.z
        );
        for viewer in allies(w, (from + to) * 0.5, super::FX_RANGE + 64.) {
            viewer.send_packet(super::message(&cue));
        }
        let bounds = super::WorldAabb::new(
            self.origin.x,
            self.origin.y,
            self.origin.z,
            to.x,
            to.y,
            to.z,
        )
        .inflate(2.);
        let mut struck = 0;
        for e in w.get_entities_in_aabb_matching(&bounds, |e| e.is_enemy() || e.is_monster()) {
            let offset = e.position() + DVec3::Y * e.get_eye_height() - self.origin;
            let along = offset.dot(self.aim);
            if (0.0..=128.).contains(&along)
                && (offset - self.aim * along).length_squared() < 2.25
                && super::hit(p, w, e.as_ref(), 40.)
            {
                struck += 1;
            }
        }
        report(p, &format!("Horizon Splitter · {struck} struck"));
    }
}
