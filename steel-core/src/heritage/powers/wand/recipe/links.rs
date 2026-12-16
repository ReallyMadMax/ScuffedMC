//! Directed bonuses follow occupied recipe inputs. Only the last link crosses
//! the hub. Reconstruct links from the spell, never from client tooltip data.
use super::super::{
    SECOND, SEEK_RADIUS, SPARK_RANGE,
    impact::{BUFF_TICKS, DEBUFF_TICKS},
};
use super::{Element, Rune, Spell, WAND_CAPACITY};

#[derive(serde::Serialize)]
pub(super) struct Link {
    pub source: usize,
    pub target: usize,
    pub from: &'static str,
    pub to: &'static str,
    pub stat: &'static str,
    pub before: String,
    pub after: String,
}
use Rune::{
    Barrier, Echo, Familiar, Focus, Harvest, Homing, Lasting, Magnet, Mend, Power, Reach,
    Reflection, Resurrection, Sentinel, Size, Split, Swarm, Swift, Ward,
};

impl Rune {
    pub(super) fn boost(self) -> Option<f64> {
        match self {
            Power => Some(0.35),
            Reach | Size | Lasting => Some(0.5),
            _ => None,
        }
    }
}

impl Spell {
    // Mirror SocketLayout's largest-first seating. A four-cell rune always
    // owns the whole left bank, even if its recipe index comes last.
    pub(crate) fn left_target(&self) -> usize {
        let mut space = WAND_CAPACITY / 2;
        let mut last = 0;
        for size in [4, 2, 1] {
            for (i, &cost) in self
                .element_slots
                .iter()
                .enumerate()
                .take(self.elements.len())
            {
                if cost == size && size <= space {
                    last = last.max(i);
                    space -= size;
                }
            }
        }
        last
    }

    fn boost_at(&self, i: usize) -> f64 {
        let kind = self.runes[i];
        let chained = if i > 0 && self.runes[i - 1] == kind {
            self.boost_at(i - 1)
        } else {
            0.
        };
        kind.boost().unwrap_or_default() * self.modifier_scale(i) * (1. + chained)
    }

    pub(super) fn incoming(&self, target: usize, kind: Rune) -> f64 {
        if kind == Size {
            return self.size_bonus();
        }
        if self.directed && target > 0 && self.runes[target - 1] == kind {
            self.boost_at(target - 1)
        } else {
            0.
        }
    }

    fn element_factor(&self, i: usize, kind: Rune) -> f64 {
        let n = self.runes.len();
        if n == 0 || self.runes[n - 1] != kind || i != self.left_target() {
            return 1.;
        }
        1. + self.incoming(n, kind)
    }

    fn unlinked_damage(&self, i: usize) -> f32 {
        self.base_damage(i) / self.elements.len() as f32
    }

    pub(crate) fn element_damage(&self, i: usize) -> f32 {
        self.unlinked_damage(i) * self.element_factor(i, Power) as f32
    }

    // Each run of Size contributes once, at the end of its booster chain.
    // All area modifiers and elements share this bonus, independent of order.
    pub(super) fn size_bonus(&self) -> f64 {
        if !self.directed {
            return 0.;
        }
        self.runes
            .iter()
            .enumerate()
            .filter(|(i, r)| **r == Size && self.runes.get(i + 1) != Some(&Size))
            .map(|(i, _)| self.boost_at(i))
            .sum()
    }

    // Size expands the plane independently of the spell's blast and Power links.
    fn panel_radius(bonus: f64) -> f64 {
        const BASE_RADIUS: f64 = 1.;
        (BASE_RADIUS * (1. + bonus)).min(Self::MAX_PANEL_RADIUS)
    }

    pub(crate) const MAX_PANEL_RADIUS: f64 = 8.;

    pub(crate) fn barrier_radius(&self) -> f64 {
        Self::panel_radius(self.size_bonus())
    }

    pub(crate) fn element_radius(&self, i: usize) -> f64 {
        if self.channels() {
            self.base_radius()
        } else {
            self.base_radius() * self.element_factor(i, Reach)
        }
    }

    pub(crate) fn element_ticks(&self, i: usize, base: i32) -> i32 {
        (f64::from(self.duration(base)) * self.element_scale(i) * self.element_factor(i, Lasting))
            as i32
    }

    pub(crate) fn buff_ticks(&self, kind: Rune, base: i32) -> i32 {
        (f64::from(self.duration(base)) * self.factor(kind, Lasting)) as i32
    }

    pub(crate) fn factor(&self, target: Rune, source: Rune) -> f64 {
        1. + self
            .runes
            .iter()
            .enumerate()
            .filter(|(_, r)| **r == target)
            .map(|(i, _)| self.incoming(i, source))
            .sum::<f64>()
    }

    pub(crate) fn magnet_radius(&self) -> f64 {
        self.base_radius() + 3. * self.bonus(Magnet)
    }

