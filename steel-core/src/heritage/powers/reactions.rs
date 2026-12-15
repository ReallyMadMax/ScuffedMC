//! Short-lived, bounded combat recordings. Store IDs rather than live entity references.
use super::{
    Arc, Archer, Assassin, Bard, Cast, Cleric, DVec3, Druid, Entity, FxHashMap, LivingEntity, Mage,
    Paladin, Player, PowerBook, SECOND, World, allies, hit, nearby,
};
use crate::world::LevelReader as _;
use std::{fmt::Write as _, sync::Weak};

// Damage and healing callbacks run synchronously inside spell application.
// Record the spell once, never the individual impacts of that same cast.
thread_local! {
    static SPELL_RESOLVING:std::cell::Cell<bool>=const {std::cell::Cell::new(false)};
}

pub(super) struct SpellScope(bool);
impl SpellScope {
    pub(super) fn enter() -> Self {
        Self(SPELL_RESOLVING.replace(true))
    }
}
impl Drop for SpellScope {
    fn drop(&mut self) {
        SPELL_RESOLVING.set(self.0);
    }
}

const MAX_RECORDS: usize = 256;
// Observe only consequences of a live cast. Mage spells already have full
// snapshots, and replaying a resource-consuming cast would charge the player again.
#[derive(Clone, Copy)]
pub(super) enum Accent {
    Status(super::MobEffectRef, i32, i32),
    Cleanse(super::MobEffectRef),
    Impulse(DVec3),
    Summon {
        count: usize,
        flying: bool,
        duration: u64,
    },
}
type Chord = Vec<(i32, Accent)>;
thread_local! {
    static CHORD:std::cell::RefCell<Option<Chord>>=const {std::cell::RefCell::new(None)};
}
pub(super) fn accent(target: i32, note: Accent) {
    CHORD.with_borrow_mut(|slot| {
        if let Some(notes) = slot
            && notes.len() < MAX_RECORDS
        {
            notes.push((target, note));
        }
    });
}

pub(super) struct Recording<'a> {
    book: &'a PowerBook,
    performer: &'a Player,
    previous: Option<Chord>,
}
impl<'a> Recording<'a> {
    pub(super) fn begin(book: &'a PowerBook, performer: &'a Player, c: &Cast) -> Option<Self> {
        if c.replayed
            || c.class == Mage
            || (c.class == Bard && matches!(c.id, 23 | 25))
            || !book
                .running
                .lock()
                .iter()
                .any(|field| field.listening_to(performer))
        {
            return None;
        }
        Some(Self {
            book,
            performer,
            previous: CHORD.replace(Some(Vec::new())),
        })
    }
}
impl Drop for Recording<'_> {
    fn drop(&mut self) {
        let Some(notes) = CHORD.replace(self.previous.take()) else {
            return;
        };
        if notes.is_empty() || std::thread::panicking() {
            return;
        }
        let chord: Arc<[(i32, Accent)]> = notes.into();
        for c in self
            .book
            .running
            .lock()
            .iter_mut()
            .filter(|c| c.listening_to(self.performer))
        {
            let beats = chorus_delays(c.id, c.age);
            if c.chords.len() < MAX_RECORDS {
                c.chords.push(Performance {
                    actor: self.performer.id(),
                    due: c.age + beats[0],
                    remaining: (beats.len() - 1) as u8,
                    notes: Arc::clone(&chord),
                });
            }
        }
    }
}
pub(super) struct Performance {
    actor: i32,
    due: u64,
    remaining: u8,
    notes: Arc<[(i32, Accent)]>,
}
impl Cast {
    fn listening_to(&self, p: &Player) -> bool {
        self.class == Bard
            && !self.replayed
            && !chorus_delays(self.id, self.age).is_empty()
            && self.owner.upgrade().is_some_and(|bard| {
                bard.position().distance_squared(p.position()) <= 24. * 24.
                    && Arc::ptr_eq(&bard.get_world(), &p.get_world())
            })
    }
    fn play_chords(&mut self, w: &World, book: &PowerBook, now: u64) {
        self.chords.retain_mut(|performance| {
            if performance.due > self.age {
                return true;
            }
            let Some(actor) = w.players.get_by_entity_id(performance.actor) else {
                return false;
            };
            if actor.is_spectator() || !Entity::is_alive(actor.as_ref()) {
                return false;
            }
            let mut played = Vec::new();
            for &(id, note) in performance.notes.iter() {
                let Some(e) = w.get_entity_by_id(id) else {
                    continue;
                };
                if !e.is_alive() || e.as_player().is_some_and(|p| p.is_spectator()) {
                    continue;
                }
                let Some(l) = e.as_living_entity() else {
                    continue;
                };
                match note {
                    Accent::Status(kind, ticks, level) => super::effect(l, kind, ticks, level),
                    Accent::Cleanse(kind) => {
                        l.remove_mob_effect(kind);
                    }
                    Accent::Summon {
                        count,
                        flying,
                        duration,
                    } => {
                        let Some(keeper) = w.players.get_by_entity_id(id) else {
                            continue;
                        };
                        book.summon(&keeper, &keeper.get_world(), count, flying, now, duration);
                    }
                    Accent::Impulse(v) => super::push(e.as_ref(), v),
                }
                if !played.contains(&id) && played.len() < 12 {
                    played.push(id);
                    refrain(w, self.id, &actor, e.position() + DVec3::Y, 2);
                }
            }
            if performance.remaining == 0 {
                return false;
            }
            performance.remaining -= 1;
            performance.due += chorus_delays(self.id, 0)[0];
            true
        });
    }
}

