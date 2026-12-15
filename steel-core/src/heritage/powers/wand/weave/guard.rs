//! The panel stays at the casting plane. Other defenses travel with the wearer.
use super::super::Channel;
use super::*;
use crate::entity::damage::DamageSource;
use steel_registry::vanilla_damage_types;

pub(super) const LEASE: u64 = REFRESH + 2;
const OFFSET: f64 = 1.35;
const CAST_PROXIMITY: f64 = 1.;
const REFRESH: u64 = SECOND / 4;
pub(super) const VIEW: f64 = 96.;

// Flat-top axial coordinates shared with GuardMotion. Size adds cells.
const CELL: f64 = 0.38;
type Cell = (i32, i32);
const NEIGHBORS: [Cell; 6] = [(1, 0), (0, 1), (-1, 1), (-1, 0), (0, -1), (1, -1)];

#[derive(Clone)]
pub(super) struct Panel {
    center: DVec3,
    normal: DVec3,
    radius: f64,
    damage: FxHashMap<Cell, f32>,
}

impl Panel {
    pub(super) fn new(p: &Player, spell: &Spell) -> Self {
        let normal = p.look_angle();
        Self {
            center: p.bounding_box().center() + normal * OFFSET,
            normal,
            radius: spell.barrier_radius(),
            damage: FxHashMap::default(),
        }
    }

    fn axes(&self) -> (DVec3, DVec3) {
        let side = self
            .normal
            .cross(if self.normal.y.abs() > 0.96 {
                DVec3::Z
            } else {
                DVec3::Y
            })
            .normalize();
        (side, side.cross(self.normal))
    }

    fn center_of(&self, (q, r): Cell) -> DVec3 {
        let (side, up) = self.axes();
        self.center
            + side * (1.5 * CELL * f64::from(q))
            + up * (3_f64.sqrt() * CELL * (f64::from(r) + 0.5 * f64::from(q)))
    }

    fn cell(&self, at: DVec3) -> Cell {
        let (side, up) = self.axes();
        let delta = at - self.center;
        let q = delta.dot(side) / (1.5 * CELL);
        let r = delta.dot(up) / (3_f64.sqrt() * CELL) - 0.5 * q;
        // Round cube coordinates, correcting the axis with the greatest error.
        let s = -q - r;
        let (mut a, mut b, c) = (q.round(), r.round(), s.round());
        if (a - q).abs() > (b - r).abs() && (a - q).abs() > (c - s).abs() {
            a = -b - c;
        } else if (b - r).abs() > (c - s).abs() {
            b = -a - c;
        }
        (a as i32, b as i32)
    }

    pub(super) fn remaining(&self, key: Cell, capacity: f32) -> f32 {
        (capacity - self.damage.get(&key).copied().unwrap_or_default()).max(0.)
    }

    pub(super) fn drain(&mut self, key: Cell, cost: f32, capacity: f32) -> f32 {
        let used = self.remaining(key, capacity).min(cost);
        if used <= 0. {
            return 0.;
        }
        *self.damage.entry(key).or_default() += used;
        for (q, r) in NEIGHBORS {
            let next = (key.0 + q, key.1 + r);
            if self.center_of(next).distance(self.center) <= self.radius + CELL {
                let damage = self.damage.entry(next).or_default();
                *damage = (*damage + used * 0.25).min(capacity);
            }
        }
        used
    }

    fn crossing(&self, start: DVec3, stop: DVec3, capacity: f32) -> Option<f64> {
        let ray = stop - start;
        let dot = ray.dot(self.normal);
        if dot.abs() < f64::EPSILON {
            return None;
        }
        let t = (self.center - start).dot(self.normal) / dot;
        ((0. ..=1.).contains(&t)
            && (start + ray * t).distance_squared(self.center) <= self.radius * self.radius
            && self.remaining(self.cell(start + ray * t), capacity) > 0.)
            .then_some(t)
    }

    pub(super) fn nearby(&self, p: &Player) -> bool {
        p.bounding_box()
            .center()
            .distance_squared(self.center - self.normal * OFFSET)
            <= CAST_PROXIMITY * CAST_PROXIMITY
    }
}

