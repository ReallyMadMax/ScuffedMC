//! Opt-in ally movement and one-hit intercession.
use super::{
    Arc, Cast, DVec3, DamageSource, Entity, LivingEntity, Player, PowerBook, World, effect,
    message, nearby, shared::report, techniques::blink, vanilla_damage_types,
};
use glam::Vec3;
use steel_registry::vanilla_blocks as b;

use crate::entity::entities::{
    EvokerEntity, IllusionerEntity, mobs::hostile::illager::spellcaster::SpellcasterIllager,
};
use steel_utils::Downcast as _;

fn caster(e: &dyn Entity) -> Option<&dyn SpellcasterIllager> {
    if let Some(evoker) = e.downcast_ref::<EvokerEntity>() {
        return Some(evoker);
    }
    e.downcast_ref::<IllusionerEntity>()
        .map(|illusioner| illusioner as &dyn SpellcasterIllager)
}

fn threatens_friend(e: &dyn Entity, p: &Player) -> bool {
    caster(e).is_some_and(SpellcasterIllager::preparing_attack)
        && e.as_mob().and_then(|m| m.target()).is_some_and(|target| {
            target.id() != p.id()
                && target.is_alive()
                && target.as_player().is_some_and(|a| !a.is_spectator())
                && target.position().distance_squared(p.position()) <= 24. * 24.
        })
}

fn aimed_attack(e: &dyn Entity, ally: &Player) -> bool {
    if e.as_projectile().is_some() {
        if !e
            .projectile_owner()
            .is_some_and(|o| o.is_monster() || o.is_enemy())
        {
            return false;
        }
        let delta = ally.position() + DVec3::Y * 0.95 - e.position();
        let v = e.velocity();
        if v.length_squared() < 0.001 {
            return false;
        }
        let ticks = delta.dot(v) / v.length_squared();
        return (0.0..=20.).contains(&ticks) && (delta - v * ticks).length_squared() < 1.44;
    }
    let Some(m) = e.as_mob() else {
        return false;
    };
    if !m.target().is_some_and(|t| t.id() == ally.id()) {
        return false;
    }
    m.is_using_item()
        || caster(e).is_some_and(SpellcasterIllager::preparing_attack)
        || (m.is_within_melee_attack_range(ally) && m.has_line_of_sight(ally))
}

fn warn(p: &Player, ally: &Player, w: &World) -> bool {
    let at = ally.position();
    let danger = w.get_entities_in_aabb_matching(&ally.bounding_box().inflate(24.), |e| {
        e.is_alive()
            && (e.is_enemy() || e.is_monster() || e.as_projectile().is_some())
            && e.position().distance_squared(at) <= 24. * 24.
            && aimed_attack(e, ally)
    });
    let Some(source) = danger.first() else {
        return false;
    };
    let attacker = source.projectile_owner().map_or(source.id(), |m| m.id());
    p.send_packet(message(&format!("danger {attacker}")));
    report(
        p,
        &format!("Sentinel · attack on {}", ally.gameprofile.name()),
    );
    true
}

fn war_horn(p: &Arc<Player>, w: &World) -> usize {
    let mut drawn = 0;
    let user: crate::entity::SharedEntity = Arc::<Player>::clone(p);
    for e in w.get_entities_in_aabb_matching(&p.bounding_box().inflate(24.), |e| {
        (e.is_enemy() || e.is_monster())
            && e.is_alive()
            && e.position().distance_squared(p.position()) <= 24. * 24.
    }) {
        let Some(mob) = e.as_mob() else {
            continue;
        };
        if !mob.target().is_some_and(|victim| {
            victim.entity_type() == &mobs::VILLAGER
                || victim.entity_type() == &mobs::WANDERING_TRADER
        }) {
            continue;
        }
        if let Some(path) = e.as_pathfinder_mob() {
            mob.mob_base()
                .target_selector()
                .lock()
                .interrupt_running(path, 100);
            mob.mob_base()
                .goal_selector()
                .lock()
                .interrupt_running(path, 0);
            path.move_to_pos_with_reach(p.position(), 1, 1.2);
        }
        mob.set_target(None);
        mob.set_target(Some(&user));
        drawn += 1;
    }
    drawn
}

