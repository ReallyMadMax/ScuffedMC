//! Active forms are temporary actors hidden from their wearer. The player keeps
//! their original profile, inventory and movement authority.
use super::{
    Arc, Cast, DVec3, Druid, Entity, Player, PowerBook, SECOND, World, allies, effect, hit,
    message, nearby, push, shared::report, techniques,
};
use steel_registry::{
    blocks::block_state_ext::BlockStateExt, vanilla_block_tags::BlockTag, vanilla_blocks as b,
    vanilla_entities as mobs,
};

#[derive(Default)]
pub(super) struct Wild {
    wings: bool,
    jump: bool,
    crouch: bool,
    canopy: bool,
    lifted: Option<i32>,
    marked: Option<i32>,
    next: u64,
    diving_until: u64,
    armed: bool,
}

fn call(w: &World, at: DVec3, wings: bool) {
    let msg = format!(
        "shape {} {:.2} {:.2} {:.2}",
        u8::from(wings),
        at.x,
        at.y,
        at.z
    );
    for viewer in allies(w, at, super::FX_RANGE) {
        viewer.send_packet(message(&msg));
    }
}
impl PowerBook {
    pub(crate) fn moss_landing(&self, p: &Player) -> bool {
        let under = p
            .get_world()
            .get_block_state(p.block_position().below())
            .get_block();
        if under != &b::MOSS_BLOCK && under != &b::PALE_MOSS_BLOCK {
            return false;
        }
        if self.running.lock().iter().any(|c| {
            c.class == Druid && c.id == 6 && c.owner.upgrade().is_some_and(|o| o.id() == p.id())
        }) {
            report(p, "Moss Bed · fall absorbed");
            call(&p.get_world(), p.position(), false);
            return true;
        }
        false
    }
}

