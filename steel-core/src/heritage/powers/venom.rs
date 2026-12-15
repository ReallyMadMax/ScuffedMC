//! Assassin potions and bounded death-triggered effects.
use super::{
    Arc, Assassin, Cast, DVec3, Entity, LivingEntity, MobEffectInstance, Player, PowerBook, SECOND,
    Weak, World, allies, effect, message, nearby, shared::report,
};
use crate::inventory::container::Container;
use steel_registry::{
    data_components::{PotionContents, vanilla_components::POTION_CONTENTS},
    item_stack::ItemStack,
    vanilla_items as items,
};

#[derive(Default)]
pub(super) struct Venom {
    ink: Option<MobEffectInstance>,
    hits: u8,
    infected: Vec<(Weak<dyn Entity>, Vec<MobEffectInstance>)>,
    patches: Vec<(DVec3, u64)>,
}

fn cue(w: &World, kind: u8, from: DVec3, to: DVec3) {
    let msg = format!(
        "venom {kind} {:.2} {:.2} {:.2} {:.2} {:.2} {:.2}",
        from.x, from.y, from.z, to.x, to.y, to.z
    );
    for viewer in allies(w, from, super::FX_RANGE) {
        viewer.send_packet(message(&msg));
    }
}
fn trade(
    p: &Player,
    w: &Arc<World>,
    matches: impl Fn(&ItemStack) -> bool,
    result: ItemStack,
) -> bool {
    let mut inv = p.inventory.lock();
    let Some(slot) = (0..36).find(|&i| matches(inv.get_item(i))) else {
        return false;
    };
    inv.remove_item(slot, 1);
    let rest = inv.add_or_return(result);
    drop(inv);
    if !rest.is_empty() {
        w.pop_resource(p.block_position(), rest);
    }
    true
}
fn poison(stack: &ItemStack) -> bool {
    stack.is(&items::POTION)
        && stack
            .get_or_default(POTION_CONTENTS, PotionContents::empty())
            .custom_effects()
            .iter()
            .any(|e| e.effect() == effect::POISON)
}
fn refreshed(m: &MobEffectInstance) -> MobEffectInstance {
    MobEffectInstance::with_duration(m.effect(), m.duration().max(160), m.amplifier())
}
impl PowerBook {
    pub(crate) fn ink_strike(&self, p: &Player, target: &dyn Entity) {
        let Some(l) = target.as_living_entity() else {
            return;
        };
        let charge = {
            let mut casts = self.running.lock();
            let Some(c) = casts.iter_mut().find(|c| {
                c.class == Assassin
                    && c.id == 14
                    && c.venom.hits > 0
                    && c.owner.upgrade().is_some_and(|o| o.id() == p.id())
            }) else {
                return;
            };
            let Some(m) = c.venom.ink.as_ref() else {
                return;
            };
            c.venom.hits -= 1;
            (
                MobEffectInstance::with_duration(m.effect(), m.duration(), m.amplifier()),
                c.venom.hits,
            )
        };
        l.add_mob_effect(charge.0);
        cue(&p.get_world(), 14, p.position(), target.position());
        report(p, &format!("Venom Ink · {} strikes left", charge.1));
    }
}