impl Cast {
    pub(super) fn guardian(&mut self, p: &Arc<Player>, w: &Arc<World>, book: &PowerBook, now: u64) {
        let first = self.age == 0;
        let here = p.position();
        if matches!(self.id, 13 | 16) {
            let amount = std::mem::take(&mut *self.power.lock());
            if amount > 0. {
                p.hurt(
                    w,
                    &DamageSource::environment(&vanilla_damage_types::MAGIC),
                    amount,
                );
                report(p, &format!("Guardian · intercepted {amount:.1} damage"));
                self.duration = self.age;
                return;
            }
        }
        if self.age >= self.duration {
            return;
        }
        if self.id == 27 && first {
            self.end = here;
            self.landmark.part(
                w,
                here - DVec3::new(0.65, 0., 0.65),
                &b::GOLD_BLOCK,
                Vec3::new(1.3, 0.1, 1.3),
            );
            self.landmark.part(
                w,
                here - DVec3::new(0.09, 0., 0.09),
                &b::END_ROD,
                Vec3::new(0.18, 2.5, 0.18),
            );
            self.landmark.part(
                w,
                here + DVec3::new(-0.45, 1.1, -0.08),
                &b::LAPIS_BLOCK,
                Vec3::new(0.9, 1.1, 0.16),
            );
            report(p, "Keystone · crouch to recall a crouching ally");
            return;
        }
        let ally = self.bound.upgrade().filter(|a| {
            a.has_joined_world()
                && Entity::is_alive(a.as_ref())
                && !a.is_spectator()
                && Arc::ptr_eq(w, &a.get_world())
                && a.position().distance_squared(here) <= 24. * 24.
        });
        let Some(ally) = ally else {
            if first {
                report(p, "Have an ally stand within 24 blocks.");
            }
            return;
        };
        let dest = ally.position();
        match self.id {
            1 if first => {
                let front = dest + ally.look_angle().with_y(0.).normalize_or_zero() * 1.5;
                if !blink(p, front) {
                    report(p, "Interpose · path blocked");
                }
            }
            3 if self.age.is_multiple_of(4) => {
                for enemy in nearby(w, dest, 24.) {
                    if enemy
                        .as_mob()
                        .and_then(|m| m.target())
                        .is_some_and(|t| t.id() == ally.id())
                        && let Some(l) = enemy.as_living_entity()
                    {
                        effect(l, effect::GLOWING, 15, 0);
                    }
                }
            }
            11 if self.seen.is_empty() && warn(p, ally.as_ref(), w) => {
                self.seen.push(ally.id());
            }
            10 if self.age.is_multiple_of(5) && p.is_sprinting() => {
                effect(ally.as_ref(), effect::SPEED, 12, 1)
            }
            5 | 13 | 16 | 27 if self.seen.is_empty() => {
                if first {
                    report(&ally, "Crouch to accept a Paladin rescue");
                    report(
                        p,
                        if self.id == 5 {
                            "Rescue · waiting for ally to crouch"
                        } else {
                            "Both players crouch to swap places"
                        },
                    );
                }
                if !ally.is_crouching()
                    || (self.id != 5 && !p.is_crouching())
                    || p.is_passenger()
                    || ally.is_passenger()
                    || p.is_awaiting_teleport()
                    || ally.is_awaiting_teleport()
                {
                    return;
                }
                let swap = matches!(self.id, 13 | 16);
                let to = if self.id == 27 { self.end } else { here };
                if dest.distance_squared(to) > 32. * 32. || (swap && !p.is_free(dest - here)) {
                    return;
                }
                if !blink(&ally, to) {
                    return;
                }
                if swap {
                    if !blink(p, dest) {
                        let _ = blink(&ally, dest);
                        return;
                    }
                    book.ward(&ally, self, now + self.duration - self.age);
                    report(p, "Guardian · next hit redirected to you");
                    report(&ally, "Guardian · next hit intercepted");
                } else {
                    report(p, "Ally recalled");
                    if self.id == 5 {
                        effect(ally.as_ref(), effect::FIRE_RESISTANCE, 120, 0);
                    }
                }
                if self.id == 16 {
                    p.clear_fire();
                }
                if self.id == 5 || self.id == 16 {
                    ally.clear_fire();
                }
                self.seen.push(ally.id());
                if !swap {
                    self.duration = self.age + 1;
                }
            }
            _ => {}
        }
    }
}