impl Cast {
    pub(super) fn mark_prey(&mut self, id: i32) {
        if self.id == 28 && !self.wild.wings {
            self.wild.marked = Some(id);
        }
    }
    fn change_form(&mut self, p: &Arc<Player>, w: &Arc<World>, wings: bool) {
        self.wild.wings = wings;
        self.echoes
            .form(w, p, if wings { &mobs::PARROT } else { &mobs::WOLF });
        call(w, p.position(), wings);
    }
    pub(super) fn wild(&mut self, p: &Arc<Player>, w: &Arc<World>, book: &PowerBook, now: u64) {
        if self.age >= self.duration {
            return;
        }
        let start = self.age == 0;
        let here = p.position();
        let at = p.block_position();
        let jump = p.last_client_input().jump();
        let flap = jump && !self.wild.jump;
        self.wild.jump = jump;
        let crouch = p.is_crouching();
        let pressed = crouch && !self.wild.crouch;
        self.wild.crouch = crouch;
        match self.id {
            2 => {
                if crouch || !p.horizontal_collision() {
                    return;
                }
                for (x, z) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                    if w.get_block_state(at.offset(x, 0, z))
                        .get_block()
                        .has_tag(&BlockTag::LOGS)
                    {
                        push(p.as_ref(), DVec3::Y * 0.28);
                        p.reset_fall_distance();
                        break;
                    }
                }
                return;
            }
            6 => {
                if start {
                    report(p, "Moss Bed · land on moss within 15 seconds");
                }
                return;
            }
            8 => {
                if self.age.is_multiple_of(4)
                    && [
                        at,
                        at.offset(1, 0, 0),
                        at.offset(-1, 0, 0),
                        at.offset(0, 0, 1),
                        at.offset(0, 0, -1),
                    ]
                    .iter()
                    .any(|&pos| {
                        w.get_block_state(pos)
                            .get_block()
                            .has_tag(&BlockTag::FLOWERS)
                    })
                {
                    effect(p.as_ref(), effect::SPEED, 60, 2);
                }
                return;
            }
            12 => {
                if p.on_ground() {
                    self.wild.canopy = w
                        .get_block_state(at.below())
                        .get_block()
                        .has_tag(&BlockTag::LEAVES);
                } else if flap && self.wild.canopy {
                    self.wild.canopy = false;
                    push(
                        p.as_ref(),
                        p.look_angle().with_y(0.) * 0.5 + DVec3::Y * 0.82,
                    );
                    effect(p.as_ref(), effect::SLOW_FALLING, 60, 0);
                    call(w, here, true);
                    report(p, "Canopy · second jump");
                }
                return;
            }
            20 => {
                if self.age.is_multiple_of(SECOND) {
                    for enemy in nearby(w, here, 14.)
                        .into_iter()
                        .filter(|e| e.as_living_entity().is_some())
                        .take(3)
                    {
                        hit(p, w, enemy.as_ref(), 5.);
                        if let Some(l) = enemy.as_living_entity() {
                            effect(l, effect::GLOWING, 25, 0);
                        }
                    }
                }
                return;
            }
            _ => {}
        }
        if start {
            self.change_form(p, w, matches!(self.id, 15 | 19 | 27));
            if self.wild.wings {
                push(p.as_ref(), DVec3::Y * 1.12);
                report(
                    p,
                    match self.id {
                        19 => "Talon · crouch over a small hostile to lift it, again to drop",
                        27 => "Wind Shear · tap jump to deflect incoming shots",
                        _ => "Borrowed Wings · hold forward to glide, crouch to dive",
                    },
                );
            } else {
                report(
                    p,
                    if self.id == 28 {
                        "Blood Moon · strike prey, crouch to fly, then dive through it"
                    } else {
                        "Wild Shape · sprint and leap with your packmate"
                    },
                );
            }
        }
        if self.id == 28 && !self.wild.wings && pressed && self.wild.marked.is_some() {
            self.change_form(p, w, true);
            push(p.as_ref(), DVec3::Y * 1.05);
            self.wild.armed = false;
            report(p, "Blood Moon · release crouch, then crouch again to dive");
        }
        if self.age.is_multiple_of(4) {
            self.echoes.follow_form(p);
            effect(p.as_ref(), effect::INVISIBILITY, 8, 0);
            if self.wild.wings {
                effect(p.as_ref(), effect::SLOW_FALLING, 14, 0);
            } else {
                effect(p.as_ref(), effect::SPEED, 14, 3);
                effect(p.as_ref(), effect::JUMP_BOOST, 14, 2);
            }
        }
        if !self.wild.wings {
            if let Some(enemy) = self.wild.marked.and_then(|id| w.get_entity_by_id(id))
                && self.age.is_multiple_of(10)
                && let Some(l) = enemy.as_living_entity()
            {
                effect(l, effect::GLOWING, 20, 0);
            }
            return;
        }
        p.reset_fall_distance();
        if self.id == 19 {
            if pressed {
                if let Some(id) = self.wild.lifted.take() {
                    if let Some(enemy) = w.get_entity_by_id(id) {
                        push(enemy.as_ref(), -DVec3::Y * 0.8);
                    }
                    report(p, "Talon · released");
                } else if let Some(enemy) = nearby(w, here, 9.).into_iter().find(|e| {
                    e.as_mob().is_some()
                        && (here - e.position()).with_y(0.).length_squared() <= 9.
                        && here.y >= e.position().y
                        && e.get_eye_height() <= 1.8
                        && !e.is_vehicle()
                        && !e.is_passenger()
                }) {
                    self.wild.lifted = Some(enemy.id());
                    push(p.as_ref(), DVec3::Y * 0.9);
                    report(p, "Talon · carrying · tap crouch to drop");
                }
            }
            if let Some(id) = self.wild.lifted {
                if let Some(e) = w
                    .get_entity_by_id(id)
                    .filter(|e| e.is_alive() && e.position().distance_squared(here) < 121.)
                {
                    let dest = here - DVec3::Y * (e.get_eye_height() + 0.55);
                    let movement = (dest - e.position()).clamp_length_max(1.2);
                    if e.is_free(movement) && e.try_set_position(e.position() + movement).is_ok() {
                        push(e.as_ref(), DVec3::ZERO);
                    }
                    w.entity_manager().stasis.write().insert(id);
                } else {
                    self.wild.lifted = None;
                }
            }
        }
        if !crouch {
            self.wild.armed = true;
        }
        let dive = crouch && (self.id == 15 || (self.id == 28 && self.wild.armed));
        if dive && !p.on_ground() {
            self.wild.diving_until = self.age + 3;
        }
        if self.wild.diving_until > self.age {
            if let Some(e) = nearby(w, here - DVec3::Y, 3.).into_iter().find(|e| {
                e.as_mob().is_some() && (self.id != 28 || self.wild.marked == Some(e.id()))
            }) {
                hit(p, w, e.as_ref(), 12.);
                if self.id == 28 {
                    self.wild.marked = None;
                    book.summon(p, w, 1, true, now, self.duration - self.age);
                }
                self.wild.diving_until = 0;
                self.change_form(p, w, false);
                report(p, "Dive · wolf form restored");
                return;
            }
        }
        if flap && self.age >= self.wild.next {
            self.wild.next = self.age + 10;
            push(p.as_ref(), DVec3::Y * 0.65);
            if self.id == 27 {
                call(w, here, true);
                for shot in nearby(w, here, 16.) {
                    if shot.as_projectile().is_some()
                        && (here - shot.position()).dot(shot.velocity()) > 0.
                    {
                        techniques::reflect(p, shot.as_ref());
                    }
                }
            }
        } else if self.age > 3 && !p.on_ground() && self.age.is_multiple_of(2) {
            if dive {
                push(p.as_ref(), p.look_angle() * 0.75 - DVec3::Y * 0.52);
            } else if p.last_client_input().forward() {
                push(p.as_ref(), p.look_angle() * 0.44 + DVec3::Y * 0.07);
            }
        }
    }
}