impl Guard {
    pub(super) fn show(&self, p: &Player, now: u64) {
        let world = p.get_world();
        let mut flags = 0;
        for (bit, active) in [
            self.capacity > 0.,
            self.reduction > 0.,
            self.reflection > 0.,
            self.thorns > 0.,
            self.charges > 0,
            self.wind > 0.,
        ]
        .into_iter()
        .enumerate()
        {
            if active {
                flags |= 1 << bit;
            }
        }
        let lease = (self.until - now).min(LEASE);
        let mut cue = format!(
            "{} {} {flags} {lease} {} {} {} {:.3}",
            self.spell
                .visual_cue("aura", self.panel.center, self.panel.normal, 1.),
            p.id(),
            self.spell.guard_tier(Barrier),
            self.spell.guard_tier(Fortification),
            self.spell.guard_tier(Reflection),
            1.0
        );
        if !self.panel.damage.is_empty() {
            use std::fmt::Write;
            cue.push(' ');
            for (&(q, r), &damage) in &self.panel.damage {
                let remaining = (1. - damage / self.capacity).max(0.);
                let _ = write!(cue, "{q},{r},{};", (remaining * 255.).ceil() as u8);
            }
        }
        for viewer in allies(&world, p.position(), VIEW) {
            viewer.send_packet(super::super::message(&cue));
        }
        if self.capacity > 0. && self.panel.center.distance_squared(p.position()) > 4. {
            for viewer in allies(&world, self.panel.center, VIEW) {
                if viewer.position().distance_squared(p.position()) > VIEW * VIEW {
                    viewer.send_packet(super::super::message(&cue));
                }
            }
        }
    }
}

