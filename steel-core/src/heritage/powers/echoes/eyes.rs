//! Spectral eyes originate at real impacts. Only arrows fired while sighting
//! are redirected. A single cast owns the player's camera at any time.
use super::super::{SharedEntity, push};
use super::{
    Arc, Archer, CSetCamera, Cast, DVec3, Entity, Player, PowerBook, Weak, World, effect, mobs,
    nearby, report,
};
use crate::entity::{
    AbstractArrow as _, ArrowPickup, Projectile as _, entities::ArrowEntity, next_entity_id,
};
use crate::world::ClipHitResult;
use steel_registry::{item_stack::ItemStack, vanilla_items};

#[derive(Default)]
pub(super) struct Sight {
    planting: Vec<i32>,
    impact: Option<DVec3>,
    shots: Vec<Relay>,
    flash: Option<DVec3>,
    used: bool,
}
struct Relay {
    arrow: Weak<dyn Entity>,
    id: i32,
    bounces: u8,
    from: DVec3,
    duplicated: bool,
}

impl PowerBook {
    pub(crate) fn eye_impact(&self, p: &Player, id: i32, hit: &ClipHitResult) -> bool {
        if hit.world_border_hit || hit.inside {
            return false;
        }
        for c in self.running.lock().iter_mut() {
            if !c.is_eye() || !c.owner.upgrade().is_some_and(|o| o.id() == p.id()) {
                continue;
            }
            let normal = hit.direction.offset_vec().as_dvec3();
            let s = &mut c.echoes.sight;
            if let Some(index) = s.planting.iter().position(|n| *n == id) {
                s.planting.swap_remove(index);
                s.impact = Some(hit.location + normal * 0.65);
                return false;
            }
            let Some(shot) = s.shots.iter_mut().find(|shot| shot.id == id) else {
                continue;
            };
            if c.id == 20 {
                s.flash = Some(hit.location);
            }
            if !matches!(c.id, 15 | 19) || shot.bounces >= 2 {
                return false;
            }
            shot.bounces += 1;
            let v = hit.location + normal * 0.08;
            let cue = format!(
                "ricochet {} {} {:.2} {:.2} {:.2} {} {} {}",
                c.id, shot.bounces, v.x, v.y, v.z, normal.x, normal.y, normal.z
            );
            for viewer in super::super::allies(&p.get_world(), v, super::super::FX_RANGE) {
                viewer.send_packet(super::super::message(&cue));
            }
            report(
                p,
                if shot.bounces == 1 {
                    "Ricochet · 2× damage"
                } else {
                    "Ricochet · 4× damage"
                },
            );
            return true;
        }
        false
    }
    pub(crate) fn eye_hit(&self, p: &Player, id: i32, at: DVec3) {
        for c in self.running.lock().iter_mut() {
            if c.class == Archer
                && c.id == 20
                && c.owner.upgrade().is_some_and(|o| o.id() == p.id())
                && c.echoes.sight.shots.iter().any(|s| s.id == id)
            {
                c.echoes.sight.flash = Some(at);
            }
        }
    }
}