#[derive(Clone, Copy)]
pub(super) struct Action {
    due: u64,
    remaining: u8,
    actor: i32,
    pub(super) target: i32,
    amount: f32,
    heal: bool,
}

impl Action {
    /// The performer owns the impact. Replays do not consume a player's
    /// normal damage window or erase protection against other attacks.
    fn perform(self, w: &World, id: u8) {
        let Some(actor) = w.players.get_by_entity_id(self.actor) else {
            return;
        };
        if actor.is_spectator() || !Entity::is_alive(actor.as_ref()) {
            return;
        }
        if self.heal {
            if let Some(ally) = w.players.get_by_entity_id(self.target)
                && Entity::is_alive(ally.as_ref())
                && !ally.is_spectator()
            {
                ally.heal_from(&actor, self.amount);
                refrain(w, id, &actor, ally.position() + DVec3::Y, 1);
            }
        } else if let Some(target) = w.get_entity_by_id(self.target)
            && target.is_alive()
            && (target.is_enemy() || target.is_monster())
            && let Some(living) = target.as_living_entity()
        {
            let immunity = living.invulnerable_time();
            living.set_invulnerable_time(0);
            hit(&actor, w, target.as_ref(), self.amount);
            living.set_invulnerable_time(immunity);
            refrain(w, id, &actor, target.position() + DVec3::Y, 0);
        }
    }
}

fn refrain(w: &World, id: u8, actor: &Player, at: DVec3, kind: u8) {
    let cue = format!(
        "refrain {id} {} {kind} {:.2} {:.2} {:.2}",
        actor.id(),
        at.x,
        at.y,
        at.z
    );
    for viewer in allies(w, actor.position(), super::FX_RANGE) {
        viewer.send_packet(super::message(&cue));
    }
}

impl PowerBook {
    // Schedule from a successful projectile spawn. The original arrow may miss
    // or be stopped by cover, and piercing hits must never multiply this cast.
    pub(crate) fn arrow_released(
        &self,
        actor: &Player,
        damage: f32,
        full_draw: bool,
        arrow: &super::SharedEntity,
    ) {
        if !damage.is_finite() || damage <= 0. {
            return;
        }
        for cast in self.running.lock().iter_mut() {
            if (cast.class, cast.id) == (Archer, 11) {
                cast.charge_arrow(actor, arrow);
            }
            cast.eye_release(actor, arrow);
            cast.follow_arrow(self, actor, arrow);
            if full_draw {
                cast.full_draw_release(actor);
            }
            if (cast.class, cast.id) == (Archer, 25)
                && cast.age < 30 * SECOND
                && cast.events.len() < MAX_RECORDS
                && cast.owner.upgrade().is_some_and(|p| p.id() == actor.id())
            {
                cast.events.push(Action {
                    remaining: 0,
                    actor: actor.id(),
                    due: cast.age + 1,
                    target: actor.id(),
                    amount: damage,
                    heal: false,
                });
            }
        }
    }