use super::{Paladin, SECOND, allies, cleanse, push, techniques::reflect};
use steel_registry::vanilla_entities as mobs;

#[derive(Default)]
pub(super) struct Brands {
    marks: Vec<(i32, u64)>,
    interrupted: Option<(i32, u64)>,
}
impl Brands {
    pub(super) fn live(&mut self, now: u64) -> bool {
        self.marks.retain(|(_, until)| *until > now);
        self.interrupted = self.interrupted.filter(|(_, until)| *until > now);
        !self.marks.is_empty() || self.interrupted.is_some()
    }
    fn add(&mut self, id: i32, now: u64) {
        self.marks.retain(|(other, _)| *other != id);
        self.marks.insert(0, (id, now + 30 * SECOND));
        self.marks.truncate(12);
    }
}
impl PowerBook {
    fn brand(&self, p: &Player, target: &dyn Entity, now: u64) {
        if !(target.is_enemy() || target.is_monster()) {
            return;
        }
        self.brands
            .lock()
            .entry(p.uuid())
            .or_default()
            .add(target.id(), now);
        if let Some(l) = target.as_living_entity() {
            effect(l, effect::GLOWING, 600, 0);
        }
    }
    pub(crate) fn shield_impact(&self, p: &Player, attacker: &dyn Entity) {
        if !attacker.is_enemy() && !attacker.is_monster() {
            return;
        }
        let mut mark = false;
        for c in
            self.running.lock().iter_mut().filter(|c| {
                c.class == Paladin && c.owner.upgrade().is_some_and(|a| a.id() == p.id())
            })
        {
            if matches!(c.id, 14 | 17 | 18 | 21 | 22) {
                mark = true;
                if c.id == 21 {
                    *c.power.lock() = 1.;
                }
                if c.id == 17 && !c.seen.contains(&attacker.id()) && c.seen.len() < 12 {
                    c.seen.push(attacker.id());
                }
            }
            if c.id == 2 {
                *c.power.lock() = 60.;
            }
        }
        if mark {
            self.brand(p, attacker, p.server().current_tick());
            report(p, "Shield · attacker branded");
        }
    }
}
impl Cast {
    pub(super) fn shield(&mut self, p: &Arc<Player>, w: &Arc<World>, book: &PowerBook, now: u64) {
        if self.age >= self.duration {
            return;
        }
        let here = p.position();
        let first = self.age == 0;
        match self.id {
            2 => {
                if p.is_blocking() {
                    *self.power.lock() = 60.;
                }
                if *self.power.lock() > 0. {
                    *self.power.lock() -= 1.;
                    if self.age.is_multiple_of(5) {
                        for ally in allies(w, here, 4.) {
                            effect(ally.as_ref(), effect::RESISTANCE, 12, 1);
                        }
                        self.guard_fx(p, w, here);
                    }
                }
            }
            4 | 6 | 15 | 19 | 20 => {
                if self.id == 4 && !p.is_blocking() {
                    return;
                }
                let input = p.last_client_input();
                if self.id == 6
                    && (input.forward()
                        || input.left()
                        || input.right()
                        || input.backward()
                        || !p.on_ground())
                {
                    return;
                }
                if self.age.is_multiple_of(10) {
                    self.guard_fx(p, w, here);
                }
                let facing = p.look_angle().with_y(0.).normalize_or_zero();
                for shot in nearby(w, here, 5.) {
                    if shot.as_projectile().is_none()
                        || shot.projectile_owner_uuid() == Some(p.uuid())
                        || shot
                            .projectile_owner()
                            .is_some_and(|o| o.as_player().is_some())
                    {
                        continue;
                    }
                    let delta = shot.position() - here;
                    if delta.dot(shot.velocity()) >= 0. {
                        continue;
                    }
                    if matches!(self.id, 4 | 6)
                        && (delta.dot(facing) < 0. || delta.dot(facing) > 2.8 || delta.y > 3.)
                    {
                        continue;
                    }
                    if self.id == 4 && !shot.is_abstract_arrow() {
                        continue;
                    }
                    if let Some(owner) = shot.projectile_owner() {
                        book.brand(p, owner.as_ref(), now);
                    }
                    if matches!(self.id, 4 | 19) {
                        reflect(p, shot.as_ref());
                        report(p, "Shield · reflected");
                    } else {
                        shot.set_removed(crate::entity::RemovalReason::Discarded);
                        self.recruits = (self.recruits + 1).min(4);
                        for ally in allies(w, here, 5.) {
                            effect(
                                ally.as_ref(),
                                effect::ABSORPTION,
                                120,
                                self.recruits as i32 - 1,
                            );
                            if self.id == 20 {
                                cleanse(ally.as_ref());
                            }
                        }
                        report(p, "Shield · projectile absorbed");
                    }
                }
            }
            7 | 21 => {
                let clap = self.id == 21;
                if clap {
                    if std::mem::take(&mut *self.power.lock()) <= 0. {
                        return;
                    }
                } else if !self.seen.is_empty() {
                    return;
                }
                let mut silenced = 0;
                for t in w.get_entities_in_aabb_matching(&p.bounding_box().inflate(16.), |e| {
                    e.is_alive()
                        && e.position().distance_squared(here) <= 256.
                        && caster(e).is_some()
                        && (clap || threatens_friend(e, p))
                }) {
                    let Some(mage) = caster(t.as_ref()) else {
                        continue;
                    };
                    let interrupted = mage.silence_spells(if clap { 60 } else { 1 });
                    if !clap && !interrupted {
                        continue;
                    }
                    silenced += 1;
                    if interrupted {
                        book.brands.lock().entry(p.uuid()).or_default().interrupted =
                            Some((t.id(), now + SECOND * 30));
                        book.brand(p, t.as_ref(), now);
                    }
                    let cue = format!("silence {} {} {}", p.id(), t.id(), self.id);
                    for viewer in allies(w, here, 64.) {
                        viewer.send_packet(message(&cue));
                    }
                    if !clap {
                        self.seen.push(t.id());
                        report(p, "Censure · spell interrupted · Pursuit ready");
                        break;
                    }
                }
                if clap {
                    report(p, &format!("Thunderclap · {silenced} casters silenced"));
                } else if first && self.seen.is_empty() {
                    report(p, "Censure · watching for spells aimed at allies");
                }
            }
            8 if first => {
                let total = war_horn(p, w);
                report(
                    p,
                    &format!("War Horn · {total} attackers drawn off villagers"),
                );
            }
            9 => {
                if first {
                    for i in -3..=3 {
                        let pos = self.end
                            + self.aim.cross(DVec3::Y).normalize_or_zero() * f64::from(i) * 0.55;
                        self.landmark.part(
                            w,
                            pos - DVec3::new(0.2, 0., 0.2),
                            &b::YELLOW_STAINED_GLASS,
                            Vec3::new(0.4, 2.4, 0.4),
                        );
                    }
                }
                if self.age.is_multiple_of(3) {
                    for t in nearby(w, self.end, 2.6)
                        .into_iter()
                        .filter(|e| e.as_mob().is_some())
                    {
                        push(
                            t.as_ref(),
                            (t.position() - self.end).with_y(0.).normalize_or_zero() * 0.65,
                        );
                    }
                }
            }
            12 if first => {
                let last = book
                    .brands
                    .lock()
                    .get(&p.uuid())
                    .and_then(|m| m.interrupted)
                    .filter(|(_, until)| *until > now);
                if let Some(t) = last
                    .and_then(|(id, _)| w.get_entity_by_id(id))
                    .filter(|e| e.is_alive() && e.position().distance_squared(here) < 32. * 32.)
                {
                    blink(
                        p,
                        t.position() + (here - t.position()).with_y(0.).normalize_or_zero() * 1.5,
                    );
                } else {
                    report(p, "Pursuit · interrupt a spellcaster first");
                }
            }
            14 | 17 | 18 | 22 => {
                if first {
                    report(
                        p,
                        match self.id {
                            17 => "Storm Rod · block a hit to call lightning",
                            18 | 22 => "Strike a hostile to unleash lightning on your brands",
                            _ => "Block to brand foes. Strike to unleash lightning.",
                        },
                    );
                    if matches!(self.id, 18 | 22) {
                        for t in nearby(w, here, 16.)
                            .into_iter()
                            .filter(|e| e.as_mob().is_some() && p.has_line_of_sight(e.as_ref()))
                            .take(5)
                        {
                            book.brand(p, t.as_ref(), now);
                        }
                    }
                }
                if self.id == 17 && !self.seen.is_empty() {
                    self.discharge(p, w, 10.);
                    self.seen.clear();
                }
                if self.id == 17 || *self.power.lock() <= 0. {
                    return;
                }
                let delay = {
                    let mut charge = self.power.lock();
                    *charge -= 1.;
                    *charge
                };
                if self.id == 18 && !self.seen.is_empty() {
                    if delay == 0. {
                        self.verdict_jump(p, w);
                    }
                    return;
                }
                if delay > 0. && self.id != 22 {
                    return;
                }
                let mut brands = book.brands.lock();
                let Some(m) = brands.get_mut(&p.uuid()) else {
                    return;
                };
                m.live(now);
                self.seen = m
                    .marks
                    .iter()
                    .filter_map(|(id, _)| {
                        w.get_entity_by_id(*id)
                            .filter(|e| {
                                e.is_alive() && e.position().distance_squared(here) < 32. * 32.
                            })
                            .map(|_| *id)
                    })
                    .collect();
                drop(brands);
                if self.seen.is_empty() {
                    return;
                }
                if self.id == 18 {
                    self.end = here;
                    self.verdict_jump(p, w);
                    return;
                }
                if self.id == 22 {
                    if delay % 2. == 0. {
                        self.draw_to_brands(w, delay == 0.);
                    }
                    if delay > 0. {
                        return;
                    }
                }
                self.discharge(p, w, 10.);
            }
            _ => {}
        }
    }
    // Each jump starts at the previous impact, even if that mob died.
    fn verdict_jump(&mut self, p: &Arc<Player>, w: &World) {
        let next = self
            .seen
            .iter()
            .filter_map(|id| w.get_entity_by_id(*id))
            .filter(|e| {
                e.is_alive()
                    && (e.is_enemy() || e.is_monster())
                    && e.position().distance_squared(p.position()) <= 32. * 32.
            })
            .min_by(|a, b| {
                a.position()
                    .distance_squared(self.end)
                    .total_cmp(&b.position().distance_squared(self.end))
            });
        let Some(target) = next else {
            self.seen.clear();
            return;
        };
        self.end = target.position();
        let mut remaining = std::mem::replace(&mut self.seen, vec![target.id()]);
        remaining.retain(|id| *id != target.id());
        self.discharge(p, w, 10.);
        self.seen = remaining;
        let shield = steel_registry::item_stack::ItemStack::with_count(
            &steel_registry::vanilla_items::SHIELD,
            1,
        );
        if p.is_item_on_cooldown(&shield) {
            p.add_item_cooldown(&shield, 0);
        }
        effect(p.as_ref(), effect::ABSORPTION, 100, 0);
        if !self.seen.is_empty() {
            *self.power.lock() = 4.;
        }
    }

