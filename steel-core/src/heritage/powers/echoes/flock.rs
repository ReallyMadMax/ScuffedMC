//! Arrow-hatched birds, player exchanges and carrying a hostile to a landing mark.
use super::super::push;
use super::{
    Arc, Archer, Cast, DVec3, Entity, LivingEntity, Player, PowerBook, RemovalReason, SECOND,
    World, effect, hit, mobs, nearby, report, techniques,
};
use steel_registry::vanilla_items;
use steel_utils::BlockPos;

const FLOCK_CAP: usize = 3;
const HOVER: u64 = 4 * SECOND;
const LIFT: f64 = 11.;
#[derive(Default)]
pub(super) struct Flock {
    eggs: Vec<i32>,
    target: Option<i32>,
    trigger: Option<u64>,
    exchange: bool,
    charged: bool,
}
impl PowerBook {
    pub(crate) fn hatch(&self, p: &Player, arrow: i32) {
        for c in self.running.lock().iter_mut() {
            if c.class == Archer
                && c.id == 14
                && c.owner.upgrade().is_some_and(|o| o.id() == p.id())
                && c.echoes.flock.target.is_none()
                && c.echoes.bodies.len() + c.echoes.flock.eggs.len() < FLOCK_CAP
            {
                c.echoes.flock.eggs.push(arrow);
            }
        }
    }
    pub(crate) fn shoot_bird(&self, p: &Player, id: i32) -> bool {
        for c in self.running.lock().iter_mut() {
            if c.class == Archer
                && matches!(c.id, 18 | 22)
                && c.owner.upgrade().is_some_and(|o| o.id() == p.id())
                && c.echoes.flock.trigger.is_none()
                && c.echoes
                    .bodies
                    .iter()
                    .any(|b| b.upgrade().is_some_and(|e| e.id() == id))
            {
                c.echoes.flock.exchange = true;
                return true;
            }
        }
        false
    }
    pub(crate) fn tailwind(&self, p: &Player) -> bool {
        for c in self.running.lock().iter_mut() {
            if c.class == Archer
                && c.id == 22
                && c.echoes.flock.charged
                && c.owner.upgrade().is_some_and(|o| o.id() == p.id())
                && c.level
                    .upgrade()
                    .is_some_and(|w| Arc::ptr_eq(&w, &p.get_world()))
            {
                c.echoes.flock.charged = false;
                report(p, "Tailwind · full draw");
                return true;
            }
        }
        false
    }
}
impl Cast {
    pub(in crate::heritage::powers) fn command_flock(&mut self, id: i32) {
        if !self.echoes.bodies.is_empty() && self.echoes.flock.target.is_none() {
            self.echoes.flock.target = Some(id);
            self.echoes.flock.trigger = Some(self.age);
        }
    }
    pub(super) fn flockcaller(&mut self, p: &Arc<Player>, w: &Arc<World>) {
        let echo = &mut self.echoes;
        if self.age == 0 {
            report(p, "Flockcaller · plant up to three arrows then hit a mob");
        }
        for id in std::mem::take(&mut echo.flock.eggs) {
            if let Some(e) = w.get_entity_by_id(id)
                && !e.is_removed()
                && e.as_abstract_arrow().is_some_and(|a| a.is_in_ground())
            {
                echo.body(w, e.position() + DVec3::Y * 0.35, &mobs::PARROT, true);
                e.set_removed(RemovalReason::Discarded);
                report(p, &format!("Flockcaller · {}/3 hatched", echo.bodies.len()));
            }
        }
        let target = echo
            .flock
            .target
            .and_then(|id| w.get_entity_by_id(id))
            .filter(|e| e.is_alive() && (e.is_monster() || e.is_enemy()));
        if echo.flock.target.is_some() && target.is_none() {
            self.duration = self.age;
            return;
        }
        let mut diving = 0;
        for (i, bird) in echo.bodies.iter().filter_map(|b| b.upgrade()).enumerate() {
            let a = self.age as f64 * 0.09 + i as f64 * 2.1;
            let dest = target.as_ref().map_or(
                p.position() + DVec3::new(a.cos() * 2., 2.4, a.sin() * 2.),
                |e| e.position() + DVec3::Y,
            );
            let delta = dest - bird.position();
            let _ = bird.try_set_position(
                bird.position() + delta.clamp_length_max(if target.is_some() { 1.65 } else { 0.6 }),
            );
            if delta.length_squared() < 2.25 {
                diving += 1;
            }
        }
        if let Some(target) = target
            && diving > 0
            && echo.flock.trigger.is_some_and(|t| self.age >= t + 11)
        {
            hit(p, w, target.as_ref(), 5. * f32::from(diving as u8));
            report(p, &format!("Flockcaller · {diving} birds struck"));
            self.duration = self.age;
        }
    }

