//! Time-limited wand effects. Work leaves the mutex before touching a world.
//! Only a paid cast arms conditions. Each successful gate advances the cursor.
mod guard;
use super::super::{LivingEntity, dispel, effect, hit, island, push, techniques};
use super::impact::ImpactMode;
use super::{
    Arc, DVec3, Entity, FxHashMap, Player, Rune, SECOND, Spell, SyncMutex, Uuid, Wands, Weak,
    World, allies, barrage, nearby, opponents, spell_targets, spirits, terrain, visible,
};
use crate::entity::RemovalReason;
use Rune::*;
use std::sync::atomic::{AtomicU64, Ordering};
static NEXT_FIELD: AtomicU64 = AtomicU64::new(1);
const PULSE_INTERVAL: u64 = SECOND / 2;
use steel_utils::BlockPos;

const WINDOW: u64 = 10 * SECOND;
const MAX_JOBS: usize = 64;
const MAX_REPEATS: u8 = 3;
const CRITICAL: f32 = 0.25;
const INTERCEPT_RADIUS: f64 = 3.;
pub(super) const MAX_INTERCEPT_RADIUS: f64 =
    INTERCEPT_RADIUS * (1. + super::affinity::MAX_EDGE_PERCENT as f64 / 100.);
const MAX_IMPULSE: f64 = 3.8;

#[derive(Default)]
pub(super) struct Effects {
    jobs: SyncMutex<Vec<Job>>,
    // One cohort per owner, even when forked bolts or repeated gates resolve.
    summoned: SyncMutex<FxHashMap<Uuid, (Weak<Spell>, u64)>>,
    guards: SyncMutex<FxHashMap<Uuid, Guard>>,
    wards: SyncMutex<FxHashMap<Uuid, WardSource>>,
    signals: SyncMutex<Vec<Signal>>,
    pub(super) terrain: terrain::Terrain,
}
struct WardSource {
    spell: Arc<Spell>,
    world: Weak<World>,
    until: u64,
}
struct Signal {
    owner: Uuid,
    kind: Rune,
    at: DVec3,
}
#[derive(Clone)]
struct Guard {
    panel: guard::Panel,
    spell: Arc<Spell>,
    capacity: f32,
    world: Weak<World>,
    until: u64,
    reduction: f32,
    reflection: f32,
    thorns: f32,
    wind: f32,
    charges: u32,
    counter: Option<(i32, f32)>,
    owner: Weak<Player>,
}
struct Job {
    owner: Weak<Player>,
    world: Weak<World>,
    spell: Arc<Spell>,
    at: DVec3,
    next: u64,
    until: u64,
    kind: Task,
}
enum Task {
    Gate {
        kind: Rune,
        cursor: usize,
        self_cast: bool,
        remaining: u8,
    },
    Lingering {
        id: u64,
        strength: f32,
    },
    Recall,
    Field(Rune, Option<steel_utils::Direction>),
    Spirit(spirits::Spirit),
}
impl Effects {
    pub(super) fn reset(&self, id: Uuid) {
        self.summoned.lock().remove(&id);
        self.guards.lock().remove(&id);
        self.wards.lock().remove(&id);
        self.signals.lock().retain(|s| s.owner != id);
        let mut jobs = std::mem::take(&mut *self.jobs.lock());
        jobs.retain(|j| j.owner.upgrade().is_some_and(|p| p.uuid() != id));
        self.jobs.lock().append(&mut jobs);
        self.terrain.clear(id);
    }
    fn add(
        &self,
        p: &Arc<Player>,
        spell: &Arc<Spell>,
        at: DVec3,
        next: u64,
        until: u64,
        kind: Task,
    ) {
        let owner = Arc::downgrade(p);
        let mut jobs = self.jobs.lock();
        if jobs.iter().filter(|j| j.owner.ptr_eq(&owner)).count() < MAX_JOBS {
            jobs.push(Job {
                owner,
                world: Arc::downgrade(&p.get_world()),
                spell: Arc::clone(spell),
                at,
                next,
                until,
                kind,
            });
        }
    }
    fn linger(
        &self,
        p: &Arc<Player>,
        spell: &Arc<Spell>,
        at: DVec3,
        now: u64,
        strength: f32,
    ) -> ImpactMode {
        let ticks = ticks(spell.stat(Lingering));
        let owner = Arc::downgrade(p);
        let world = Arc::downgrade(&p.get_world());
        let mut jobs = self.jobs.lock();
        // A held beam refreshes its existing contact without postponing damage.
        for job in jobs.iter_mut() {
            if let Task::Lingering { id, .. } = job.kind
                && job.owner.ptr_eq(&owner)
                && job.world.ptr_eq(&world)
                && job.until > now
                && job.at.distance_squared(at) < 0.0625
                && job.spell == *spell
            {
                job.until = now + ticks;
                job.kind = Task::Lingering { id, strength };
                return ImpactMode::Lingering { id, ticks };
            }
        }
        if jobs.iter().filter(|j| j.owner.ptr_eq(&owner)).count() >= MAX_JOBS {
            return ImpactMode::Normal;
        }
        let id = NEXT_FIELD.fetch_add(1, Ordering::Relaxed);
        jobs.push(Job {
            owner,
            world,
            spell: Arc::clone(spell),
            at,
            next: now + PULSE_INTERVAL,
            until: now + ticks,
            kind: Task::Lingering { id, strength },
        });
        ImpactMode::Lingering { id, ticks }
    }

