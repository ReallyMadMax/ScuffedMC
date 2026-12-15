//! Sneak, movement, item-drop and attack triggers for Assassin talents.
use super::{
    Arc, Assassin, Cast, DVec3, Entity, LivingEntity, Player, PowerBook, SECOND, World, allies,
    effect, message, nearby, push, shared::report, techniques::blink,
};
use crate::world::LevelReader as _;
use steel_registry::{
    blocks::block_state_ext::BlockStateExt, vanilla_block_tags::BlockTag, vanilla_entities,
};
use steel_utils::BlockPos;

#[derive(Default)]
pub(super) struct Shadow {
    mark: Option<DVec3>,
    down: bool,
    airborne: bool,
    smoke: Option<i32>,
    until: u64,
}

fn owned(c: &Cast, p: &Player) -> bool {
    c.class == Assassin
        && c.owner.upgrade().is_some_and(|o| o.id() == p.id())
        && c.level
            .upgrade()
            .is_some_and(|world| Arc::ptr_eq(&p.get_world(), &world))
}
fn puff(w: &World, at: DVec3) {
    let cue = format!("smoke {:.2} {:.2} {:.2}", at.x, at.y, at.z);
    for viewer in allies(w, at, super::FX_RANGE) {
        viewer.send_packet(message(&cue));
    }
}

impl PowerBook {
    pub(crate) fn shadow_strike(&self, p: &Player, killed: bool) {
        if !p.is_crouching() && !p.has_mob_effect(effect::INVISIBILITY) {
            return;
        }
        for c in self.running.lock().iter_mut().filter(|c| owned(c, p)) {
            match c.id {
                0 if p.is_crouching() && c.shadow.mark.is_none() => {
                    c.shadow.mark = Some(p.position());
                    c.shadow.down = true;
                    c.shadow.until = c.age + 4 * SECOND;
                    c.duration = c.shadow.until;
                    report(
                        p,
                        "Calling Card · crouch again to return within four seconds",
                    );
                }
                5 if killed => {
                    c.shadow.until = c.age + 8 * SECOND;
                    c.duration = c.shadow.until;
                    report(p, "Quiet Exit · footsteps silenced for eight seconds");
                }
                _ => {}
            }
        }
    }
    pub(crate) fn dropped_charcoal(&self, p: &Player, id: i32) {
        for c in self
            .running
            .lock()
            .iter_mut()
            .filter(|c| owned(c, p) && matches!(c.id, 2 | 10))
        {
            c.shadow.smoke = Some(id);
            c.shadow.until = c.age + 10;
            c.shadow.down = p.is_crouching();
        }
    }
    pub(crate) fn silent_step(&self, p: &Player, leaves: bool) -> bool {
        self.running
            .lock()
            .iter()
            .any(|c| owned(c, p) && (c.id == 1 && leaves || c.id == 5 && c.shadow.until > c.age))
    }
}
impl Cast {
    pub(super) fn shadow(&mut self, p: &Arc<Player>, w: &Arc<World>) {
        let here = p.position();
        let down = p.is_crouching();
        let pressed = down && !self.shadow.down;
        self.shadow.down = down;
        if self.age == 0 {
            report(
                p,
                match self.id {
                    0 => "Calling Card · hit from sneak, then crouch again to return",
                    1 => "Catwalk · footsteps on leaves are silent",
                    2 => "Smoke Bomb · drop charcoal to vanish",
                    4 => "Ambush · land behind a hostile to stun it",
                    5 => "Quiet Exit · kill while sneaking or invisible",
                    8 => "Cling · hold crouch beside a wall",
                    9 => "Night Eyes · stand still in darkness",
                    _ => "Swap Trick · drop charcoal, then crouch to blink to it",
                },
            );
        }
        match self.id {
            0 => {
                if let Some(at) = self.shadow.mark {
                    if self.seen.is_empty() {
                        self.echoes
                            .body(w, at, &vanilla_entities::WITHER_SKELETON, true);
                        self.seen.push(1);
                    }
                    if pressed
                        && here.distance_squared(at) <= 32. * 32.
                        && w.is_loaded(BlockPos::from(at))
                        && blink(p, at)
                    {
                        puff(w, here);
                        puff(w, at);
                        self.duration = self.age;
                        report(p, "Calling Card · returned to shadow");
                    }
                }
            }
            1 => {
                if self.age.is_multiple_of(10)
                    && w.get_block_state(p.block_position().below())
                        .get_block()
                        .has_tag(&BlockTag::LEAVES)
                {
                    effect(p.as_ref(), effect::SPEED, 15, 0);
                }
            }
            2 | 10 => {
                if let Some(id) = self.shadow.smoke.take()
                    && let Some(item) = w
                        .get_entity_by_id(id)
                        .filter(|e| e.position().distance_squared(here) < 32. * 32.)
                {
                    if self.id == 2 {
                        puff(w, here);
                        effect(p.as_ref(), effect::INVISIBILITY, 60, 0);
                        for e in nearby(w, here, 9.) {
                            if let Some(m) = e.as_mob() {
                                m.set_target(None);
                            }
                        }
                        self.duration = self.age;
                        report(p, "Smoke Bomb · vanished for three seconds");
                    } else {
                        let at = item.position();
                        if self.age == self.shadow.until {
                            puff(w, at);
                        }
                        if pressed && blink(p, at + DVec3::Y * 0.05) {
                            puff(w, here);
                            puff(w, at);
                            self.duration = self.age;
                            report(p, "Swap Trick · arrived at smoke bomb");
                        } else {
                            self.shadow.smoke = Some(id);
                        }
                    }
                }
            }
            4 => {
                if !p.on_ground() {
                    self.shadow.airborne = true;
                } else if std::mem::take(&mut self.shadow.airborne) {
                    for e in nearby(w, here, 4.) {
                        if e.look_angle().with_y(0.).dot(here - e.position()) < 0.
                            && let Some(l) = e.as_living_entity()
                        {
                            effect(l, effect::BLINDNESS, 60, 0);
                            effect(l, effect::SLOWNESS, 50, 8);
                            if let Some(m) = e.as_mob() {
                                m.set_target(None);
                            }
                            self.seen.push(e.id());
                        }
                    }
                    if !self.seen.is_empty() {
                        self.shadow.until = self.age + 40;
                        self.duration = self.shadow.until;
                        puff(w, here);
                        report(p, "Ambush · stunned for two seconds");
                    }
                }
                if self.age < self.shadow.until {
                    w.entity_manager()
                        .stasis
                        .write()
                        .extend(self.seen.iter().copied());
                }
            }
            8 if down
                && !p.on_ground()
                && (p.horizontal_collision()
                    || [DVec3::X, -DVec3::X, DVec3::Z, -DVec3::Z]
                        .iter()
                        .any(|dir| !p.is_free(*dir * 0.32))) =>
            {
                push(p.as_ref(), DVec3::ZERO);
                p.reset_fall_distance();
            }
            9 if self.age.is_multiple_of(5) => {
                if self
                    .shadow
                    .mark
                    .is_some_and(|at| here.distance_squared(at) < 0.02)
                    && w.raw_brightness(p.block_position(), w.sky_darkening()) <= 7
                {
                    reveal_patrol(w, here);
                }
                self.shadow.mark = Some(here);
            }
            _ => {}
        }
    }
}

