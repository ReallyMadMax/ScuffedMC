//! Manual activation replaces progression triggers during playtesting.
use super::{
    Arc, Archer, Assassin, Bard, Cast, Cleric, DVec3, Druid, Entity, Fighter, MAX_TARGETS, Mage,
    Paladin, Player, PowerBook, SECOND, SharedEntity, Tree, World, allies, effect, hit, nearby,
    push,
};

pub(super) fn seconds(class: Tree, id: u8) -> Option<u64> {
    Some(match (class, id) {
        (Archer, 0 | 5 | 9) => 30,
        (Archer, 1 | 3 | 4 | 6 | 7 | 8 | 12) => 20,
        (Archer, 2 | 10) => 20,
        (Archer, 17) => 30,
        (Archer, 11) => 30,
        (Fighter, 0) => 15,
        (Fighter, 13 | 15 | 16 | 19 | 20) => 12,
        (Fighter, 14) => 30,
        (Fighter, 1..=7 | 9 | 10 | 17) => 15,
        (Fighter, 18 | 21 | 22) => 15,
        (Mage, 14) => 6,
        (Mage, 17) => 15,
        (Mage, 18 | 22) => 4,
        (Mage, 21) => 8,
        (Mage, 13 | 19) => 8,
        (Mage, 15 | 16 | 20 | 27) => 15,
        (Mage, 3 | 4) => 1,
        (Mage, 11) => 15,
        (Assassin, 0..=2 | 4 | 5 | 8..=10) => 15,
        (Assassin, 14 | 18 | 21) => 12,
        (Assassin, 16) => 30,
        (Assassin, 17 | 22) => 1,
        (Cleric, 0 | 9) => 8,
        (Cleric, 1 | 4 | 7 | 10 | 16) => 1,
        (Cleric, 3 | 11 | 12 | 14 | 17) => 10,
        (Cleric, 2 | 5 | 6 | 13 | 15 | 18..=22) => 20,
        (Paladin, 0 | 2 | 3 | 6 | 9..=11 | 14 | 15 | 17 | 19 | 20) => 10,
        (Paladin, 1 | 8 | 12) => 1,
        (Paladin, 7) => 3,
        (Paladin, 4 | 18 | 21 | 22) => 15,
        (Paladin, 5 | 13 | 16 | 27) => 20,
        (Druid, 2 | 3 | 8 | 14 | 17 | 22 | 30) => 8,
        (Druid, 6 | 12 | 13 | 15 | 19 | 20 | 27 | 28) => 15,
        (Druid, 10 | 18) => 15,
        (Druid, 21) => 30,
        (Bard, 2 | 4 | 14 | 17 | 18 | 21 | 22) => 8,
        (Bard, 0 | 6 | 13 | 15 | 16 | 19 | 20) => 12,
        (Bard, 5) => 12,
        _ => return None,
    })
}

pub(super) fn blink(p: &Player, dest: DVec3) -> bool {
    if p.is_passenger() || p.is_awaiting_teleport() || !p.is_free(dest - p.position()) {
        return false;
    }
    let (yaw, pitch) = p.rotation();
    match p.teleport(dest, yaw, pitch) {
        Ok(()) => {
            p.reset_fall_distance();
            true
        }
        Err(err) => {
            log::debug!("Ancestry blink cancelled: {err}");
            false
        }
    }
}

pub(super) fn reflect(p: &Arc<Player>, e: &dyn Entity) {
    let Some(projectile) = e.as_projectile() else {
        return;
    };
    let velocity = e.projectile_owner().map_or(-e.velocity(), |owner| {
        (owner.position() + DVec3::Y * owner.get_eye_height() - e.position()).normalize_or_zero()
            * e.velocity().length().max(1.)
    });
    let shooter: SharedEntity = Arc::<Player>::clone(p);
    projectile.projectile_set_owner_entity(Some(&shooter));
    push(e, velocity);
}