    fn signal(&self, p: &Player, kind: Rune, at: DVec3) {
        let mut signals = self.signals.lock();
        if !signals
            .iter()
            .any(|s| s.owner == p.uuid() && s.kind == kind)
        {
            signals.push(Signal {
                owner: p.uuid(),
                kind,
                at,
            });
        }
    }
}
fn ticks(seconds: f64) -> u64 {
    (seconds * SECOND as f64).round().max(1.) as u64
}
fn interval(s: &Spell, r: Rune) -> u64 {
    ticks(3. / s.stat(r).max(1.)).max(4)
}

impl Wands {
    pub(crate) fn killed(&self, p: &Player, at: DVec3) {
        self.effects.signal(p, OnKill, at);
    }
    pub(crate) fn defend(
        &self,
        p: &Player,
        damage: f32,
        projectile: bool,
        attacker: Option<i32>,
        now: u64,
    ) -> f32 {
        let immune = p.abilities.lock().invulnerable;
        if !immune {
            self.effects.signal(p, OnDamage, p.position());
        }
        let mut guards = self.effects.guards.lock();
        let Some(g) = guards
            .get_mut(&p.uuid())
            .filter(|g| g.until > now && g.world.ptr_eq(&Arc::downgrade(&p.get_world())))
        else {
            return damage;
        };
        if projectile && g.charges > 0 {
            g.charges -= 1;
            return 0.;
        }
        if damage > 0.
            && g.thorns > 0.
            && let Some(id) = attacker
        {
            g.counter = Some((id, damage));
        }
        let mut left = damage * (1. - g.reduction);
        let take = if g.panel.nearby(p) && attacker.is_none() {
            g.panel.drain((0, 0), left, g.capacity)
        } else {
            0.
        };
        left -= take;
        if !immune && g.wind > 0. && p.get_health() - left <= p.get_max_health() * CRITICAL {
            left -= p.get_max_health() * std::mem::take(&mut g.wind);
            left = left.max(p.get_health() - p.get_max_health());
        }
        // Snapshot the actual mitigation before unlocking. No packets, entity
        // lookups or terrain queries while mutating a guard.
        if damage > 0. && (take > 0. || g.reduction > 0.) {
            let spell = Arc::clone(&g.spell);
            let remaining = if take > 0. {
                g.panel.remaining((0, 0), g.capacity) / g.capacity
            } else {
                -1.
            };
            let reduction = g.reduction;
            drop(guards);
            let world = p.get_world();
            let at = p.position();
            let normal = attacker
                .and_then(|id| world.get_entity_by_id(id))
                .and_then(|source| {
                    (source.bounding_box().center() - p.bounding_box().center()).try_normalize()
                })
                .unwrap_or_else(|| p.look_angle());
            let cue = format!(
                "{} {} {} {} {remaining:.4} {reduction:.3} {:.3}",
                spell.visual_cue("guard", at, normal, 1.),
                p.id(),
                spell.guard_tier(Barrier),
                spell.guard_tier(Fortification),
                take / damage
            );
            for viewer in allies(&world, at, super::FX_RADIUS) {
                viewer.send_packet(super::message(&cue));
            }
        }
        left
    }

