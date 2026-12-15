//! Session-only allies. No NBT, no loot, no persistent owner changes.
use super::{
    Arc, Cast, DVec3, Druid, Entity, Paladin, Player, PowerBook, SECOND, SharedEntity, Weak, World,
    allies,
};
use crate::entity::{
    Mob, RemovalReason, TamableAnimal,
    entities::{IronGolemEntity, WolfEntity},
    next_entity_id,
};
use std::sync::atomic::Ordering;
use steel_registry::vanilla_entities;

const PACK_SIZE: usize = 12;
const MOON_PACK: usize = 10;
const SENTRY_TIME: u64 = 30 * SECOND;
const SUMMON_LIMIT: usize = 64;

pub(super) struct Ally {
    entity: Weak<dyn Entity>,
    keeper: Weak<Player>,
    until: u64,
    flying: bool,
    angle: f64,
}
impl PowerBook {
    pub(super) fn summon(
        &self,
        p: &Arc<Player>,
        w: &Arc<World>,
        count: usize,
        flying: bool,
        now: u64,
        duration: u64,
    ) {
        let until = now + duration;
        let mut spawned = 0;
        let party = self.summons.lock();
        let remaining = SUMMON_LIMIT.saturating_sub(party.len());
        // Successive packs need distinct orbit slots, including on the same tick.
        let existing = party
            .iter()
            .filter(|a| a.keeper.ptr_eq(&Arc::downgrade(p)) && a.flying == flying)
            .count();
        drop(party);
        const GOLDEN_ANGLE: f64 = 2.399_963_229_728_653;
        let offset = existing as f64 * GOLDEN_ANGLE;
        for i in 0..count.min(remaining) {
            let angle = offset + std::f64::consts::TAU * (i as f64 + 0.5) / count as f64;
            let pos = p.position()
                + DVec3::new(
                    angle.cos() * 3.,
                    if flying { 1.5 } else { 0. },
                    angle.sin() * 3.,
                );
            let id = next_entity_id();
            let ally: SharedEntity = if flying {
                let wolf = WolfEntity::new(&vanilla_entities::WOLF, id, pos, Arc::downgrade(w));
                wolf.tame(p);
                wolf.set_no_gravity(true);
                wolf.set_no_ai(true);
                Arc::new(wolf)
            } else {
                let golem =
                    IronGolemEntity::new(&vanilla_entities::IRON_GOLEM, id, pos, Arc::downgrade(w));
                golem.set_player_created(true);
                Arc::new(golem)
            };
            if !ally.is_free(DVec3::ZERO) {
                continue;
            }
            ally.base().temporary_summon.store(true, Ordering::Relaxed);
            ally.set_invulnerable(true);
            ally.set_glowing_tag(true);
            let entry = Ally {
                entity: Arc::downgrade(&ally),
                keeper: Arc::downgrade(p),
                until,
                flying,
                angle,
            };
            match w.try_add_entity(ally) {
                Ok(()) => {
                    spawned += 1;
                    self.summons.lock().push(entry);
                }
                Err(error) => log::debug!("Cannot summon ally: {error:?}"),
            }
        }
        if spawned > 0 {
            super::reactions::accent(
                p.id(),
                super::reactions::Accent::Summon {
                    count: spawned,
                    flying,
                    duration,
                },
            );
        }
    }
    pub(super) fn update_allies(&self, now: u64) {
        let mut party = std::mem::take(&mut *self.summons.lock());
        party.retain(|ally| {
            let Some(e) = ally.entity.upgrade() else {
                return false;
            };
            if e.is_removed() {
                return false;
            }
            let keeper = ally.keeper.upgrade().filter(|p| {
                p.has_joined_world()
                    && Entity::is_alive(p.as_ref())
                    && e.level().is_some_and(|w| Arc::ptr_eq(&w, &p.get_world()))
            });
            let Some(p) = keeper.filter(|_| now < ally.until) else {
                e.set_removed(RemovalReason::Discarded);
                return false;
            };
            if ally.flying && now.is_multiple_of(2) {
                // A separate orbit slot keeps the pack out of the caster’s camera.
                let phase = ally.angle + (now % 400) as f64 * std::f64::consts::TAU / 200.;
                let radial = DVec3::new(phase.cos(), 0., phase.sin());
                let dest = p.position() + radial * 4. + DVec3::Y * (1.6 + (2. * phase).sin());
                let delta = dest - e.position();
                let velocity = (delta * 0.32).clamp_length_max(1.1);
                if let Err(error) = e.try_set_position(e.position() + velocity) {
                    log::debug!("Spectral pack movement failed: {error}");
                }
                e.set_rotation(((-velocity.x).atan2(velocity.z).to_degrees() as f32, 0.));
            }
            true
        });
        self.summons.lock().extend(party);
    }
}
impl Cast {
    pub(super) fn summon_allies(
        &self,
        p: &Arc<Player>,
        w: &Arc<World>,
        book: &PowerBook,
        now: u64,
    ) {
        let _recording = super::reactions::Recording::begin(book, p, self);
        match (self.class, self.id) {
            (Druid, 23) => book.summon(p, w, PACK_SIZE, true, now, self.duration),
            (Druid, 25) => {
                for a in allies(w, p.position(), 24.) {
                    book.summon(&a, w, MOON_PACK, true, now, self.duration);
                }
            }
            (Druid, 13 | 20 | 28) => book.summon(
                p,
                w,
                if self.id == 20 { 3 } else { 1 },
                true,
                now,
                self.duration,
            ),
            (Paladin, 25) => book.summon(p, w, 4, false, now, self.duration),
            _ => {}
        }
    }
    pub(super) fn intercede(&self, p: &Arc<Player>, w: &Arc<World>, book: &PowerBook, now: u64) {
        if self.class == Paladin && self.id == 23 {
            let saves = std::mem::take(&mut *self.power.lock()) as usize;
            if saves > 0 {
                let _recording = super::reactions::Recording::begin(book, p, self);
                book.summon(p, w, saves, false, now, SENTRY_TIME);
            }
        }
    }
}

