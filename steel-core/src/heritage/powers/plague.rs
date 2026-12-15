//! Assassin contagion. Snapshot every source before infecting any target.
use super::{
    Arc, Cast, Entity, MobEffectCategory, MobEffectInstance, MobEffectRef, Player, PowerBook,
    SECOND, World, WorldAabb, allies, cleanse, effect, hit, message, shared::report,
};
use std::fmt::Write as _;
use std::sync::atomic::Ordering;

fn collect(dose: &mut Vec<(MobEffectRef, i32)>, effects: Vec<MobEffectInstance>) {
    for m in effects {
        if !matches!(m.effect().category, MobEffectCategory::Harmful) {
            continue;
        }
        if let Some((_, level)) = dose
            .iter_mut()
            .find(|(kind, _)| std::ptr::eq(*kind, m.effect()))
        {
            *level = (*level).max(m.amplifier());
        } else {
            dose.push((m.effect(), m.amplifier()));
        }
    }
}

fn triple(level: i32) -> i32 {
    (level.clamp(0, 255) * 3 + 2).min(255)
}

impl Cast {
    pub(super) fn plague(&mut self, p: &Arc<Player>, w: &World, book: &PowerBook, now: u64) {
        let king = self.id == 24;
        if (king && self.age != 0) || !self.age.is_multiple_of(SECOND) {
            return;
        }
        let here = p.position();
        let party = allies(w, here, 20.);
        for ally in &party {
            collect(&mut self.toxins, cleanse(ally.as_ref()));
        }
        let mut targets = Vec::new();
        // After recruitment closes, keep existing clouds only. An unloaded,
        // defeated or distant host has left this battle.
        if !king {
            for id in &self.seen {
                if let Some(e) = w.get_entity_by_id(*id)
                    && e.is_alive()
                    && e.position().distance_squared(here) <= 64. * 64.
                {
                    targets.push(e);
                }
            }
        }
        if king || self.age < 60 * SECOND {
            let radius = if king { 20. } else { 32. };
            let d = 2. * radius;
            for e in w.get_entities_in_aabb_matching(&WorldAabb::of_size(here, d, d, d), |e| {
                e.is_alive()
                    && e.as_player().is_none()
                    && e.as_living_entity().is_some()
                    && !e.base().temporary_summon.load(Ordering::Relaxed)
                    && e.position().distance_squared(here) <= radius * radius
            }) {
                if e.is_enemy() || e.is_monster() {
                    if king || !self.seen.contains(&e.id()) {
                        targets.push(e);
                    }
                } else if king && let Some(l) = e.as_living_entity() {
                    collect(&mut self.toxins, l.active_mob_effects());
                }
            }
        }
        let mut strength = None;
        for e in &targets {
            if let Some(l) = e.as_living_entity() {
                collect(&mut self.toxins, l.active_mob_effects());
                if !king && let Some(buff) = l.mob_effect(effect::STRENGTH) {
                    strength = Some(strength.unwrap_or(0).max(buff.amplifier()));
                    super::dispel(l, effect::STRENGTH);
                }
            }
        }
        if king && self.toxins.is_empty() {
            self.duration = 0;
            if let Some(t) = book.timers.lock().get_mut(&p.uuid()) {
                t.ready.remove(&24);
            }
            p.send_packet(message("cool 24 0"));
            report(
                p,
                "Plague King · no harmful effects within 20 blocks · ready",
            );
            return;
        }
        self.seen.clear();
        let mut drains = 0;
        for e in targets {
            let Some(l) = e.as_living_entity() else {
                continue;
            };
            self.seen.push(e.id());
            for &(kind, level) in &self.toxins {
                if king {
                    effect(l, kind, 400, triple(level));
                } else {
                    effect(l, kind, 40, level);
                }
            }
            if !king {
                // Expire before the next sample so our own weakness cannot seed the dose.
                effect(l, effect::WEAKNESS, 19, 4);
                if hit(p, w, e.as_ref(), 6.) {
                    drains += 1;
                }
            }
        }
        if king {
            report(
                p,
                &format!(
                    "Plague King · {} effects ×3 · {} enemies",
                    self.toxins.len(),
                    self.seen.len()
                ),
            );
            return;
        }
        for ally in party {
            if let Some(level) = strength {
                effect(ally.as_ref(), effect::STRENGTH, 100, level);
            }
            if drains > 0 {
                ally.heal_from(p, drains as f32);
            }
        }
        if self.age + SECOND >= self.duration && !self.seen.is_empty() {
            self.duration += 5 * SECOND;
            let cooldown = self.duration - self.age + 5 * SECOND;
            if let Some(t) = book.timers.lock().get_mut(&p.uuid()) {
                t.ready.insert(26, now + cooldown);
            }
            p.send_packet(message(&format!("cool 26 {cooldown}")));
        }
        if self.age > 0 {
            self.plague_targets(p, w);
        }
    }