    // Sweep only as far as the first solid block or body hit. Query visibility
    // outside the guard lock and consume one charge on the nearest eligible ward.
    pub(super) fn intercept(
        &self,
        world: &Arc<World>,
        players: &[Arc<Player>],
        attack: &Spell,
        start: DVec3,
        stop: DVec3,
        now: u64,
    ) -> Option<DVec3> {
        let segment = stop - start;
        let dir = segment.try_normalize()?;
        let mut nearest = None;
        let mut distance = segment.length();
        for player in players {
            let center = player.bounding_box().center();
            let offset = center - start;
            let along = offset.dot(dir);
            let id = player.uuid();
            let Some(radius) = self
                .effects
                .guards
                .lock()
                .get(&id)
                .filter(|g| {
                    g.charges > 0 && g.until > now && g.world.ptr_eq(&Arc::downgrade(world))
                })
                .map(|g| INTERCEPT_RADIUS * (1. - attack.edge(&g.spell.elements)))
            else {
                continue;
            };
            let chord = radius.powi(2) - (offset - dir * along).length_squared();
            if along <= 0. || chord < 0. {
                continue;
            }
            let enter = (along - chord.sqrt()).max(0.);
            if enter > distance {
                continue;
            }
            if visible(world, start + dir * enter, center) {
                nearest = Some(id);
                distance = enter;
            }
        }
        let id = nearest?;
        let mut guards = self.effects.guards.lock();
        let guard = guards.get_mut(&id)?;
        guard.charges = guard.charges.checked_sub(1)?;
        if guard.charges == 0 {
            let snapshot = guard.clone();
            drop(guards);
            if let Some(owner) = snapshot.owner.upgrade() {
                snapshot.show(&owner, now);
            }
        }
        Some(start + dir * distance)
    }

    fn ward_edge(&self, target: &Player, attack: &Spell, now: u64) -> f64 {
        if target.get_absorption_amount() <= 0. {
            return 0.;
        }
        let world = target.get_world();
        self.effects
            .wards
            .lock()
            .get(&target.uuid())
            .filter(|source| source.until > now && source.world.ptr_eq(&Arc::downgrade(&world)))
            .map_or(0., |source| attack.edge(&source.spell.elements))
    }

    pub(super) fn bolt_damage(
        &self,
        caster: &Arc<Player>,
        target: &Arc<Player>,
        spell: &Spell,
        strength: f32,
        now: u64,
    ) {
        let world = caster.get_world();
        let damage = spell.damage() * strength;
        let defense = self
            .effects
            .guards
            .lock()
            .get(&target.uuid())
            .filter(|g| g.until > now && g.world.ptr_eq(&Arc::downgrade(&world)))
            // A fixed Barrier resolves affinity at the panel. A breach or flank
            // must not grant its caster another elemental defense.
            .filter(|g| g.reduction > 0. || g.wind > 0.)
            .map(|g| Arc::clone(&g.spell));
        // One contest per hit, even when several defenses share the wand.
        let edge = defense.as_ref().map_or_else(
            || self.ward_edge(target, spell, now),
            |guard| spell.edge(&guard.elements),
        ) as f32;
        // Creative ignores damage before Player::hurt reaches Fortification
        // and Thorns. Resolve the contact once without spending health.
        if target.abilities.lock().invulnerable {
            self.defend(target, damage * (1. + edge), false, Some(caster.id()), now);
            return;
        }
        // Normal player damage already applies Fortification.
        let health = target.get_health();
        if !spell.spell_hit(caster, &world, target.as_ref(), damage * (1. + edge), false) {
            return;
        }
        if target.get_health() < health {
            spell.on_hit(target.as_ref(), 0., target.position() - caster.position());
        }
    }

