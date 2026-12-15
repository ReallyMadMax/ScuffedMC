use super::{
    Arc, Archer, Assassin, Bard, Cast, Cleric, DVec3, Druid, Enchanting, Entity, Fighter,
    LivingEntity, Mage, Mining, Paladin, Player, PowerBook, SECOND, Survival, World, WorldAabb,
    allies, books, echoes, effect, field, hit, miners, nearby, push, techniques,
};

impl Cast {
    pub(super) fn apply(&mut self, p: &Arc<Player>, w: &Arc<World>, book: &PowerBook, now: u64) {
        let _recording = super::reactions::Recording::begin(book, p, self);
        let _spell = (self.class == Mage).then(super::reactions::SpellScope::enter);
        if self.class == Druid && matches!(self.id, 0 | 4 | 10 | 14 | 17 | 18 | 21 | 22 | 29 | 30) {
            if self.age < self.duration {
                self.growth(p, w, book, now);
            }
            return;
        }
        if self.class == Mining && miners::seconds(self.id).is_some() {
            if self.age < self.duration {
                self.miner(p, w, book);
            }
            return;
        }
        if matches!((self.class, self.id), (Bard, 1 | 9) | (Druid, 5)) {
            self.survey(p, w);
            return;
        }
        if echoes::seconds(self.class, self.id).is_some() {
            if self.age < self.duration {
                self.echoes(p, w, book);
            }
            return;
        }
        if self.class == Enchanting && books::seconds(self.id).is_some() {
            self.books(p, w, book, now);
            return;
        }
        if field::seconds(self.class, self.id).is_some() {
            if self.age < self.duration {
                self.field(p, w, book);
            }
            return;
        }
        if matches!(self.class, Mining | Survival | Enchanting) {
            self.shared(p, w, book, now);
            return;
        }
        if (self.class, self.id) == (Paladin, 0) {
            if p.is_blocking()
                && self.seen.is_empty()
                && let Some(ally) = self.bound.upgrade()
                && Arc::ptr_eq(w, &ally.get_world())
                && ally.position().distance_squared(p.position()) <= 24. * 24.
            {
                self.seen.push(ally.id());
                book.ward(&ally, self, now + self.duration - self.age);
                super::shared::report(p, "Vow · next ranged hit blocked");
                super::shared::report(&ally, "Vow · protected from the next ranged hit");
            }
            return;
        }
        if !(23..=26).contains(&self.id) {
            self.technique(p, w, book, now);
            return;
        }
        // Recording and playback happen in record(), record_spell() and react().
        if self.class == Bard && matches!(self.id, 23 | 25) {
            return;
        }
        if self.class == Fighter {
            self.fighter_final(p, w, book, now);
            return;
        }
        let last = self.age == self.duration;
        let here = p.position();
        let skill = (self.class, self.id);
        if skill == (Mage, 23) && self.fire.sun_spent {
            return;
        }
        if skill == (Mage, 23) && !self.seen.is_empty() {
            if last {
                self.detonate(p, w);
            }
            return;
        }
        if matches!(skill, (Paladin, 24 | 26)) {
            self.storm(p, w);
            return;
        }
        if matches!(skill, (Archer, 24 | 26)) {
            if !last {
                if self.id == 26 {
                    self.ride_sky(p, w);
                }
                if self.age % 10 == 1 {
                    self.volley(p, w);
                }
            }
            if self.age > 0 {
                self.advance_volley(p, w);
            }
            return;
        }
        if skill == (Archer, 23) {
            self.horizon(p, w, book, now);
            return;
        }
        if skill == (Archer, 25) {
            return;
        }
        if matches!(skill, (Assassin, 24 | 26)) {
            self.plague(p, w, book, now);
            return;
        }
        if matches!(skill, (Mage, 24 | 26)) {
            if !last {
                // Unlike a damage pulse the field must not drop the 97th
                // target. Allied arrows and ownerless traps continue moving.
                let center = self.origin;
                let targets = w.get_entities_in_aabb_matching(
                    &WorldAabb::of_size(center, 48., 48., 48.),
                    |e| {
                        e.is_alive()
                            && e.position().distance_squared(center) <= 24. * 24.
                            && !e
                                .base()
                                .temporary_summon
                                .load(std::sync::atomic::Ordering::Relaxed)
                            && (e.is_enemy()
                                || e.is_monster()
                                || (e.as_projectile().is_some()
                                    && e.projectile_owner().is_some_and(|owner| {
                                        owner.is_enemy() || owner.is_monster()
                                    })))
                    },
                );
                w.entity_manager()
                    .stasis
                    .write()
                    .extend(targets.iter().map(|e| e.id()));
            } else if !self.replays.is_empty() {
                super::shared::report(
                    p,
                    &format!("Time resumed · {} spells released", self.replays.len()),
                );
            }
            return;
        }
        if matches!(skill, (Druid, 23 | 25)) {
            if !last && self.age.is_multiple_of(2) {
                self.fly_pack(p, w);
            }
            return;
        }
        if self.age % 5 != 0 && !last {
            return;
        }
        if skill == (Assassin, 23)
            && self.age.is_multiple_of(SECOND)
            && let Some(enemy) = nearby(w, here, 16.).into_iter().find(|e| {
                e.as_living_entity()
                    .is_some_and(|l| l.get_max_health() <= 100.)
            })
        {
            let behind = enemy.position() - enemy.look_angle() * 1.5;
            if techniques::blink(p, behind) {
                hit(p, w, enemy.as_ref(), 200.);
                if !enemy.is_alive() && self.duration < 30 * SECOND {
                    self.duration += SECOND;
                    let left = self.duration - self.age;
                    let cooldown = left + 5 * SECOND;
                    if let Some(t) = book.timers.lock().get_mut(&p.uuid()) {
                        t.ready.insert(23, now + cooldown);
                    }
                    p.send_packet(super::message(&format!("cool 23 {cooldown}")));
                    if self.age > 0 {
                        effect(p.as_ref(), effect::INVISIBILITY, left as i32, 0);
                        effect(p.as_ref(), effect::SPEED, left as i32, 3);
                        let update = format!("extend {} {}", p.id(), self.duration);
                        for viewer in allies(w, p.position(), 96.) {
                            viewer.send_packet(super::message(&update));
                        }
                    }
                    super::shared::report(
                        p,
                        &format!("Night Shift · +1 second · {}s remaining", left / SECOND),
                    );
                }
            }
        }
        if matches!(skill, (Cleric | Paladin, 23 | 25)) {
            let center = if skill == (Paladin, 25) {
                if self.age == 0 {
                    self.landmark.bastion(w, self.origin);
                }
                self.origin
            } else {
                here
            };
            if !last {
                let recipients = allies(w, center, 24.);
                for ally in recipients {
                    if self.class == Cleric && self.id == 23 && self.seen.contains(&ally.id()) {
                        continue;
                    }
                    if self.class == Cleric && self.id == 23 {
                        self.seen.push(ally.id());
                    }
                    book.ward(
                        &ally,
                        self,
                        now + if self.class == Cleric {
                            self.duration - self.age
                        } else {
                            6
                        },
                    );
                }
            }
            return;
        }
        let center = match skill {
            (Mage, 23 | 25) | (Druid, 24 | 26) => self.end,
            _ => here,
        };
        let radius = match skill {
            (Mage, 23 | 25) => 14.,
            (Assassin, 25) => 64.,
            (Bard, 26) => 96.,
            _ => 32.,
        };
        let mut targets = nearby(w, center, radius);
        targets.retain(|e| e.as_living_entity().is_some());
        let pulse = self.age.is_multiple_of(SECOND);
        if matches!(skill, (Druid, 24 | 26)) && !last {
            self.world_tree(w, book);
        }
        if matches!(skill, (Bard, 24 | 26)) {
            self.seen.clear();
            for e in &targets {
                let Some(mob) = e.as_mob() else { continue };
                if !e
                    .as_living_entity()
                    .is_some_and(|l| l.get_max_health() <= 100.)
                {
                    continue;
                }
                if last {
                    mob.set_target(None);
                    if self.id == 24 {
                        push(e.as_ref(), DVec3::Y * 2.);
                    }
                    continue;
                }
                self.seen.push(e.id());
                let enemy = targets
                    .iter()
                    .filter(|other| other.id() != e.id() && other.is_alive())
                    .min_by_key(|other| {
                        let boss = other
                            .as_living_entity()
                            .is_some_and(|l| l.get_max_health() > 100.);
                        (
                            !boss,
                            other.position().distance_squared(e.position()) as i32,
                        )
                    });
                mob.set_target(enemy);
                if self.id == 26 && pulse {
                    if let Some(enemy) = enemy {
                        let delta = enemy.position() - e.position();
                        if delta.length_squared() < 9. {
                            hit(p, w, enemy.as_ref(), 3.);
                        } else {
                            push(
                                e.as_ref(),
                                delta.normalize_or_zero() * 0.32 + DVec3::Y * 0.22,
                            );
                        }
                    } else {
                        push(e.as_ref(), DVec3::Y * 0.27);
                    }
                }
            }
            if pulse && !last {
                use std::fmt::Write as _;
                let mut cue = format!("band {} {}", p.id(), self.id);
                for member in self.seen.iter().take(24) {
                    let _ = write!(cue, " {member}");
                }
                for viewer in allies(w, here, super::FX_RANGE) {
                    viewer.send_packet(super::message(&cue));
                }
            }
            return;
        }
        match skill {
            (Assassin, 23 | 25) if self.age == 0 => {
                effect(p.as_ref(), effect::INVISIBILITY, self.duration as i32, 0);
                effect(p.as_ref(), effect::SPEED, self.duration as i32, 3);
            }
            (Druid, 24 | 26) if pulse => {
                for ally in allies(w, center, radius) {
                    ally.heal_from(p, 3.);
                    if self.class == Druid {
                        effect(ally.as_ref(), effect::SATURATION, 1, 0);
                    }
                }
            }
            _ => {}
        }
        for e in &targets {
            let Some(l) = e.as_living_entity() else {
                continue;
            };
            let target = e.as_ref();
            let away = (e.position() - center).normalize_or_zero();
            match skill {
                (Mage, 23) => {
                    if last {
                        if hit(p, w, target, 36.) && e.is_alive() {
                            self.seen.push(e.id());
                        }
                        e.set_remaining_fire_ticks(160);
                        let radial = (away * DVec3::new(1., 0., 1.)).normalize_or_zero();
                        push(target, radial * 0.5 + DVec3::Y * 0.45);
                    } else {
                        push(
                            target,
                            ((center + DVec3::Y * 4. - e.position()) * 0.2).clamp_length_max(1.4)
                                + DVec3::Y * 0.18,
                        );
                    }
                }
                (Mage, 25) => {
                    let d = e.position() - center;
                    if d.z >= -5. && d.z <= 10. - d.x.abs() * 1.7321 {
                        if pulse {
                            hit(p, w, target, 14.);
                        }
                        e.set_remaining_fire_ticks(100);
                        push(target, -away * 0.4 + DVec3::Y * 0.3);
                    }
                }
                (Druid, 24 | 26) => {
                    effect(l, effect::SLOWNESS, 30, 8);
                    push(target, -away * 0.1);
                }
                _ => {}
            }
        }
        if skill == (Mage, 23) && last && !self.seen.is_empty() {
            use std::fmt::Write as _;
            self.duration += 2 * SECOND;
            let mut packet = String::from("fuses");
            for id in &self.seen {
                let _ = write!(packet, " {id}");
            }
            for viewer in allies(w, self.end, 96.) {
                viewer.send_packet(super::message(&packet));
            }
            super::shared::report(
                p,
                &format!("Second Sun · {} living fuses · 2s", self.seen.len()),
            );
        }
    }