    pub(crate) fn record_heal(&self, healer: &Player, recipient: &Player, amount: f32) {
        self.record_action(recipient, recipient.id(), amount, true, healer);
    }

    pub(crate) fn record(&self, actor: &Player, target: i32, amount: f32, heal: bool) {
        self.record_action(actor, target, amount, heal, actor);
    }

    fn record_action(
        &self,
        subject: &Player,
        target: i32,
        amount: f32,
        heal: bool,
        performer: &Player,
    ) {
        if !amount.is_finite() || amount <= 0. {
            return;
        }
        let mut casts = self.running.lock();
        for c in casts.iter_mut() {
            // Musical range follows the caster. Lifeline and other reactions
            // still follow the player whose health actually changed.
            let orchestra = c.class == Bard && matches!(c.id, 23 | 25);
            let actor = if orchestra { performer } else { subject };
            if c.replayed || c.events.len() >= MAX_RECORDS || (orchestra && SPELL_RESOLVING.get()) {
                continue;
            }
            let Some(owner) = c.owner.upgrade() else {
                continue;
            };
            let personal = owner.id() == actor.id();
            if !personal
                && (actor.position().distance_squared(owner.position()) > 24. * 24.
                    || !Arc::ptr_eq(&actor.get_world(), &owner.get_world()))
            {
                continue;
            }
            if c.class == Druid && c.id == 28 && personal && !heal {
                c.mark_prey(target);
            }
            if c.class == Paladin
                && matches!(c.id, 14 | 18 | 22)
                && personal
                && !heal
                && *c.power.lock() == 0.
            {
                *c.power.lock() = 11.;
            }
            if c.class == Cleric
                && matches!(c.id, 14 | 22)
                && personal
                && !heal
                && self.marked_undead(actor, target)
            {
                *c.power.lock() = 1.;
            }
            let age = c.age;
            if orchestra {
                let beats = chorus_delays(c.id, age);
                if let Some(&delay) = beats.first() {
                    // Keep one queue entry per action even for a four-part chorus.
                    c.events.push(Action {
                        actor: actor.id(),
                        target,
                        heal,
                        amount,
                        due: age + delay,
                        remaining: (beats.len() - 1) as u8,
                    });
                }
                continue;
            }
            let mut add = |delay: u64, factor: f32| {
                c.events.push(Action {
                    actor: actor.id(),
                    due: age + delay,
                    target,
                    remaining: 0,
                    amount: amount * factor,
                    heal,
                });
            };
            match (c.class, c.id) {
                (Bard, 2) if personal && !heal && super::music::near_beat(age) => add(11, 0.5),
                (Mage, 24 | 26) if personal && !heal => add(c.duration - age, 1.),
                (Archer, 14) if personal && !heal => c.command_flock(target),
                (Assassin, 15 | 20) if personal && !heal => add(10, 0.),
                (Cleric, 24 | 26) if heal => add(1, if c.id == 24 { 4. } else { 1. }),
                (Cleric, 0 | 9) if heal && c.seen.contains(&target) && (c.id == 9 || personal) => {
                    add(1, 0.5)
                }
                (Paladin, 24 | 26) if !heal => add(1, 1.),
                (Assassin, 25) if personal && !heal => add(1, 1.),
                (Druid, 13 | 28) if personal && !heal => add(11, 1.),
                _ => {}
            }
        }
    }
}
impl Cast {
    pub(super) fn react(&mut self, p: &Arc<Player>, w: &World, book: &PowerBook, now: u64) {
        if (self.class, self.id) == (Archer, 25) {
            for event in std::mem::take(&mut self.events) {
                self.starfall(p, w, book, now, event.amount);
            }
            self.advance_stars(p, w);
            return;
        }
        if !self.chords.is_empty() {
            self.play_chords(w, book, now);
        }
        if self.events.is_empty() {
            return;
        }
        let age = self.age;
        let here = p.position();
        let mut released = FxHashMap::<i32, f32>::default();
        let mut thunder = Vec::new();
        self.events.retain_mut(|event| {
            if event.due > age {
                return true;
            }
            if self.class == Paladin {
                thunder.push(event.amount);
                return false;
            }
            if self.class == Bard && matches!(self.id, 23 | 25) {
                event.perform(w, self.id);
                if event.remaining == 0 {
                    return false;
                }
                event.remaining -= 1;
                event.due += chorus_delays(self.id, 0)[0];
                return true;
            }
            let Some(target) = w.get_entity_by_id(event.target) else {
                return false;
            };
            if event.heal && self.class != Cleric {
                if let Some(ally) = target.as_player() {
                    ally.heal(event.amount);
                }
                return false;
            }
            match (self.class, self.id) {
                (Cleric, 0 | 9) => {
                    if let Some(ally) = self
                        .seen
                        .iter()
                        .find(|&&id| id != event.target)
                        .and_then(|id| w.players.get_by_entity_id(*id))
                        && ally.position().distance_squared(here) < 32. * 32.
                    {
                        book.restore(p, &ally, event.amount);
                    }
                }
                (Cleric, 24 | 26) | (Assassin, 25) => {
                    if self.class == Assassin
                        && target.look_angle().dot(here - target.position()) >= 0.
                    {
                        return false;
                    }
                    let at = if self.class == Assassin {
                        here
                    } else {
                        target.position()
                    };
                    let range = if self.class == Assassin { 64. } else { 24. };
                    let mut strikes = match self.class {
                        Cleric => format!("rays {} {}", p.id(), self.id),
                        _ => format!("shadows {} {}", p.id(), self.id),
                    };
                    let prefix_len = strikes.len();
                    for e in nearby(w, at, range) {
                        if e.as_living_entity().is_none() {
                            continue;
                        }
                        if self.class == Assassin
                            && w.raw_brightness(e.block_position(), w.sky_darkening()) > 7
                        {
                            continue;
                        }
                        let _ = write!(strikes, " {}", e.id());
                        *released.entry(e.id()).or_default() += event.amount;
                    }
                    if strikes.len() > prefix_len {
                        for viewer in allies(w, at, 96.) {
                            viewer.send_packet(super::message(&strikes));
                        }
                    }
                }
                _ => {
                    *released.entry(event.target).or_default() += event.amount;
                }
            }
            false
        });
        for amount in thunder {
            self.discharge(p, w, amount);
        }
        for (id, amount) in released {
            if amount > 0.
                && let Some(e) = w.get_entity_by_id(id)
                && (e.is_enemy() || e.is_monster())
            {
                hit(p, w, e.as_ref(), amount);
            }
        }
    }
}

