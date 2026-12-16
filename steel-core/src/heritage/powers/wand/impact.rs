use super::super::{LivingEntity, cleanse, effect, hit, push};
use super::{
    Arc, DVec3, Element, Entity, ImpactDirection, Player, Rune, Spell, Wood, World, opponents,
    players_in_sphere, shared, spell_targets, visible,
};
use Element::{
    Air, Cosmic, Dark, Divine, Earth, Fire, Ice, Light, Lightning, Nature, Venom, Void, Water,
};

pub(super) const BUFF_TICKS: i32 = 160;
pub(super) const DEBUFF_TICKS: i32 = 60;

#[derive(Clone, Copy)]
pub(super) enum ImpactMode {
    Normal,
    DamageOnly,
    Pulse,
    Lingering { id: u64, ticks: u64 },
}

impl Spell {
    pub(super) fn duration(&self, base: i32) -> i32 {
        let extra =
            self.bonus(Rune::Lasting) + self.wood_bonus(Wood::Jungle) + self.bonus(Rune::Stasis);
        (base as f32 * (1. + 0.5 * extra as f32) * self.power()) as i32
    }

    pub(super) fn bless(&self, p: &Player, strength: f32, distance: f64) {
        let ordinary = distance <= self.base_radius() + 1.;
        let mut healing = self.bonus(Rune::Mend) + self.wood_bonus(Wood::Cherry);
        if ordinary && self.has(Rune::Cleanse) {
            cleanse(p);
        }
        if ordinary && self.has(Rune::Harvest) {
            effect(
                p,
                &effect::HASTE,
                self.buff_ticks(Rune::Harvest, BUFF_TICKS),
                1,
            );
        }
        if ordinary && self.has(Rune::Ward) {
            effect(
                p,
                &effect::ABSORPTION,
                self.buff_ticks(Rune::Ward, BUFF_TICKS),
                0,
            );
        }
        if !ordinary {
            healing = 0.;
        }
        for (i, &element) in self.elements.iter().enumerate() {
            if distance > self.element_radius(i) + 1. {
                continue;
            }
            let ticks = self.element_ticks(i, BUFF_TICKS);
            let kind = match element {
                Fire => &effect::FIRE_RESISTANCE,
                Ice => &effect::SPEED,
                Earth => &effect::RESISTANCE,
                Lightning => &effect::HASTE,
                Cosmic => &effect::JUMP_BOOST,
                Dark => &effect::INVISIBILITY,
                Void => {
                    super::super::dispel(p, &effect::BLINDNESS);
                    continue;
                }
                Light => &effect::NIGHT_VISION,
                Divine => {
                    healing += 1.;
                    continue;
                }
                Water => {
                    p.clear_fire();
                    &effect::WATER_BREATHING
                }
                Air => &effect::SLOW_FALLING,
                Nature => &effect::REGENERATION,
                Venom => {
                    super::super::dispel(p, &effect::POISON);
                    continue;
                }
            };
            effect(p, kind, ticks, 0);
        }
        if healing > 0. {
            p.heal(2. * healing as f32 * self.power() * strength);
        }
    }

    pub(super) fn supports(&self, caster: &Player, other: &Player) -> bool {
        self.has(Rune::Mercy) || !opponents(caster, other)
    }

    // A scheduled pulse can fall inside an earlier hit's vanilla cooldown.
    // Preserve same-tick protection against overlapping splash and forked bolts.
    pub(super) fn spell_hit(
        &self,
        p: &Arc<Player>,
        w: &World,
        target: &dyn Entity,
        amount: f32,
        pulse: bool,
    ) -> bool {
        if (pulse || self.has(Rune::Periodic))
            && let Some(body) = target.as_living_entity()
            && let previous @ 11..=19 = body.damage_cooldown_time()
        {
            body.set_damage_cooldown_time(0);
            let applied = hit(p, w, target, amount);
            body.set_damage_cooldown_time(previous.max(body.damage_cooldown_time()));
            applied
        } else {
            hit(p, w, target, amount)
        }
    }