    pub(super) fn begin(
        &self,
        p: &Arc<Player>,
        s: Arc<Spell>,
        now: u64,
        self_cast: bool,
        cursor: usize,
    ) {
        let gate = s
            .runes
            .iter()
            .enumerate()
            .skip(cursor)
            .find(|(_, r)| r.trigger() && **r != OnImpact);
        if let Some((i, &kind)) = gate {
            let delay = match kind {
                DelayedCast => 2 * SECOND,
                OnExpiration => s.duration(WINDOW as i32) as u64,
                Periodic => interval(&s, Periodic),
                _ => 0,
            };
            let next = now + delay;
            self.effects.add(
                p,
                &s,
                p.position(),
                next,
                next + WINDOW,
                Task::Gate {
                    kind,
                    cursor: i + 1,
                    self_cast,
                    remaining: if kind == Periodic { MAX_REPEATS } else { 1 },
                },
            );
            s.fx(
                &p.get_world(),
                "cast",
                p.position() + DVec3::Y,
                p.look_angle(),
                1.,
            );
        } else {
            self.launch(p, s, now, self_cast);
        }
    }

    pub(super) fn movement(&self, p: &Arc<Player>, s: &Arc<Spell>, aim: DVec3, now: u64) {
        let w = p.get_world();
        let origin = p.position();
        if s.has(Recall) {
            let due = now + ticks(s.stat(Recall));
            self.effects.add(p, s, origin, due, due + 1, Task::Recall);
        }
        if s.has(Blink) {
            let distance = s.stat(Blink).min(160.);
            let eye = origin + DVec3::Y * p.get_eye_height();
            let path = w.clip(
                eye,
                eye + aim * distance,
                super::ClipBlockShape::Collider,
                super::ClipFluid::None,
            );
            let mut d = eye.distance(path.location).min(distance);
            while d > 0.5 {
                let dest = origin + aim * d;
                if island::safe(&w, p.as_ref(), dest) {
                    techniques::blink(p, dest);
                    break;
                }
                d -= 0.5;
            }
        }
        let impulse = aim * ((s.stat(Dash) / 6.).sqrt() - s.stat(Recoil))
            + DVec3::Y * (s.stat(Ascension) * 0.2).sqrt();
        if impulse.length_squared() > 0.01 {
            push(p.as_ref(), impulse.clamp_length_max(MAX_IMPULSE));
            p.reset_fall_distance();
        }
        if s.has(Glide) {
            effect(
                p.as_ref(),
                &effect::SLOW_FALLING,
                ticks(s.stat(Glide)) as i32,
                0,
            );
        }
    }

    pub(super) fn arm_guard(&self, a: &Arc<Player>, s: &Arc<Spell>, now: u64) {
        let w = a.get_world();
        let pct = |r| s.stat(r) as f32 / 100.;
        let guard = Guard {
            panel: guard::Panel::new(a, s),
            spell: Arc::clone(s),
            capacity: s.stat(Barrier) as f32,
            owner: Arc::downgrade(a),
            world: Arc::downgrade(&w),
            until: now + s.duration(WINDOW as i32) as u64,
            reduction: pct(Fortification).min(0.9),
            wind: pct(SecondWind).min(1.),
            reflection: pct(Reflection),
            thorns: pct(Thorns),
            charges: s.stat(Interception).round() as u32,
            counter: None,
        };
        guard.show(a, now);
        self.effects.guards.lock().insert(a.uuid(), guard);
    }

    pub(super) fn resolve(
        &self,
        p: &Arc<Player>,
        s: &Arc<Spell>,
        at: DVec3,
        direct: Option<i32>,
        dir: impl Into<super::ImpactDirection>,
        now: u64,
    ) {
        self.resolve_scaled(p, s, at, direct, dir.into(), now, 1.);
    }