/// Recreate an aimed cast without reserving another cooldown or recording the replay.
#[derive(Clone)]
pub(super) struct Spell {
    pub(super) due: u64,
    pub(super) actor: Weak<Player>,
    id: u8,
    origin: DVec3,
    aim: DVec3,
    end: DVec3,
    duration: u64,
    anchor: Option<DVec3>,
    pub(super) shell: Option<i32>,
    chorus: Option<u8>,
    form: Option<Weak<super::SyncMutex<f32>>>,
}

// A spell may retain its own duration and child effects, never another
// recording. Time fields and the three storage controls are not payloads.
pub(super) const fn imprintable(id: u8) -> bool {
    matches!(id, 1 | 3..=5 | 7..=9 | 11..=23 | 25 | 27..=28)
}
impl Spell {
    pub(super) fn capture(cast: &Cast, due: u64) -> Self {
        Self {
            due,
            actor: Weak::clone(&cast.owner),
            id: cast.id,
            origin: cast.origin,
            aim: cast.aim,
            end: cast.end,
            duration: cast.duration,
            anchor: None,
            shell: None,
            chorus: None,
            form: None,
        }
    }
    pub(super) fn at(mut self, pos: DVec3, due: u64) -> Self {
        self.anchor = Some(pos);
        self.origin = pos;
        self.end = pos;
        self.due = due;
        self
    }