impl Wands {
    // The diamond follows the wearer's yaw. Test the segment, not the
    // destination, so a fast beam and an off-center bolt see the same mirror.
    pub(in crate::heritage::powers::wand) fn mirror_hit<'a>(
        &self,
        players: &'a [Arc<Player>],
        start: DVec3,
        stop: DVec3,
        now: u64,
        channel: Option<&Channel>,
    ) -> Option<(&'a Arc<Player>, DVec3)> {
        const FORWARD: f64 = 0.81;
        const STANDING_HEIGHT: f64 = 1.8;
        let ray = stop - start;
        players
            .iter()
            .filter_map(|p| {
                let radius = if let Some(radius) =
                    channel.and_then(|c| c.mirrors.lock().get(&p.uuid()).map(|v| v.0))
                {
                    radius
                } else {
                    let guards = self.effects.guards.lock();
                    let g = guards.get(&p.uuid())?;
                    if g.until <= now || g.reflection <= 0. {
                        return None;
                    }
                    g.spell.barrier_radius()
                };
                let normal = super::super::escort::forward(p);
                let dot = ray.dot(normal);
                if dot >= -f64::EPSILON {
                    return None;
                }
                let height = p.bounding_box().height() / STANDING_HEIGHT;
                let center = p.position() + normal * FORWARD + DVec3::Y * height;
                let t = (center - start).dot(normal) / dot;
                if !(0. ..=1.).contains(&t) {
                    return None;
                }
                let at = start + ray * t;
                let d = at - center;
                let span = d.dot(normal.cross(DVec3::Y)).abs() + d.y.abs() / height;
                (span <= radius && visible(&p.get_world(), at, p.bounding_box().center()))
                    .then_some((p, at, t))
            })
            .min_by(|a, b| a.2.total_cmp(&b.2))
            .map(|(p, at, _)| (p, at))
    }

    pub(in crate::heritage::powers::wand) fn reflect_hit(
        &self,
        defender: &Arc<Player>,
        attacker: &dyn Entity,
        at: DVec3,
        attack: Option<&Spell>,
        channel: Option<&Channel>,
        now: u64,
    ) -> Option<f32> {
        let world = defender.get_world();
        if !attacker.is_alive()
            || !attacker.level().is_some_and(|w| Arc::ptr_eq(&w, &world))
            || !attacker
                .as_player()
                .map_or_else(|| barrage::hostile(attacker), |a| opponents(defender, a))
        {
            return None;
        }
        if let Some(factor) =
            channel.and_then(|c| c.mirrors.lock().get(&defender.uuid()).map(|v| v.1))
        {
            return Some(factor);
        }
        let (fraction, snapshot) = {
            let mut guards = self.effects.guards.lock();
            let g = guards.get_mut(&defender.uuid())?;
            if g.until <= now || g.reflection <= 0. || !g.world.ptr_eq(&Arc::downgrade(&world)) {
                return None;
            }
            (std::mem::take(&mut g.reflection), g.clone())
        };
        snapshot.show(defender, now);
        let spell = &snapshot.spell;
        let delta = attacker.bounding_box().center() - at;
        let cue = format!(
            "{} {} {}",
            spell.visual_cue("mirror", at, delta, 1.),
            defender.id(),
            spell.guard_tier(Reflection)
        );
        for viewer in allies(&world, at, super::super::FX_RADIUS) {
            viewer.send_packet(super::super::message(&cue));
        }
        let factor = fraction * (1. - attack.map_or(0., |s| s.edge(&spell.elements)) as f32);
        if let Some(c) = channel {
            c.mirrors
                .lock()
                .insert(defender.uuid(), (spell.barrier_radius(), factor));
        }
        Some(factor)
    }

    // Search cast positions rather than nearby players. A caster can leave the panel behind.
    pub(in crate::heritage::powers::wand) fn panel_hit(
        &self,
        p: &Player,
        w: &Arc<World>,
        start: DVec3,
        stop: DVec3,
        now: u64,
    ) -> Option<(Uuid, DVec3)> {
        let candidates: Vec<_> = self
            .effects
            .guards
            .lock()
            .iter()
            .filter_map(|(&id, g)| {
                if g.until <= now || g.capacity <= 0. || !g.world.ptr_eq(&Arc::downgrade(w)) {
                    return None;
                }
                Some((
                    id,
                    g.owner.upgrade()?,
                    g.panel.crossing(start, stop, g.capacity)?,
                ))
            })
            .collect();
        candidates
            .into_iter()
            .filter(|(_, owner, _)| opponents(p, owner))
            .min_by(|a, b| a.2.total_cmp(&b.2))
            .map(|(id, _, t)| (id, start.lerp(stop, t)))
    }

    pub(in crate::heritage::powers::wand) fn absorb_panel(
        &self,
        id: Uuid,
        hit: DVec3,
        attack: Option<&Spell>,
        damage: f32,
        now: u64,
    ) -> f32 {
        let mut guards = self.effects.guards.lock();
        let Some(g) = guards.get_mut(&id) else {
            return 1.;
        };
        if g.until <= now || g.capacity <= 0. {
            return 1.;
        }
        let Some(owner) = g.owner.upgrade() else {
            return 1.;
        };
        let cost = damage * (1. + attack.map_or(0., |s| s.edge(&g.spell.elements)) as f32);
        if cost <= 0. {
            return 1.;
        }
        let key = g.panel.cell(hit);
        let used = g.panel.drain(key, cost, g.capacity);
        if used <= 0. {
            return 1.;
        }
        let snapshot = g.clone();
        drop(guards);
        let at = snapshot.panel.center_of(key);
        let cue = format!(
            "{} {} {} 0 {:.4} 0 {:.3}",
            snapshot
                .spell
                .visual_cue("panel", at, snapshot.panel.normal, 1.),
            owner.id(),
            snapshot.spell.guard_tier(Barrier),
            snapshot.panel.remaining(key, snapshot.capacity) / snapshot.capacity,
            used / cost
        );
        for viewer in allies(&owner.get_world(), at, VIEW) {
            viewer.send_packet(super::super::message(&cue));
        }
        snapshot.show(&owner, now);
        1. - used / cost
    }

    // Physical hits have no wand sweep. Reconstruct the incoming segment at
    // damage time, using projectile velocity for shots from a moving shooter.
    pub(in crate::heritage::powers::wand) fn screen_panel(
        &self,
        player: &Player,
        attacker: &dyn Entity,
        dir: DVec3,
        damage: f32,
        now: u64,
    ) -> f32 {
        let end = player.bounding_box().center();
        let start = end + dir * attacker.bounding_box().center().distance(end);
        let world = Arc::downgrade(&player.get_world());
        let id = player.uuid();
        let crossing = self.effects.guards.lock().get(&id).and_then(|g| {
            if g.until <= now || g.capacity <= 0. || !g.world.ptr_eq(&world) {
                return None;
            }
            g.panel.crossing(start, end, g.capacity)
        });
        if let Some(t) = crossing {
            damage * self.absorb_panel(id, start.lerp(end, t), None, damage, now)
        } else {
            damage
        }
    }

    pub(super) fn retaliate(p: &Arc<Player>, target: &Player, amount: f32) {
        if opponents(p, target)
            && p.has_joined_world()
            && target.has_joined_world()
            && Arc::ptr_eq(&p.get_world(), &target.get_world())
        {
            let source =
                DamageSource::direct(&vanilla_damage_types::THORNS, Arc::<Player>::clone(p));
            target.hurt(&p.get_world(), &source, amount);
        }
    }
}

pub(super) fn refresh(now: u64) -> bool {
    now.is_multiple_of(REFRESH)
}