    pub(super) fn resolve_scaled(
        &self,
        p: &Arc<Player>,
        s: &Arc<Spell>,
        at: DVec3,
        direct: Option<i32>,
        dir: super::ImpactDirection,
        now: u64,
        strength: f32,
    ) {
        let w = p.get_world();
        if s.has(OnImpact) {
            self.movement(p, s, p.look_angle(), now);
        }
        if s.has(Grapple) {
            let delta = at - p.position();
            let reach = s.stat(Grapple);
            if delta.length() <= reach && delta.length() > 1. {
                push(
                    p.as_ref(),
                    (delta * 0.25 + DVec3::Y * 0.35).clamp_length_max(MAX_IMPULSE),
                );
                p.reset_fall_distance();
            }
        }
        if s.has(Exchange)
            && !s.has(Mercy)
            && !p.is_passenger()
            && !p.is_awaiting_teleport()
            && let Some(other) = super::mobs_in_sphere(&w, at, s.stat(Exchange), None)
                .into_iter()
                .find(|e| !e.is_passenger() && visible(&w, at, e.bounding_box().center()))
        {
            let here = p.position();
            let there = other.position();
            if island::safe(&w, p.as_ref(), there)
                && island::safe(&w, other.as_ref(), here)
                && other.try_set_position(here).is_ok()
                && !techniques::blink(p, there)
                && let Err(err) = other.try_set_position(there)
            {
                log::debug!("Exchange rollback failed: {err}");
            }
        }
        let fallen = if s.has(Resurrection) && !s.has(Mercy) {
            super::mobs_in_sphere(&w, at, s.radius(), None)
        } else {
            Vec::new()
        };
        self.effects.terrain.apply(p, &w, s, at, dir, now);
        let mode = if s.has(Lingering) && !s.has(Mercy) && dir.travel != DVec3::ZERO {
            self.effects.linger(p, s, at, now, strength)
        } else {
            ImpactMode::Normal
        };
        s.apply_impact(p, &w, at, strength, dir, direct, mode);
        if s.has(Ward) {
            let until = now + s.buff_ticks(Ward, super::impact::BUFF_TICKS) as u64;
            for a in super::players_in_sphere(&w, at, s.base_radius() + 1.) {
                if s.supports(p, &a)
                    && Some(a.id()) != direct
                    && a.get_absorption_amount() > 0.
                    && visible(&w, at, a.bounding_box().center())
                {
                    self.effects.wards.lock().insert(
                        a.uuid(),
                        WardSource {
                            spell: Arc::clone(s),
                            world: Arc::downgrade(&w),
                            until,
                        },
                    );
                }
            }
        }
        if !s.has(Familiar) && s.personal_guard() {
            let mut recipients = super::players_in_sphere(&w, at, s.base_radius() + 1.);
            recipients.retain(|a| {
                s.supports(p, a)
                    && Some(a.id()) != direct
                    && visible(&w, at, a.bounding_box().center())
            });
            // The caster's guard was armed on launch. A late impact or
            // extra bolt must never refill a spent shield.
            if !s.has(OnImpact) {
                recipients.retain(|a| a.id() != p.id());
            } else if !recipients.iter().any(|a| a.id() == p.id()) {
                recipients.push(Arc::clone(p));
            }
            for a in recipients {
                self.arm_guard(&a, s, now);
            }
        }
        for r in [Sanctuary, Purification, Weathercall, Totem] {
            if !s.has(r) {
                continue;
            }
            let life = if r == Sanctuary {
                ticks(s.stat(r))
            } else {
                s.duration(WINDOW as i32) as u64
            };
            // The initial impact already dealt damage. Start the storm a second
            // later and include the final pulse at the end of its lifetime.
            let storm = r == Weathercall;
            let first = if storm { now + SECOND } else { now };
            self.effects.add(
                p,
                s,
                at,
                first,
                now + life + u64::from(storm),
                Task::Field(r, dir.face),
            );
        }
        for r in [Familiar, Sentinel, Swarm, Decoy, Possession, Resurrection] {
            if !s.has(r) || r == Resurrection && !fallen.iter().any(|e| !e.is_alive()) {
                continue;
            }
            let life = if matches!(r, Decoy | Possession) {
                ticks(s.stat(r))
            } else {
                s.summon_ticks(r)
            };
            let count = if r == Familiar {
                let cast = Arc::downgrade(s);
                let mut summoned = self.effects.summoned.lock();
                if summoned
                    .get(&p.uuid())
                    .is_some_and(|(last, until)| now < *until || last.ptr_eq(&cast))
                {
                    continue;
                }
                summoned.insert(p.uuid(), (cast, now + life));
                // A delayed trigger or a long flight can outlast the original cast timer.
                self.familiar_ready
                    .lock()
                    .entry(p.uuid())
                    .and_modify(|until| *until = (*until).max(now + life));
                s.familiar_count()
            } else if r == Swarm {
                s.stat(r).round().min(30.) as usize
            } else {
                1
            };
            for n in 0..count {
                if let Some(mut spirit) = spirits::Spirit::new(
                    p,
                    &w,
                    s,
                    r,
                    at,
                    n as f64 * std::f64::consts::TAU / count as f64,
                    fallen
                        .iter()
                        .find(|e| !e.is_alive())
                        .map(|e| e.entity_type()),
                ) {
                    if r == Familiar && s.escort() {
                        spirit.attach(&self.escorts, p, s);
                    }
                    self.effects
                        .add(p, s, at, now, now + life, Task::Spirit(spirit));
                }
            }
        }
    }