    // A player can only have one body. Renew the original cast in place so
    // tunnel state, riders, and the player's subsequent form choice survive.
    pub(super) fn renew_form(
        &self,
        book: &PowerBook,
        p: &Arc<Player>,
        w: &World,
        now: u64,
    ) -> bool {
        let Some(token) = &self.form else {
            return false;
        };
        let renewed = {
            let mut running = book.running.lock();
            running
                .iter_mut()
                .find(|c| token.ptr_eq(&Arc::downgrade(&c.power)))
                .map(|c| {
                    c.duration = c.duration.max(c.age + self.duration);
                    c.class
                })
        };
        if let (Some(class), Some(id)) = (renewed, self.chorus) {
            // Short playtest cooldowns can expire before a renewed Titan.
            // Two overlapping casts would remove each other's scale on expiry.
            let until = now + self.duration;
            let extended = {
                let mut timers = book.timers.lock();
                let end = timers
                    .entry(p.uuid())
                    .or_default()
                    .ready
                    .entry(self.id)
                    .or_default();
                let extend = *end < until;
                *end = (*end).max(until);
                extend
            };
            if extended {
                p.send_packet(super::message(&format!(
                    "cool {} {}",
                    self.id, self.duration
                )));
            }
            refrain(w, id, p, p.position() + DVec3::Y, 2);
            let cue = format!(
                "fx {class:?} {} {} {:.2} {:.2} {:.2} {}",
                self.id,
                p.id(),
                p.position().x,
                p.position().y,
                p.position().z,
                self.duration
            );
            for viewer in allies(w, p.position(), super::FX_RANGE) {
                viewer.send_packet(super::message(&cue));
            }
        }
        true
    }

    pub(super) fn restore(self, p: &Arc<Player>, w: &Arc<World>) -> Cast {
        if let Some(id) = self.chorus {
            refrain(w, id, p, self.end, 2);
        }
        let mut cast = Cast::new(p, w, Mage, self.id, self.duration);
        cast.replayed = true;
        cast.anchor = self.anchor;
        cast.origin = self.origin;
        cast.aim = self.aim;
        cast.end = self.end;
        cast
    }
}
impl PowerBook {
    pub(super) fn record_spell(&self, p: &Player, spell: &Cast) {
        // A direct cast inside a time field may repeat the other time spell.
        // Replayed fields do not record or extend the owner's cooldown pause.
        // Storage controls snapshot their payload before it can be replaced.
        let snapshot = if spell.class != Mage {
            let mut form = Spell::capture(spell, 0);
            form.form = Some(Arc::downgrade(&spell.power));
            form
        } else if matches!(spell.id, 0 | 2 | 10) {
            let Some(saved) = self.spells.lock().get(&p.uuid()).cloned() else {
                return;
            };
            saved.at(spell.end, 0)
        } else if imprintable(spell.id) || matches!(spell.id, 24 | 26) {
            Spell::capture(spell, 0)
        } else {
            return;
        };
        for field in self.running.lock().iter_mut() {
            let Some(caster) = field.owner.upgrade() else {
                continue;
            };
            if field.replayed
                || (matches!(spell.id, 24 | 26) && field.class == Mage && spell.id == field.id)
            {
                continue;
            }
            let age = field.age;
            let room = MAX_RECORDS.saturating_sub(field.replays.len());
            if room < 4 {
                continue;
            }
            let chorus = (field.class == Bard).then_some(field.id);
            let mut schedule = |due| {
                field.replays.push(Spell {
                    due,
                    chorus,
                    ..snapshot.clone()
                });
            };
            match (field.class, field.id) {
                (Mage, 24 | 26) if spell.class == Mage && caster.id() == p.id() => {
                    schedule(field.duration)
                }
                (Bard, 23 | 25)
                    if Arc::ptr_eq(&caster.get_world(), &p.get_world())
                        && caster.position().distance_squared(p.position()) <= 24. * 24. =>
                {
                    for delay in chorus_delays(field.id, age) {
                        schedule(age + delay);
                    }
                }
                _ => {}
            }
        }
    }
}