    pub(super) fn skyhook(&mut self, p: &Arc<Player>, w: &Arc<World>) {
        let echo = &mut self.echoes;
        if self.age == 0 {
            let at = self.origin + self.aim * 7. - DVec3::Y * 0.35;
            if !p.is_free(at - p.position()) || self.end.distance(self.origin) < 7. {
                report(p, "Aim into open sky with seven clear blocks");
                self.duration = 0;
                return;
            }
            echo.body(w, at, &mobs::PARROT, true);
            report(p, "Shoot the glowing bird to swap places");
        }
        let Some(bird) = echo.bodies.first().and_then(|b| b.upgrade()) else {
            self.duration = self.age;
            return;
        };
        if echo.flock.exchange {
            echo.flock.exchange = false;
            let from = p.position();
            if !techniques::blink(p, bird.position()) {
                report(p, "Skyhook · landing obstructed");
                return;
            }
            let _ = bird.try_set_position(from);
            echo.flock.trigger = Some(self.age);
            echo.flock.charged = self.id == 22;
            self.duration = self.age + HOVER;
            effect(p.as_ref(), effect::SLOW_FALLING, 100, 0);
            report(
                p,
                if self.id == 22 {
                    "Tailwind · tap the bow for a full shot within 4s"
                } else {
                    "Skyhook · draw your bow to hover for 4s"
                },
            );
        }
        if echo.flock.trigger.is_some()
            && p.living_base()
                .active_item_use()
                .is_some_and(|u| *u.item() == *vanilla_items::BOW)
        {
            push(p.as_ref(), DVec3::ZERO);
            p.reset_fall_distance();
        }
    }
    pub(super) fn raptor(&mut self, p: &Arc<Player>, w: &Arc<World>) {
        let echo = &mut self.echoes;
        if self.age == 0 {
            let Some(mob) = nearby(w, self.end, 16.)
                .into_iter()
                .find(|e| e.as_mob().is_some() && !e.is_passenger() && e.get_eye_height() <= 1.8)
            else {
                report(p, "Raptor Dive · no small enemies near mark");
                self.duration = 0;
                return;
            };
            echo.flock.target = Some(mob.id());
            self.origin = mob.position();
            self.end.y = self.end.y.max(self.origin.y);
            echo.body(w, p.position() + DVec3::Y * 2., &mobs::PARROT, true);
            report(p, "Raptor Dive · carrying enemy to your mark");
        }
        let Some(bird) = echo.bodies.first().and_then(|b| b.upgrade()) else {
            self.duration = self.age;
            return;
        };
        let Some(mob) = echo
            .flock
            .target
            .and_then(|id| w.get_entity_by_id(id))
            .filter(|e| e.is_alive() && !e.is_passenger())
        else {
            self.duration = self.age;
            return;
        };
        let at = mob.position();
        let grip = at + DVec3::Y * (mob.get_eye_height() + 0.35);
        if echo.flock.trigger.is_none() {
            let delta = grip - bird.position();
            let _ = bird.try_set_position(bird.position() + delta.clamp_length_max(1.1));
            if delta.length_squared() < 1. {
                echo.flock.trigger = Some(self.age);
            }
            return;
        }
        let _ = bird.try_set_position(grip);
        let dest = self.end + DVec3::Y * LIFT;
        let movement = if at.y < self.origin.y + 3. {
            DVec3::Y * 0.65
        } else {
            (dest - at).clamp_length_max(0.75)
        };
        if at.distance_squared(dest) < 1.
            || self.age >= self.duration
            || !w.is_loaded(BlockPos::from(at + movement))
            || !mob.is_free(movement)
        {
            push(mob.as_ref(), -DVec3::Y * 0.7);
            report(p, "Raptor Dive · released");
            self.duration = self.age;
        } else {
            push(mob.as_ref(), movement);
        }
    }
}