    pub(super) fn update(&self, now: u64) {
        self.escorts.prune();
        if now.is_multiple_of(SECOND) {
            self.familiar_ready.lock().retain(|_, until| *until > now);
            self.effects
                .summoned
                .lock()
                .retain(|_, (cast, until)| *until > now || cast.strong_count() > 0);
        }
        self.effects.terrain.expire(now);
        self.effects
            .wards
            .lock()
            .retain(|_, source| source.until > now);
        let mut returns = Vec::new();
        let mut guards = std::mem::take(&mut *self.effects.guards.lock());
        guards.retain(|_, g| {
            let Some(p) = g.owner.upgrade() else {
                return false;
            };
            let w = p.get_world();
            if now >= g.until
                || !g.world.ptr_eq(&Arc::downgrade(&w))
                || !Entity::is_alive(p.as_ref())
            {
                return false;
            }
            if let Some((id, amount)) = g.counter.take() {
                if let Some(other) = w.players.get_by_entity_id(id) {
                    if g.thorns > 0. {
                        returns.push((Arc::clone(&p), other, amount * g.thorns));
                    }
                } else if let Some(e) = w.get_entity_by_id(id)
                    && barrage::hostile(e.as_ref())
                {
                    hit(&p, &w, e.as_ref(), amount * g.thorns);
                }
            }
            let before = g.charges;
            if g.charges > 0 {
                for e in nearby(&w, p.position(), INTERCEPT_RADIUS) {
                    if e.as_projectile().is_some()
                        && e.projectile_owner().is_none_or(|a| a.id() != p.id())
                        && e.velocity().dot(p.position() - e.position()) > 0.
                    {
                        e.set_removed(RemovalReason::Discarded);
                        g.charges -= 1;
                        if g.charges == 0 {
                            break;
                        }
                    }
                }
            }
            if guard::refresh(now) || before != g.charges {
                g.show(&p, now);
            }
            g.capacity > 0.
                || g.reduction > 0.
                || g.reflection > 0.
                || g.thorns > 0.
                || g.wind > 0.
                || g.charges > 0
        });
        self.effects.guards.lock().extend(guards);
        for (p, other, amount) in returns {
            Self::retaliate(&p, &other, amount);
        }
        let signals = std::mem::take(&mut *self.effects.signals.lock());
        let mut jobs = std::mem::take(&mut *self.effects.jobs.lock());
        jobs.retain_mut(|job| {
            let (Some(p), Some(w)) = (job.owner.upgrade(), job.world.upgrade()) else {
                return false;
            };
            if now >= job.until
                || !p.has_joined_world()
                || !Entity::is_alive(p.as_ref())
                || !Arc::ptr_eq(&p.get_world(), &w)
            {
                return false;
            }
            if let Task::Field(r @ (Sanctuary | Purification), _) = job.kind
                && (guard::refresh(now) || now == job.next)
            {
                let cue = format!(
                    "{} {} {} {}",
                    job.spell.visual_cue("circle", job.at, DVec3::ZERO, 1.),
                    r == Sanctuary,
                    (job.until - now).min(guard::LEASE),
                    job.spell.base_radius() + 1.
                );
                for viewer in allies(&w, job.at, guard::VIEW) {
                    viewer.send_packet(super::message(&cue));
                }
            }
            if now < job.next {
                return true;
            }
            let s = &job.spell;
            let at = job.at;
            match &mut job.kind {
                Task::Lingering { strength, .. } => {
                    if !w.is_loaded(BlockPos::from(at)) {
                        return false;
                    }
                    s.damage_area(&p, &w, at, *strength * 0.25, None, ImpactMode::DamageOnly);
                    job.next = now + PULSE_INTERVAL;
                    true
                }
                Task::Recall => {
                    if island::safe(&w, p.as_ref(), at) {
                        techniques::blink(&p, at);
                    }
                    false
                }
                Task::Gate {
                    kind,
                    cursor,
                    self_cast,
                    remaining,
                } => {
                    let signal = signals
                        .iter()
                        .find(|a| a.owner == p.uuid() && a.kind == *kind);
                    let ready = match *kind {
                        OnKill | OnDamage => signal.is_some(),
                        CriticalHealth => p.get_health() <= p.get_max_health() * CRITICAL,
                        Proximity => spell_targets(&w, &p, at, s.stat(Proximity))
                            .iter()
                            .any(|e| visible(&w, at, e.bounding_box().center())),
                        _ => true,
                    };
                    if ready {
                        if let Some(signal) = signal {
                            s.fx(&w, "echo", signal.at, DVec3::ZERO, 1.);
                        }
                        self.begin(&p, Arc::clone(s), now, *self_cast, *cursor);
                        *remaining -= 1;
                        job.next = now + interval(s, Periodic);
                    }
                    *remaining > 0
                }
                Task::Field(r, face) => {
                    if !w.is_loaded(BlockPos::from(at)) {
                        return false;
                    }
                    let radius = if matches!(*r, Totem | Weathercall) {
                        s.stat(*r)
                    } else {
                        s.base_radius() + 1.
                    };
                    job.next = now
                        + if *r == Purification {
                            interval(s, *r)
                        } else {
                            SECOND
                        };
                    // Healing circles already have a persistent, refreshed outline.
                    if *r == Weathercall && !s.has(Mercy) {
                        s.burst_fx(
                            &w,
                            at,
                            super::ImpactDirection {
                                self_cast: false,
                                travel: DVec3::Y,
                                face: *face,
                                beam: None,
                            },
                            0.4,
                            None,
                        );
                    } else if *r == Totem {
                        s.fx(&w, "utility", at, DVec3::ZERO, 0.4);
                    }
                    for a in super::players_in_sphere(&w, at, radius) {
                        if !s.supports(&p, &a) || !visible(&w, at, a.bounding_box().center()) {
                            continue;
                        }
                        match *r {
                            Sanctuary => a.heal(2. * s.power()),
                            Purification => {
                                if let Some(e) = a.active_mob_effects().into_iter().find(|e| {
                                    matches!(
                                        e.effect().category,
                                        super::super::MobEffectCategory::Harmful
                                    )
                                }) {
                                    dispel(a.as_ref(), e.effect());
                                }
                            }
                            _ => s.bless(&a, 0.4, 0.),
                        }
                    }
                    if *r == Weathercall && !s.has(Mercy) {
                        for point in spell_targets(&w, &p, at, radius)
                            .into_iter()
                            .map(|e| e.bounding_box().center())
                            .filter(|&point| visible(&w, at, point))
                            .take(3)
                        {
                            s.fx(&w, "arc", point + DVec3::Y * 3., -DVec3::Y * 3., 1.);
                            s.pulse(&p, &w, point, 0.25, (-DVec3::Y).into());
                        }
                    }
                    true
                }
                Task::Spirit(spirit) => spirit.tick(&p, &w, s, now, self),
            }
        });
        self.effects.jobs.lock().append(&mut jobs);
    }
}