    pub(super) fn burst_fx(
        &self,
        w: &World,
        at: DVec3,
        hit: ImpactDirection,
        strength: f32,
        direct: Option<i32>,
    ) {
        self.impact_fx(w, at, hit, strength, direct, ImpactMode::Normal);
    }

    fn impact_fx(
        &self,
        w: &World,
        at: DVec3,
        hit: ImpactDirection,
        strength: f32,
        direct: Option<i32>,
        mode: ImpactMode,
    ) {
        let mut cue = self.visual_cue("burst", at, hit.travel, strength);
        if let Some(id) = direct {
            // Player hits are paired with a mitigation cue instead of a block face.
            cue.push_str(&format!(" {id}"));
        } else if let Some(face) = hit.face {
            cue.push_str(&format!(" face={}", face.as_str()));
        }
        if let ImpactMode::Lingering { id, ticks } = mode {
            if direct.is_none() && hit.face.is_none() {
                cue.push_str(" -");
            }
            cue.push_str(&format!(" {id} {ticks}"));
        }
        for viewer in super::allies(w, at, super::FX_RADIUS) {
            viewer.send_packet(super::message(&cue));
        }
    }

    pub(super) fn pulse(
        &self,
        p: &Arc<Player>,
        w: &World,
        at: DVec3,
        strength: f32,
        dir: ImpactDirection,
    ) {
        self.apply_impact(p, w, at, strength, dir, None, ImpactMode::Pulse);
    }

    pub(super) fn impact(
        &self,
        p: &Arc<Player>,
        w: &World,
        at: DVec3,
        strength: f32,
        hit_dir: ImpactDirection,
        direct: Option<i32>,
    ) {
        self.apply_impact(p, w, at, strength, hit_dir, direct, ImpactMode::Normal);
    }

    fn utility_cast(&self, hit: ImpactDirection) -> bool {
        use Rune::*;
        self.has(Mercy)
            || hit.self_cast
                && (self.personal_guard()
                    || self.runes.iter().any(|r| {
                        matches!(
                            r,
                            Sanctuary
                                | Purification
                                | Ward
                                | Magnet
                                | Cleanse
                                | Mend
                                | Harvest
                                | Dash
                                | Blink
                                | Ascension
                                | Glide
                                | Grapple
                                | Recoil
                                | Exchange
                                | Recall
                                | Excavation
                                | Cultivation
                                | Irrigation
                                | Transmutation
                                | Smelting
                                | Illumination
                                | Absorption
                                | Familiar
                                | Sentinel
                                | Swarm
                                | Decoy
                                | Possession
                                | Resurrection
                                | Totem
                                | Wall
                                | Bridge
                                | Pillar
                                | Dome
                                | Staircase
                                | Platform
                                | Cage
                        )
                    }))
    }

    pub(super) fn apply_impact(
        &self,
        p: &Arc<Player>,
        w: &World,
        at: DVec3,
        strength: f32,
        hit_dir: ImpactDirection,
        direct: Option<i32>,
        mode: ImpactMode,
    ) {
        let utility = self.utility_cast(hit_dir);
        if !utility {
            self.impact_fx(w, at, hit_dir, strength, direct, mode);
        }
        let r = self.radius();
        if self.has(Rune::Magnet) {
            shared::magnet(p, w, at, self.magnet_radius());
        }
        for ally in players_in_sphere(w, at, r + 1.) {
            if self.supports(p, &ally)
                && Some(ally.id()) != direct
                && visible(w, at, ally.bounding_box().center())
            {
                self.bless(
                    &ally,
                    strength,
                    ally.bounding_box().distance_to_sqr(at).sqrt(),
                );
            }
        }
        // Self-casts still apply ordinary elemental splash. Use the actual
        // hit result, including PvP, visibility and immunity checks.
        let damaged = self.damage_area(p, w, at, strength, direct, mode);
        if utility {
            if damaged {
                self.impact_fx(w, at, hit_dir, strength, direct, mode);
            } else {
                self.fx(w, "utility", at, hit_dir.travel, strength);
            }
        }
    }