    fn detonate(&mut self, p: &Arc<Player>, w: &World) {
        use std::fmt::Write as _;
        // Snapshot survivors before applying splash so nearby fuses go off together.
        let origins: Vec<_> = self
            .seen
            .iter()
            .filter_map(|id| w.get_entity_by_id(*id))
            .filter(|e| e.is_alive())
            .map(|e| (e.id(), e.position()))
            .collect();
        if origins.is_empty() {
            return;
        }
        let mut packet = String::from("nova");
        let mut victims = super::FxHashMap::default();
        for (id, pos) in origins {
            let _ = write!(packet, " {id}");
            for target in nearby(w, pos, 7.) {
                if target.as_living_entity().is_some() {
                    victims.insert(target.id(), target);
                }
            }
        }
        for viewer in allies(w, self.end, 96.) {
            viewer.send_packet(super::message(&packet));
        }
        for target in victims.into_values() {
            hit(p, w, target.as_ref(), 24.);
        }
    }
}

impl PowerBook {
    /// Entity ids are server-wide. Each rehearsal refreshes membership every five ticks.
    pub(crate) fn in_band(&self, source: i32) -> bool {
        self.running.lock().iter().any(|cast| {
            cast.class == Bard && matches!(cast.id, 24 | 26) && cast.seen.contains(&source)
        })
    }
}