    fn draw_to_brands(&mut self, w: &World, impact: bool) {
        let anchors: Vec<_> = self
            .seen
            .iter()
            .filter_map(|id| w.get_entity_by_id(*id))
            .map(|e| e.position())
            .collect();
        let mut pulled = Vec::new();
        for at in &anchors {
            for t in nearby(w, *at, 7.) {
                if t.as_mob().is_none() || self.seen.contains(&t.id()) || pulled.contains(&t.id()) {
                    continue;
                }
                let delta = anchors
                    .iter()
                    .map(|a| *a - t.position())
                    .min_by(|a, b| a.length_squared().total_cmp(&b.length_squared()))
                    .unwrap();
                if impact {
                    if delta.length_squared() <= 3. * 3. && self.seen.len() < 32 {
                        self.seen.push(t.id());
                    }
                } else {
                    pulled.push(t.id());
                    if delta.length_squared() > 1. {
                        push(
                            t.as_ref(),
                            (delta * 0.24).clamp_length_max(0.82) + DVec3::Y * 0.08,
                        );
                    }
                }
            }
        }
    }

    fn guard_fx(&self, p: &Player, w: &World, at: DVec3) {
        let msg = format!("guard {} {}", p.id(), self.id);
        for viewer in allies(w, at, 64.) {
            viewer.send_packet(message(&msg));
        }
    }
}
#[test]
fn brands_expire_and_refresh_without_duplicates() {
    let mut marks = Brands::default();
    marks.add(8, 0);
    marks.add(9, 1);
    marks.add(8, 2);
    assert_eq!(marks.marks.len(), 2);
    assert!(marks.live(30 * SECOND + 1));
    assert_eq!(marks.marks[0].0, 8);
    assert!(!marks.live(30 * SECOND + 2));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        behavior::init_behaviors,
        entity::{
            Mob, SharedEntity,
            entities::{VillagerEntity, ZombieEntity},
            init_entities, next_entity_id,
        },
        player::ResetReason,
        test_support::{TestPlayerBuilder, TestWorld, fresh_test_world, insert_ready_full_chunk},
    };
    use steel_registry::init_vanilla_registry;
    use steel_utils::ChunkPos;
    const AT: DVec3 = DVec3::new(8.5, 64., 8.5);
    fn arena(key: &'static str) -> (TestWorld, Arc<Player>, Arc<Player>) {
        init_vanilla_registry();
        init_behaviors();
        init_entities();
        let fixture = fresh_test_world(key);
        let w = &fixture.world;
        insert_ready_full_chunk(w, ChunkPos::new(0, 0));
        let player = |name, at| {
            let p = TestPlayerBuilder::new(Arc::clone(w), name, next_entity_id()).build();
            assert!(w.add_player(Arc::clone(&p), ResetReason::InitialJoin));
            let _ = p.mark_joined_world();
            p.teleport_to(at).unwrap();
            p
        };
        let a = player("Paladin", AT + DVec3::Z * 4.);
        let b = player("Friend", AT + DVec3::X * 5.);
        (fixture, a, b)
    }

    #[test]
    fn verdict_jumps_once_per_beat_and_ringleader_hits_unmarked_bystanders() {
        let (fixture, p, _) = arena("paladin_chain");
        let w = &fixture.world;
        let spawn = |at| {
            let mob = Arc::new(ZombieEntity::new(
                &mobs::ZOMBIE,
                next_entity_id(),
                at,
                Arc::downgrade(w),
            ));
            w.try_add_entity(Arc::<ZombieEntity>::clone(&mob)).unwrap();
            mob
        };
        let near = spawn(AT + DVec3::Z * 2.);
        let far = spawn(AT - DVec3::Z * 3.);
        let extra = spawn(AT - DVec3::Z * 4.);
        let book = PowerBook::default();
        book.brand(&p, near.as_ref(), 0);
        book.brand(&p, far.as_ref(), 0);
        let shield = steel_registry::item_stack::ItemStack::with_count(
            &steel_registry::vanilla_items::SHIELD,
            1,
        );
        let mut c = Cast::new(&p, w, Paladin, 18, 300);
        *c.power.lock() = 1.;
        for tick in 1..=5 {
            p.add_item_cooldown(&shield, 100);
            c.age = tick;
            c.shield(&p, w, &book, tick);
            assert_eq!(p.is_item_on_cooldown(&shield), tick != 1 && tick != 5);
            assert!(near.get_health() < 20.);
            assert_eq!(far.get_health() < 20., tick == 5);
            assert_eq!(extra.get_health(), 20.);
        }
        let mut ring = Cast::new(&p, w, Paladin, 22, 300);
        ring.age = 1;
        *ring.power.lock() = 1.;
        ring.shield(&p, w, &book, 6);
        assert!(extra.get_health() < 20.);
    }

    #[test]
    fn censure_only_interrupts_during_an_allied_windup_and_clap_prevents_recasting() {
        let (fixture, p, ally) = arena("paladin_silence");
        let w = &fixture.world;
        let mage = Arc::new(EvokerEntity::new(
            &mobs::EVOKER,
            next_entity_id(),
            AT,
            Arc::downgrade(w),
        ));
        let e: SharedEntity = Arc::<EvokerEntity>::clone(&mage);
        w.try_add_entity(Arc::clone(&e)).unwrap();
        let friend: SharedEntity = Arc::<Player>::clone(&ally);
        let user: SharedEntity = Arc::<Player>::clone(&p);
        let book = PowerBook::default();
        let mut c = Cast::new(&p, w, Paladin, 7, 60);
        assert!(mage.set_target(Some(&user)));
        let goals = || {
            mage.mob_base()
                .goal_selector()
                .lock()
                .tick(mage.as_ref(), &e)
        };
        goals();
        assert!(mage.preparing_attack());
        c.shield(&p, w, &book, 0);
        assert!(mage.preparing_attack());
        assert!(c.seen.is_empty());
        assert!(mage.set_target(Some(&friend)));
        assert!(aimed_attack(e.as_ref(), &ally));
        c.age = 1;
        c.shield(&p, w, &book, 1);
        assert!(!mage.is_casting_spell());
        assert!(!mage.preparing_attack());
        assert_eq!(c.seen, [mage.id()]);
        assert!(mage.target().is_some());
        let mut clap = Cast::new(&p, w, Paladin, 21, 300);
        *clap.power.lock() = 1.;
        clap.shield(&p, w, &book, 2);
        assert!(w.entity_manager().stasis.read().is_empty());
        for _ in 0..60 {
            goals();
            assert!(!mage.is_casting_spell());
            mage.tick_spell_casting();
            mage.advance_tick_count();
        }
        assert!(
            w.get_entities_in_aabb_matching(&p.bounding_box().inflate(24.), |t| t.entity_type()
                == &mobs::VEX
                || t.entity_type() == &mobs::EVOKER_FANGS)
                .is_empty()
        );
        goals();
        assert!(mage.preparing_attack());
    }

    #[test]
    fn horn_spares_unrelated_fights_and_sentinel_waits_until_a_melee_threat() {
        let (fixture, p, ally) = arena("paladin_horn");
        let w = &fixture.world;
        let villager: SharedEntity = Arc::new(VillagerEntity::new(
            &mobs::VILLAGER,
            next_entity_id(),
            AT + DVec3::Z,
            Arc::downgrade(w),
        ));
        w.try_add_entity(Arc::clone(&villager)).unwrap();
        let spawn = |at, target: &SharedEntity| {
            let mob = Arc::new(ZombieEntity::new(
                &mobs::ZOMBIE,
                next_entity_id(),
                at,
                Arc::downgrade(w),
            ));
            w.try_add_entity(Arc::<ZombieEntity>::clone(&mob)).unwrap();
            assert!(mob.set_target(Some(target)));
            mob
        };
        let friend: SharedEntity = Arc::<Player>::clone(&ally);
        let a = spawn(AT, &villager);
        let b = spawn(AT + DVec3::Y, &friend);
        let close = spawn(ally.position() + DVec3::X, &friend);
        assert!(!aimed_attack(b.as_ref(), &ally));
        assert!(aimed_attack(close.as_ref(), &ally));
        assert_eq!(war_horn(&p, w), 1);
        assert_eq!(a.target().unwrap().id(), p.id());
        assert_eq!(b.target().unwrap().id(), ally.id());
    }
}