    // Tooltip numbers use the same quantities as impact and flight. The client
    // maps compact indices back to visible sockets, including gaps in the grid.
    pub(super) fn links(&self) -> Vec<Link> {
        let mut links = Vec::new();
        for (i, &kind) in self.runes.iter().enumerate() {
            if kind.boost().is_none() {
                continue;
            }
            if kind == Reach
                && self.channels()
                && let Some(channel) = self.runes.iter().position(|r| *r == Rune::Channel)
            {
                let others = self
                    .runes
                    .iter()
                    .enumerate()
                    .filter(|(j, r)| *j != i && **r == Reach)
                    .map(|(j, _)| self.modifier_scale(j))
                    .sum();
                links.push(Link {
                    source: i,
                    target: channel,
                    from: kind.label(),
                    to: Rune::Channel.label(),
                    stat: "Beam range (blocks)",
                    before: format!("{:.2}", self.beam_range(others)),
                    after: format!("{:.2}", self.range()),
                });
                continue;
            }
            let j = i + 1;
            let mult = 1. + self.boost_at(i);
            let e = self.left_target();
            let target = self.runes.get(j).copied().filter(|next| {
                kind != Size
                    || matches!(*next, Size | Magnet | Barrier | Reflection)
                    || next.stat().is_some_and(|(source, _, _)| source == Size)
            });
            if target.is_none() && self.elements.is_empty() {
                continue;
            }
            let name = target.map_or_else(|| self.elements[e].label(), Rune::label);
            let scaled = |label, base: f64| (label, base, base * mult);
            let (label, old, new) = match (kind, target) {
                (Power, None) => (
                    "Damage",
                    f64::from(self.unlinked_damage(e)),
                    f64::from(self.element_damage(e)),
                ),
                (Size, Some(Barrier | Reflection)) => (
                    "Shield radius (blocks)",
                    Self::panel_radius(self.size_bonus() - self.boost_at(i)),
                    self.barrier_radius(),
                ),
                (Size, None) => (
                    "Blast radius (blocks)",
                    self.radius_before_size() * (1. + self.size_bonus() - self.boost_at(i)),
                    self.base_radius(),
                ),
                (Reach, None) => (
                    "Radius (blocks)",
                    self.base_radius(),
                    self.element_radius(e),
                ),
                (Lasting, None) => {
                    let (label, ticks, scale) = match self.elements[e] {
                        Element::Venom | Element::Void => ("Enemy duration (s)", DEBUFF_TICKS, 1.),
                        Element::Divine => ("Enemy duration (s)", DEBUFF_TICKS, 2.),
                        _ => ("Ally duration (s)", BUFF_TICKS, 1.),
                    };
                    let seconds = |n: i32| f64::from(n) * scale / SECOND as f64;
                    (
                        label,
                        seconds((f64::from(self.duration(ticks)) * self.element_scale(e)) as i32),
                        seconds(self.element_ticks(e, ticks)),
                    )
                }
                (_, Some(r)) if r == kind => scaled(
                    "Bonus (%)",
                    100. * kind.boost().unwrap_or_default() * self.modifier_scale(j),
                ),
                (Reach, Some(Swift | Focus)) => {
                    ("Flight (blocks)", self.range() / mult, self.range())
                }
                (Reach, Some(Homing)) => scaled("Seek (blocks)", SEEK_RADIUS),
                (Reach, Some(Split)) => scaled("Spark travel (blocks)", SPARK_RANGE),
                (Reach | Size, Some(Magnet)) => {
                    let base = 3. * self.modifier_scale(j);
                    let new = base * (1. + self.incoming(j, Reach) + self.size_bonus());
                    ("Pickup bonus (blocks)", new - base * self.boost_at(i), new)
                }
                (Power, Some(Echo)) => scaled("Repeat strength (%)", 50. * self.modifier_scale(j)),
                (Power, Some(Split)) => scaled("Spark strength (%)", 30. * self.modifier_scale(j)),
                (Power, Some(Mend)) => scaled(
                    "Healing (HP)",
                    2. * self.modifier_scale(j) * f64::from(self.power()),
                ),
                (Lasting, Some(r @ (Familiar | Swarm | Sentinel | Resurrection))) => (
                    "Lifetime (s)",
                    Self::summon_base(r) as f64 / SECOND as f64,
                    self.summon_ticks(r) as f64 / SECOND as f64,
                ),
                (Lasting, Some(r @ (Ward | Harvest))) => (
                    "Duration (s)",
                    f64::from(self.duration(BUFF_TICKS)) / SECOND as f64,
                    f64::from(self.buff_ticks(r, BUFF_TICKS)) / SECOND as f64,
                ),
                (_, Some(r))
                    if let Some((source, _, label)) = r.stat()
                        && source == kind =>
                {
                    let new = self.stat_at(j);
                    let before = if kind == Size {
                        new * (1. - self.boost_at(i) / (1. + self.size_bonus()))
                    } else {
                        new / mult
                    };
                    (label, before, new)
                }
                _ => ("", 0., 0.),
            };
            links.push(Link {
                source: i,
                target: if target.is_some() {
                    j
                } else {
                    self.runes.len() + e
                },
                from: kind.label(),
                to: name,
                stat: label,
                before: format!("{old:.2}"),
                after: format!("{new:.2}"),
            });
        }
        links
    }
}