    pub(super) fn plague_targets(&self, p: &Player, w: &World) {
        let viewers = allies(w, p.position(), super::FX_RANGE);
        let mut chunks = self.seen.chunks(90);
        let mut first = true;
        loop {
            let mut cue = format!(
                "clouds {} {} {} {}",
                p.id(),
                self.id,
                self.duration,
                u8::from(first)
            );
            for id in chunks.next().unwrap_or_default() {
                let _ = write!(cue, " {id}");
            }
            for viewer in &viewers {
                viewer.send_packet(message(&cue));
            }
            if chunks.len() == 0 {
                break;
            }
            first = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dose_keeps_strongest_harmful_level_and_triples_one_based() {
        let mut dose = Vec::new();
        collect(
            &mut dose,
            vec![
                MobEffectInstance::with_duration(effect::SPEED, 100, 1),
                MobEffectInstance::with_duration(effect::POISON, 60, 1),
                MobEffectInstance::with_duration(effect::POISON, 100, 0),
            ],
        );
        assert_eq!(dose.len(), 1);
        assert!(std::ptr::eq(dose[0].0, effect::POISON));
        assert_eq!(triple(dose[0].1), 5);
        assert_eq!(triple(0), 2);
        assert_eq!(triple(i32::MAX), 255);
    }

    #[test]
    fn transfer_cleanses_party_and_garden_steals_strength() {
        use super::super::{Assassin, DVec3, LivingEntity};
        use crate::{
            behavior::init_behaviors,
            entity::{entities::WitchEntity, init_entities, next_entity_id},
            player::ResetReason,
            test_support::{TestPlayerBuilder, fresh_test_world, insert_ready_full_chunk},
        };
        use steel_registry::{init_vanilla_registry, vanilla_entities};
        use steel_utils::ChunkPos;
        init_vanilla_registry();
        init_behaviors();
        init_entities();
        let fixture = fresh_test_world("plague_party");
        let w = &fixture.world;
        insert_ready_full_chunk(w, ChunkPos::new(0, 0));
        let at = DVec3::new(8.5, 64., 8.5);
        let player = |name| {
            let p = TestPlayerBuilder::new(Arc::clone(w), name, next_entity_id()).build();
            assert!(w.add_player(Arc::clone(&p), ResetReason::InitialJoin));
            p.teleport_to(at).unwrap();
            p
        };
        let caster = player("Caster");
        let ally = player("Ally");
        let witch = Arc::new(WitchEntity::new(
            &vanilla_entities::WITCH,
            next_entity_id(),
            at,
            Arc::downgrade(w),
        ));
        w.try_add_entity(Arc::<WitchEntity>::clone(&witch)).unwrap();
        let book = PowerBook::default();
        effect(ally.as_ref(), effect::SLOWNESS, 100, 1);
        effect(witch.as_ref(), effect::WEAKNESS, 100, 0);
        Cast::new(&caster, w, Assassin, 24, 400).plague(&caster, w, &book, 0);
        assert!(ally.mob_effect(effect::SLOWNESS).is_none());
        assert_eq!(witch.mob_effect(effect::SLOWNESS).unwrap().amplifier(), 5);
        assert_eq!(witch.mob_effect(effect::WEAKNESS).unwrap().amplifier(), 2);
        assert!(witch.mob_effect(effect::POISON).is_none());
        effect(witch.as_ref(), effect::STRENGTH, 100, 1);
        ally.set_health(10.);
        let mut garden = Cast::new(&caster, w, Assassin, 26, 1200);
        garden.plague(&caster, w, &book, 1);
        assert_eq!(ally.mob_effect(effect::STRENGTH).unwrap().amplifier(), 1);
        assert!(witch.mob_effect(effect::STRENGTH).is_none());
        assert_eq!(ally.get_health(), 11.);
        caster.teleport_to(at + DVec3::X * 40.).unwrap();
        garden.age = 1180;
        garden.plague(&caster, w, &book, 1181);
        assert!(garden.duration > 1200);
        assert_eq!(garden.seen, vec![witch.id()]);
        caster.teleport_to(at + DVec3::X * 70.).unwrap();
        garden.age = 1200;
        garden.plague(&caster, w, &book, 1201);
        assert!(garden.seen.is_empty());
    }
}