impl Cast {
    pub(super) fn technique(
        &mut self,
        p: &Arc<Player>,
        w: &Arc<World>,
        book: &PowerBook,
        now: u64,
    ) {
        if self.class == Cleric {
            self.light(p, w, book, now);
            return;
        }
        if self.class == Paladin && matches!(self.id, 2 | 4 | 6..=9 | 12 | 14 | 15 | 17..=22) {
            self.shield(p, w, book, now);
            return;
        }
        if self.class == Paladin && matches!(self.id, 1 | 3 | 5 | 10 | 11 | 13 | 16 | 27) {
            self.guardian(p, w, book, now);
            return;
        }
        if self.class == Druid && matches!(self.id, 2 | 6 | 8 | 12 | 13 | 15 | 19 | 20 | 27 | 28) {
            self.wild(p, w, book, now);
            return;
        }
        if self.class == Bard && matches!(self.id, 2 | 4 | 5 | 18 | 21 | 22) {
            self.beat(p, w);
            return;
        }
        if self.class == Bard && matches!(self.id, 0 | 6 | 13 | 15 | 16 | 19 | 20) {
            self.music(p, w, book);
            return;
        }
        if self.class == Assassin && matches!(self.id,0..=2|4|5|8..=10) {
            self.shadow(p, w);
            return;
        }
        if self.class == Assassin && matches!(self.id, 14 | 17 | 18 | 21 | 22) {
            self.venom(p, w, book);
            return;
        }
        if self.class == Mage && matches!(self.id, 13 | 15 | 16 | 19 | 20 | 27) {
            self.fire_magic(p, w, book);
            return;
        }
        if self.class == Mage && self.id == 11 && self.duration > SECOND {
            if self.age == 0 {
                if self.anchor.is_none()
                    && p.inventory
                        .lock()
                        .get_selected_item()
                        .is(&steel_registry::vanilla_items::SNOWBALL)
                {
                    super::shared::report(p, "Hailstone · throw snowballs in an arc for 15s");
                    return;
                }
                self.duration = SECOND;
            } else {
                return;
            }
        }
        if self.class == Archer && self.id == 11 {
            if self.age == 0 {
                super::shared::report(
                    p,
                    "Storm Pocket · catch a shot while gliding or slow falling",
                );
            }
            return;
        }
        if self.class == Archer && matches!(self.id, 0 | 5 | 9) {
            self.tracking(p, w, book, now);
            return;
        }
        if self.class == Archer && matches!(self.id, 2 | 10 | 17) {
            self.recall(p, w, book, now);
            return;
        }
        if self.class == Archer && matches!(self.id, 1 | 3 | 4 | 6 | 7 | 8 | 12) {
            self.archery(p, w, book, now);
            return;
        }
        if self.class == Fighter && matches!(self.id, 1..=7 | 9 | 10 | 17) {
            self.drill(p, w, book);
            return;
        }
        if self.class == Fighter && self.id == 0 {
            if self.age == 0 {
                super::shared::report(p, "Counterbeat · raise a shield just before impact");
            }
            return;
        }
        if self.class == Fighter && self.id == 14 {
            self.juggernaut(p, w);
            return;
        }
        if self.class == Fighter && matches!(self.id, 18 | 21 | 22) {
            self.landing_slam(p, w);
            return;
        }
        if self.class == Fighter && matches!(self.id, 13 | 15 | 16 | 19 | 20) {
            self.rampart(p, w);
            return;
        }
        let start = self.age == 0;
        let last = self.age == self.duration;
        let here = self.anchor.unwrap_or_else(|| p.position());
        let skill = (self.class, self.id);
        if start {
            match skill {
                (Mage, 3) => {
                    use crate::inventory::container::Container;
                    use steel_registry::vanilla_items as items;
                    let mut inv = p.inventory.lock();
                    let snow = (0..36).find(|&i| inv.get_item(i).is(&items::SNOWBALL));
                    let bottle = (0..36).any(|i| inv.get_item(i).is(&items::GLASS_BOTTLE));
                    if let Some(slot) = snow
                        && bottle
                    {
                        if !self.replayed && !p.has_infinite_materials() {
                            inv.remove_item(slot, 1);
                        }
                        drop(inv);
                        for a in allies(w, here, 8.) {
                            a.clear_fire();
                            effect(a.as_ref(), effect::FIRE_RESISTANCE, 160, 0);
                        }
                        super::shared::report(p, "Dewdrop · bottled snow cooled nearby allies");
                    } else {
                        drop(inv);
                        super::shared::report(
                            p,
                            "Dewdrop · add a bottle and snowball to cool allies",
                        );
                    }
                    p.clear_fire();
                    effect(p.as_ref(), effect::FIRE_RESISTANCE, 120, 0);
                }
                (Mage, 4) => {
                    effect(p.as_ref(), effect::FIRE_RESISTANCE, 100, 0);
                    push(p.as_ref(), self.aim * 1.8);
                }
                (Assassin, 16) => {
                    book.ward(p, self, now + self.duration);
                }
                _ => {}
            }
        }
        if matches!(skill, (Mage, 14 | 17)) {
            self.stillwater(p, w);
            return;
        }
        if matches!(skill, (Mage, 18 | 22)) {
            self.glass_hour(p, w);
            return;
        }
        if last || (!start && self.duration == SECOND) {
            return;
        }
        if !self.age.is_multiple_of(5) {
            return;
        }
        let center = match skill {
            (Mage, 11) => self.end,
            _ => here,
        };
        if skill == (Druid, 3) {
            let animals = w.get_entities_in_aabb_matching(&p.bounding_box().inflate(16.), |e| {
                e.as_animal().is_some()
            });
            for animal in animals.iter().take(MAX_TARGETS) {
                if let Some(l) = animal.as_living_entity() {
                    effect(l, effect::GLOWING, 160, 0);
                }
            }
            return;
        }
        let radius = match skill {
            (Mage, 11) => 5.,
            _ => 12.,
        };
        let mut targets = nearby(w, center, radius);
        for target in targets.iter().filter(|e| e.as_projectile().is_some()) {
            let e = target.as_ref();
            let own = e.projectile_owner_uuid() == Some(p.uuid());
            if skill == (Mage, 21) && !own {
                reflect(p, e);
                self.duration = self.age + 1;
                break;
            }
        }
        targets.retain(|e| e.as_living_entity().is_some());
        for e in &targets {
            let Some(l) = e.as_living_entity() else {
                continue;
            };
            let target = e.as_ref();
            match skill {
                (Bard, 17) => {
                    if !self.seen.contains(&e.id()) && super::music::interrupt_charge(target) {
                        self.seen.push(e.id());
                        w.play_sound_at(&steel_registry::sound_events::BLOCK_NOTE_BLOCK_DIDGERIDOO,
                            steel_protocol::packets::game::SoundSource::Players,e.position(),1.,0.55,None);
                        super::shared::report(p,"Mockery · attack interrupted");
                    }
                }
                (Mage, 3 | 11) => {
                    e.clear_fire();
                    effect(l, effect::SLOWNESS, 60, 3);
                    hit(p, w, target, 5.);
                }
                (Bard, 14) => {
                    if let Some(m) = e.as_mob() {
                        m.set_target(targets.iter().find(|other| other.id() != e.id()));
                    }
                }
                _ => {}
            }
        }
    }
}