impl Cast {
    pub(super) fn fly_pack(&mut self, p: &Arc<Player>, w: &World) {
        use super::{effect, hit, nearby, push, techniques};
        use steel_utils::BlockPos;
        if self.age == 0 {
            self.seen = allies(w, p.position(), 24.)
                .iter()
                .filter(|a| self.id == 25 || a.id() == p.id())
                .map(|a| a.id())
                .collect();
        }
        let mut struck = Vec::new();
        for id in &self.seen {
            let Some(ally) = w.players.get_by_entity_id(*id) else {
                continue;
            };
            if ally.is_spectator() || !Entity::is_alive(ally.as_ref()) || ally.is_passenger() {
                continue;
            }
            let at = ally.position();
            let heading = ally.look_angle();
            let input = ally.last_client_input();
            if self.age.is_multiple_of(SECOND) {
                effect(ally.as_ref(), effect::SLOW_FALLING, 60, 0);
                for victim in nearby(w, at, 24.)
                    .into_iter()
                    .filter(|e| e.as_living_entity().is_some())
                    .take(if self.id == 25 { MOON_PACK } else { PACK_SIZE })
                {
                    if struck.contains(&victim.id()) {
                        continue;
                    }
                    struck.push(victim.id());
                    hit(p, w, victim.as_ref(), 10.);
                    push(victim.as_ref(), -DVec3::Y);
                }
            }
            if input.jump() || input.forward() && !ally.on_ground() {
                let lift = if input.jump() { 0.35 } else { 0.04 };
                let speed = if input.forward() { 0.42 } else { 0. };
                let velocity = heading * speed + DVec3::Y * lift;
                if self.id == 25
                    && input.forward()
                    && ally.is_crouching()
                    && !ally.is_free(heading * 0.8)
                {
                    for step in 1..=32 {
                        let delta = heading * f64::from(step);
                        let dest = at + delta;
                        let block = BlockPos::from(dest);
                        if !w.is_in_world_bounds(block)
                            || !w.is_loaded(block)
                            || !w
                                .world_border_snapshot()
                                .is_within_bounds(ally.bounding_box().translate(delta))
                        {
                            break;
                        }
                        if ally.is_free(delta) && techniques::blink(&ally, dest) {
                            for watcher in allies(w, dest, 48.) {
                                watcher.send_packet(super::message(&format!(
                                    "arrival {:.2} {:.2} {:.2}",
                                    dest.x, dest.y, dest.z
                                )));
                            }
                            break;
                        }
                    }
                }
                push(ally.as_ref(), velocity);
                ally.reset_fall_distance();
            }
        }
    }
}