const fn chorus_delays(id: u8, age: u64) -> &'static [u64] {
    match id {
        23 if age < 8 * SECOND => &[8 * SECOND, 16 * SECOND],
        25 if age < 45 * SECOND => &[11, 22, 33, 44],
        _ => &[],
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn payloads_exclude_controls_and_time_fields() {
        for id in 0..32 {
            assert_eq!(
                imprintable(id),
                super::super::lifetime(Mage, id).is_some() && !matches!(id, 0 | 2 | 10 | 24 | 26),
                "Mage {id}"
            );
        }
    }

    #[test]
    fn moving_an_imprint_retains_duration_and_does_not_move_its_source() {
        let original = Spell {
            due: 0,
            actor: Weak::new(),
            id: 23,
            origin: DVec3::X,
            aim: DVec3::Y,
            end: DVec3::Z,
            duration: 200,
            anchor: None,
            shell: None,
            chorus: None,
            form: None,
        };
        let stored = original.clone().at(DVec3::ONE, 80);
        assert_eq!(
            (stored.origin, stored.end, stored.anchor),
            (DVec3::ONE, DVec3::ONE, Some(DVec3::ONE))
        );
        assert_eq!(
            (stored.due, stored.duration, stored.id, stored.aim),
            (80, 200, 23, DVec3::Y)
        );
        assert_eq!(
            (original.origin, original.end, original.anchor),
            (DVec3::X, DVec3::Z, None)
        );
    }

    #[test]
    fn encore_stops_recording_on_the_first_replay_tick() {
        assert_eq!(chorus_delays(23, 159), [160, 320]);
        assert!(chorus_delays(23, 160).is_empty());
        assert_eq!(chorus_delays(25, 160), [11, 22, 33, 44]);
        assert_eq!(chorus_delays(25, 899), [11, 22, 33, 44]);
        assert!(chorus_delays(25, 900).is_empty());
    }

    fn trio(
        key: &'static str,
    ) -> (
        crate::test_support::TestWorld,
        Arc<Player>,
        Arc<Player>,
        Arc<Player>,
    ) {
        use crate::{
            behavior::init_behaviors,
            entity::{init_entities, next_entity_id},
            player::ResetReason,
            test_support::{TestPlayerBuilder, fresh_test_world, insert_ready_full_chunk},
        };
        use steel_registry::init_vanilla_registry;
        use steel_utils::ChunkPos;
        init_vanilla_registry();
        init_behaviors();
        init_entities();
        let fixture = fresh_test_world(key);
        let w = &fixture.world;
        insert_ready_full_chunk(w, ChunkPos::new(0, 0));
        let at = DVec3::new(8.5, 64., 8.5);
        let player = |name| {
            let p = TestPlayerBuilder::new(Arc::clone(w), name, next_entity_id()).build();
            assert!(w.add_player(Arc::clone(&p), ResetReason::InitialJoin));
            let _ = p.mark_joined_world();
            p.teleport_to(at).unwrap();
            p
        };
        let bard = player("Bard");
        let healer = player("Cleric");
        let recipient = player("Recipient");
        (fixture, bard, healer, recipient)
    }

    #[test]
    fn encore_renews_only_the_performing_form() {
        let (fixture, bard, druid, _) = trio("form_encore");
        let w = &fixture.world;
        let book = PowerBook::default();
        book.running.lock().push(Cast::new(&bard, w, Bard, 23, 480));
        let mut original = Cast::new(&druid, w, Druid, 13, 400);
        original.age = 160;
        book.record_spell(&druid, &original);
        let echoes = std::mem::take(&mut book.running.lock()[0].replays);
        assert_eq!(echoes.len(), 2);
        book.running.lock().push(original);
        assert!(echoes[0].renew_form(&book, &druid, w, 160));
        assert_eq!(book.running.lock()[1].duration, 560);
        let mut replacement = Cast::new(&druid, w, Druid, 13, 400);
        replacement.age = 30;
        book.running.lock()[1] = replacement;
        assert!(echoes[1].renew_form(&book, &druid, w, 320));
        assert_eq!(book.running.lock()[1].duration, 400);
        assert_eq!(book.timers.lock()[&druid.uuid()].ready[&13], 560);
    }

    #[test]
    fn orchestra_repeats_the_original_pack_and_expires_each_wave_separately() {
        for (id, spacing, repeats) in [(23, 160, 2), (25, 11, 4)] {
            let (fixture, bard, druid, _) = trio("pack_chorus");
            let w = &fixture.world;
            let book = PowerBook::default();
            book.running.lock().push(Cast::new(&bard, w, Bard, id, 900));
            let lifetime = 400;
            let mooncall = Cast::new(&druid, w, Druid, 20, lifetime);
            mooncall.summon_allies(&druid, w, &book, 0);
            assert_eq!(book.summons.lock().len(), 3);
            for tick in 1..=lifetime + spacing * repeats {
                book.tick(tick);
                let waves = (0..=repeats)
                    .filter(|n| (spacing * n..spacing * n + lifetime).contains(&tick))
                    .count();
                assert_eq!(book.summons.lock().len(), 3 * waves, "{id} tick {tick}");
            }
            assert!(book.running.lock()[0].chords.is_empty());
        }
    }

    #[test]
    fn encore_repeats_the_status_and_knockback_on_the_original_hostile_only() {
        use super::super::{effect, push};
        use crate::entity::{entities::ZombieEntity, next_entity_id};
        let (fixture, bard, player, _) = trio("encore_status");
        let w = &fixture.world;
        let z = Arc::new(ZombieEntity::new(
            &steel_registry::vanilla_entities::ZOMBIE,
            next_entity_id(),
            bard.position() + DVec3::X,
            Arc::downgrade(w),
        ));
        w.try_add_entity(Arc::<ZombieEntity>::clone(&z)).unwrap();
        let book = PowerBook::default();
        book.running.lock().push(Cast::new(&bard, w, Bard, 23, 480));
        let cast = Cast::new(&player, w, Paladin, 9, 200);
        {
            let _recording = Recording::begin(&book, &player, &cast).unwrap();
            effect(z.as_ref(), effect::SLOWNESS, 30, 2);
            push(z.as_ref(), DVec3::X);
        }
        for tick in 1..=321 {
            z.remove_mob_effect(effect::SLOWNESS);
            z.set_velocity(DVec3::ZERO);
            book.tick(tick);
            let beat = tick == 160 || tick == 320;
            assert_eq!(z.has_mob_effect(effect::SLOWNESS), beat);
            assert_eq!(z.velocity() == DVec3::X, beat);
        }
        assert!(book.running.lock()[0].chords.is_empty());
    }

    #[test]
    fn chorus_replays_a_cleric_cleanse_through_the_recording_tail() {
        let (fixture, bard, healer, recipient) = trio("chorus_cleanses");
        let w = &fixture.world;
        let book = PowerBook::default();
        let mut field = Cast::new(&bard, w, Bard, 25, 900);
        field.age = 899;
        book.running.lock().push(field);
        use super::super::effect;
        let mut warm = Cast::new(&healer, w, Cleric, 10, 20);
        effect(recipient.as_ref(), effect::POISON, 120, 0);
        warm.apply(&healer, w, &book, 0);
        assert!(!recipient.has_mob_effect(effect::POISON));
        assert_eq!(book.running.lock()[0].chords.len(), 1);
        for tick in 1..=44 {
            if tick % 11 == 1 {
                effect(recipient.as_ref(), effect::POISON, 120, 0);
            }
            book.tick(tick);
            assert_eq!(recipient.has_mob_effect(effect::POISON), tick % 11 != 0);
        }
        assert!(book.running.lock().is_empty());
    }

    #[test]
    fn chorus_follows_healer_range_and_replays_each_of_two_hundred_actions_four_times() {
        let (fixture, bard, healer, recipient) = trio("directed_chorus");
        let w = &fixture.world;
        let at = bard.position();
        let book = PowerBook::default();
        let field = Cast::new(&bard, w, Bard, 25, 900);
        book.running.lock().push(field);
        healer.teleport_to(at + DVec3::X * 25.).unwrap();
        book.record_heal(&healer, &recipient, 1.);
        assert!(book.running.lock()[0].events.is_empty());
        healer.teleport_to(at + DVec3::X * 22.).unwrap();
        recipient.teleport_to(at + DVec3::X * 26.).unwrap();
        recipient.set_health(2.);
        for _ in 0..200 {
            book.record_heal(&healer, &recipient, 1. / 64.);
        }
        {
            let casts = book.running.lock();
            let events = &casts[0].events;
            assert_eq!(events.len(), 200);
            assert!(
                events
                    .iter()
                    .all(|e| e.actor == healer.id() && e.target == recipient.id())
            );
        }
        for tick in 1..=45 {
            book.tick(tick);
            assert_eq!(recipient.get_health(), 2. + (tick / 11) as f32 * 200. / 64.);
        }
        assert!(book.running.lock()[0].events.is_empty());
    }

    #[test]
    fn chorus_finishes_last_tick_heals_hits_and_spells_without_extending_recording() {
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
        let fixture = fresh_test_world("chorus_tail");
        let w = &fixture.world;
        insert_ready_full_chunk(w, ChunkPos::new(0, 0));
        let at = DVec3::new(8.5, 64., 8.5);
        let player = |name| {
            let p = TestPlayerBuilder::new(Arc::clone(w), name, next_entity_id()).build();
            assert!(w.add_player(Arc::clone(&p), ResetReason::InitialJoin));
            let _ = p.mark_joined_world();
            p.teleport_to(at).unwrap();
            p
        };
        let bard = player("Bard");
        let mage = player("Mage");
        let witch = Arc::new(WitchEntity::new(
            &vanilla_entities::WITCH,
            next_entity_id(),
            at,
            Arc::downgrade(w),
        ));
        w.try_add_entity(Arc::<WitchEntity>::clone(&witch)).unwrap();
        let book = PowerBook::default();
        let mut field = Cast::new(&bard, w, Bard, 25, 900);
        field.age = 899;
        book.running.lock().push(field);
        mage.set_health(5.);
        witch.set_invulnerable_time(16);
        let hp = witch.get_health();
        {
            let _spell = SpellScope::enter();
            book.record(&mage, witch.id(), 6., false);
            book.record(&mage, mage.id(), 6., true);
        }
        assert!(book.running.lock()[0].events.is_empty());
        book.record(&mage, mage.id(), 1., true);
        book.record(&mage, witch.id(), 2., false);
        book.record_spell(&mage, &Cast::new(&mage, w, Mage, 24, 240));
        assert_eq!(book.running.lock()[0].replays.len(), 4);
        for tick in 1..=44 {
            book.tick(tick);
            if tick == 1 {
                book.record(&mage, mage.id(), 10., true);
                book.record_spell(&mage, &Cast::new(&mage, w, Mage, 25, 800));
                let running = book.running.lock();
                assert_eq!(running[0].events.len(), 2);
                assert_eq!(running[0].replays.len(), 4);
            }
            assert_eq!(mage.get_health(), 5. + (tick / 11) as f32);
        }
        let running = book.running.lock();
        assert_eq!(running.len(), 4);
        assert!(
            running
                .iter()
                .all(|c| c.class == Mage && c.id == 24 && c.replayed)
        );
        assert!(witch.get_health() < hp);
        assert_eq!(witch.invulnerable_time(), 16);
    }
}