impl Cast {
    pub(in crate::heritage::powers) fn is_eye(&self) -> bool {
        self.class == Archer && matches!(self.id, 13 | 15 | 16 | 19 | 20)
    }
    pub(in crate::heritage::powers) fn eye_release(&mut self, p: &Player, arrow: &SharedEntity) {
        if !self.is_eye() || !self.owner.upgrade().is_some_and(|o| o.id() == p.id()) {
            return;
        }
        let echo = &mut self.echoes;
        let s = &mut echo.sight;
        if echo.camera.is_none() {
            if echo.bodies.len() < if self.id == 16 { 2 } else { 1 } && s.planting.len() < 32 {
                s.planting.push(arrow.id());
            }
            return;
        }
        if s.shots.len() >= 16 || (self.id == 13 && s.used) {
            return;
        }
        let Some(eye) = echo
            .bodies
            .get(echo.index)
            .and_then(Weak::upgrade)
            .filter(|e| !e.is_removed())
        else {
            return;
        };
        let speed = arrow.velocity().length();
        let dir = p.look_angle() * DVec3::new(-1., 1., -1.);
        let at = eye.position() + DVec3::Y * eye.get_eye_height();
        if arrow.try_set_position(at + dir * 0.7).is_ok() {
            push(arrow.as_ref(), dir * speed);
            s.shots.push(Relay {
                arrow: Arc::downgrade(arrow),
                id: arrow.id(),
                bounces: 0,
                from: at,
                duplicated: false,
            });
            s.used = true;
            report(p, "Shot from spectral eye");
        }
    }
    pub(super) fn eye_tick(&mut self, p: &Arc<Player>, w: &Arc<World>, pressed: bool) {
        let echo = &mut self.echoes;
        if self.age == 0 {
            report(p, "Shoot a wall to plant an eye. Hold crouch to aim back.");
        }
        let max = if self.id == 16 { 2 } else { 1 };
        if let Some(at) = echo.sight.impact.take()
            && echo.bodies.len() < max
        {
            echo.body(w, at, &mobs::VEX, true);
            report(
                p,
                if max == 2 && echo.bodies.len() == 1 {
                    "First eye planted · shoot another wall"
                } else {
                    "Eye planted · hold crouch to aim and fire"
                },
            );
        }
        if let Some(at) = echo.sight.flash.take() {
            let mut count = 0;
            for enemy in nearby(w, at, 6.) {
                if let Some(l) = enemy.as_living_entity() {
                    effect(l, effect::BLINDNESS, 80, 0);
                    effect(l, effect::SLOWNESS, 60, 5);
                    if let Some(m) = enemy.as_mob() {
                        m.set_target(None);
                    }
                    count += 1;
                }
            }
            report(p, &format!("Blindside · {count} blinded"));
        }
        if !p.is_crouching() {
            echo.release();
        }
        if self.id == 13 && echo.sight.used {
            echo.release();
            self.duration = self.age;
            return;
        }
        if pressed && echo.bodies.len() > 1 && echo.charges > 0 {
            echo.index = (echo.index + 1) % echo.bodies.len();
        }
        let Some(eye) = echo
            .bodies
            .get(echo.index)
            .and_then(Weak::upgrade)
            .filter(|e| !e.is_removed())
        else {
            echo.release();
            return;
        };
        let (yaw, pitch) = p.rotation();
        eye.set_rotation((yaw + 180., pitch));
        if let Some(l) = eye.as_living_entity() {
            l.set_y_head_rot(yaw + 180.);
            l.set_y_body_rot(yaw + 180.);
        }
        if p.is_crouching() && echo.camera.is_none() {
            p.send_packet(super::super::message(&format!("eye {}", eye.id())));
            p.send_packet(CSetCamera {
                camera_id: eye.id(),
            });
            echo.camera = Some(Arc::downgrade(p));
            echo.charges += 1;
        }
        echo.sight.shots.retain_mut(|shot| {
            let Some(e) = shot
                .arrow
                .upgrade()
                .filter(|e| !e.is_removed() && !e.no_physics())
            else {
                return false;
            };
            if self.id == 19 && shot.bounces > 0 && !shot.duplicated {
                let delta = shot.from - e.position();
                let velocity = e.velocity();
                let along = delta.dot(velocity) / velocity.length_squared().max(1e-9);
                if (0.0..=1.5).contains(&along)
                    && (delta - velocity * along).length_squared() <= 1.44
                {
                    let owner: SharedEntity = Arc::<Player>::clone(p);
                    let duplicate = ArrowEntity::with_pickup_item(
                        &mobs::ARROW,
                        next_entity_id(),
                        p.position() + DVec3::Y * p.get_eye_height(),
                        Arc::downgrade(w),
                        &ItemStack::new(&vanilla_items::ARROW),
                        None,
                    );
                    duplicate.set_owner_entity(Some(&owner));
                    duplicate.set_pickup(ArrowPickup::Disallowed);
                    duplicate.set_crit_arrow(true);
                    duplicate.set_velocity(p.look_angle() * velocity.length());
                    if w.try_add_entity(Arc::new(duplicate)).is_ok() {
                        report(p, "Mirror Maze · duplicate fired");
                    }
                    shot.duplicated = true;
                }
            }
            e.as_abstract_arrow().is_some_and(|a| !a.is_in_ground())
        });
    }
}