    // Lingering rechecks occupants without replaying the impact or applying
    // launch impulses, buffs, status timers or terrain changes every half second.
    pub(super) fn damage_area(
        &self,
        p: &Arc<Player>,
        w: &World,
        at: DVec3,
        strength: f32,
        direct: Option<i32>,
        mode: ImpactMode,
    ) -> bool {
        let r = self.radius();
        let damage_only = matches!(mode, ImpactMode::DamageOnly);
        let pulse = damage_only || matches!(mode, ImpactMode::Pulse);
        if self.has(Rune::Mercy) {
            return false;
        }

        let mut damaged = false;
        let storm = self.contains(Water) && self.contains(Lightning);
        let reach = if storm { r * 1.75 } else { r };
        for enemy in spell_targets(w, p, at, reach) {
            // Direct player hits already resolved mitigation, damage and effects.
            if Some(enemy.id()) == direct {
                continue;
            }
            let bounds = enemy.bounding_box();
            let center = bounds.center();
            let distance = bounds.distance_to_sqr(at).sqrt();
            let local = if storm { distance / 1.75 } else { distance };
            if distance > reach || !visible(w, at, center) {
                continue;
            }

            if storm && !damage_only {
                self.fx(w, "arc", at, center - at, strength);
            }
            let damage: f32 = (0..self.elements.len())
                .filter(|&i| local <= self.element_radius(i))
                .map(|i| self.element_damage(i))
                .sum();
            if !self.spell_hit(p, w, enemy.as_ref(), damage * strength, pulse) {
                continue;
            }
            damaged = true;
            if damage_only {
                continue;
            }
            self.on_hit(enemy.as_ref(), local, center - at);
        }
        damaged
    }

    pub(super) fn on_hit(&self, enemy: &dyn Entity, local: f64, offset: DVec3) {
        let Some(body) = enemy.as_living_entity() else {
            return;
        };
        let steam = self.contains(Water) && self.contains(Fire);
        let mut impulse = DVec3::ZERO;
        let outward = offset.normalize_or_zero();
        for (i, &element) in self.elements.iter().enumerate() {
            if local > self.element_radius(i) {
                continue;
            }
            let ticks = self.element_ticks(i, DEBUFF_TICKS);
            let force = self.element_scale(i);
            match element {
                Fire if steam && local <= self.base_radius() => {
                    effect(body, &effect::BLINDNESS, ticks, 0)
                }
                Fire => enemy.ignite_for_ticks(ticks),
                Ice => effect(body, &effect::SLOWNESS, ticks, 2),
                Earth => effect(body, &effect::WEAKNESS, ticks, 1),
                Lightning => effect(body, &effect::SLOWNESS, ticks / 4, 5),
                Cosmic => impulse -= outward * (0.8 * force),
                Void => {
                    impulse -= outward * force;
                    effect(body, &effect::SLOWNESS, ticks, 1);
                }
                Dark => effect(body, &effect::BLINDNESS, ticks, 0),
                Light => effect(body, &effect::GLOWING, ticks * 2, 0),
                Water => {
                    enemy.clear_fire();
                    impulse += outward * (0.5 * force);
                }
                Air => impulse += DVec3::Y * (0.55 * force),
                Nature => effect(body, &effect::SLOWNESS, ticks * 2, 0),
                Venom => effect(body, &effect::POISON, ticks, 0),
                Divine => effect(body, &effect::WEAKNESS, ticks * 2, 0),
            }
        }
        if local <= self.base_radius() && self.has(Rune::Repel) {
            impulse += outward + DVec3::Y * 0.25;
        }
        if impulse.length_squared() > 0.01 {
            push(enemy, (impulse * self.power() as f64).clamp_length_max(1.6));
        }
    }
}