fn reveal_patrol(w: &World, here: DVec3) {
    let area = super::WorldAabb::of_size(here, 40., 40., 40.);
    for e in w.get_entities_in_aabb_matching(&area, |e| {
        e.as_raider()
            .is_some_and(|r| r.is_patrolling() || r.is_patrol_leader())
            && e.is_alive()
            && !e
                .base()
                .temporary_summon
                .load(std::sync::atomic::Ordering::Relaxed)
            && e.position().distance_squared(here) <= 400.
    }) {
        if let Some(living) = e.as_living_entity() {
            effect(living, effect::GLOWING, 10, 0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        behavior::init_behaviors,
        entity::{Raider, entities::WitchEntity, init_entities, next_entity_id},
        test_support::{fresh_test_world, insert_ready_full_chunk},
    };
    use steel_registry::init_vanilla_registry;
    use steel_utils::ChunkPos;

    #[test]
    fn night_eyes_requires_a_nearby_patrol() {
        init_vanilla_registry();
        init_behaviors();
        init_entities();
        let fixture = fresh_test_world("night_eyes");
        let w = &fixture.world;
        insert_ready_full_chunk(w, ChunkPos::new(0, 0));
        let at = DVec3::new(8.5, 64., 8.5);
        let witch = Arc::new(WitchEntity::new(
            &vanilla_entities::WITCH,
            next_entity_id(),
            at,
            Arc::downgrade(w),
        ));
        w.try_add_entity(Arc::<WitchEntity>::clone(&witch)).unwrap();
        reveal_patrol(w, at);
        assert!(witch.mob_effect(effect::GLOWING).is_none());
        witch.set_patrolling(true);
        reveal_patrol(w, at + DVec3::new(16., 0., 16.));
        assert!(witch.mob_effect(effect::GLOWING).is_none());
        reveal_patrol(w, at);
        assert!(witch.mob_effect(effect::GLOWING).is_some());
    }
}