impl Cast {
    pub(super) fn venom(&mut self, p: &Arc<Player>, w: &Arc<World>, book: &PowerBook) {
        let here = p.position();
        if self.age == 0 && self.id == 22 {
            let mut consumed = false;
            for c in book.running.lock().iter_mut() {
                if c.class == Assassin
                    && c.id == 14
                    && c.owner.upgrade().is_some_and(|o| o.id() == p.id())
                    && c.venom.hits > 0
                    && c.venom
                        .ink
                        .as_ref()
                        .is_some_and(|m| m.effect() == effect::POISON)
                {
                    c.venom.hits -= 1;
                    consumed = true;
                    break;
                }
            }
            if consumed
                || trade(p, w, poison, ItemStack::new(&items::GLASS_BOTTLE))
                || p.remove_mob_effect(effect::POISON)
            {
                effect(p.as_ref(), effect::REGENERATION, 160, 2);
                cue(w, 22, here, here);
                report(p, "Antidote · poison converted into regeneration");
            } else {
                report(p, "Antidote · steal poison with Venom Ink or Distill first");
            }
            self.duration = 0;
            return;
        }
        if matches!(self.id, 14 | 17) {
            if self.age > 0 {
                return;
            }
            for e in nearby(w, here, 12.) {
                let Some(l) = e.as_living_entity() else {
                    continue;
                };
                let mut effects = l.active_mob_effects();
                effects.sort_by_key(|m| m.effect() != effect::POISON);
                let Some(m) = effects
                    .into_iter()
                    .find(|m| self.id == 14 || m.effect() == effect::POISON)
                else {
                    continue;
                };
                if self.id == 17 {
                    let mut potion = ItemStack::new(&items::POTION);
                    potion.set(
                        steel_registry::data_components::vanilla_components::CUSTOM_NAME,
                        text_components::TextComponent::plain("Distilled Poison"),
                    );
                    potion.set(
                        POTION_CONTENTS,
                        PotionContents::empty().with_effect_added(m.to_saved()),
                    );
                    if !trade(p, w, |s| s.is(&items::GLASS_BOTTLE), potion) {
                        report(p, "Distill · carry an empty glass bottle");
                        self.duration = 0;
                        return;
                    }
                    report(p, "Distill · bottled remaining poison");
                } else {
                    self.venom.hits = 3;
                    report(
                        p,
                        "Venom Ink · next three melee hits carry the stolen effect",
                    );
                }
                super::dispel(l, m.effect());
                cue(w, self.id, e.position(), here);
                self.venom.ink = Some(m);
                return;
            }
            report(
                p,
                "Find an affected enemy within 12 blocks · poison takes priority",
            );
            self.duration = 0;
            return;
        }
        if self.age == 0 {
            // Give testers a first dose when there isn't already a poisoned enemy.
            let mobs = nearby(w, here, 16.);
            if !mobs.iter().any(|e| {
                e.as_living_entity()
                    .is_some_and(|l| l.has_mob_effect(effect::POISON))
            }) {
                for e in &mobs {
                    if let Some(l) = e.as_living_entity()
                        && l.add_mob_effect(MobEffectInstance::with_duration(
                            effect::POISON,
                            240,
                            0,
                        ))
                    {
                        cue(w, self.id, here, e.position());
                        break;
                    }
                }
            }
            report(p, "Defeat a poisoned hostile · undead are immune to poison");
        }
        self.venom.infected.retain(|(weak, doses)| {
            let Some(e) = weak.upgrade() else {
                return false;
            };
            let Some(l) = e.as_living_entity() else {
                return false;
            };
            if !l.is_dead_or_dying() {
                return e.is_alive() && l.has_mob_effect(effect::POISON);
            }
            let at = e.position();
            if self.id == 21 {
                if self.venom.patches.len() < 12 {
                    self.venom.patches.push((at, self.age + 6 * SECOND));
                }
                report(p, "Black Bloom · slowing patch");
            } else {
                let mut count = 0;
                for target in nearby(w, at, 10.) {
                    if let Some(victim) = target.as_living_entity() {
                        for dose in doses {
                            victim.add_mob_effect(refreshed(dose));
                        }
                        cue(w, 18, at, target.position());
                        count += 1;
                        if count == 3 {
                            break;
                        }
                    }
                }
                report(p, &format!("Chain Reaction · {count} nearby targets"));
            }
            false
        });
        if self.age.is_multiple_of(4) {
            for e in nearby(w, here, 20.) {
                if self.venom.infected.len() >= 32 {
                    break;
                }
                if let Some(l) = e.as_living_entity()
                    && l.has_mob_effect(effect::POISON)
                    && !self
                        .venom
                        .infected
                        .iter()
                        .any(|(weak, _)| weak.ptr_eq(&Arc::downgrade(&e)))
                {
                    self.venom
                        .infected
                        .push((Arc::downgrade(&e), l.active_mob_effects()));
                }
            }
            self.venom.patches.retain(|(_, until)| *until > self.age);
            for &(at, _) in &self.venom.patches {
                for e in nearby(w, at, 4.) {
                    if let Some(l) = e.as_living_entity() {
                        effect(l, effect::SLOWNESS, 30, 4);
                    }
                }
                cue(w, 21, at, at);
            }
        }
    }
}
