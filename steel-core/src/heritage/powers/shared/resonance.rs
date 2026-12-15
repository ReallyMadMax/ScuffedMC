//! Sample equipment outside the buff lock. Damage callbacks may already hold the inventory.
use super::{Cast, Player, PowerBook, SECOND, report};
use crate::entity::Entity;
use crate::{inventory::container::Container, player::player_inventory::PlayerInventory};
use std::sync::Arc;
use steel_registry::{
    data_components::vanilla_components::{ItemEnchantments, STORED_ENCHANTMENTS},
    vanilla_items as items,
};
use steel_utils::Identifier;

#[derive(Clone, Default)]
pub(super) struct Pulse {
    until: u64,
    runes: Arc<[Identifier]>,
}
impl Pulse {
    pub(super) fn live(&self, now: u64) -> bool {
        self.until > now && !self.runes.is_empty()
    }
    pub(super) fn has(&self, now: u64, key: &Identifier) -> bool {
        self.live(now) && self.runes.contains(key)
    }
}

fn matching(inv: &PlayerInventory, amplified: bool) -> Vec<Identifier> {
    let mut list = Vec::new();
    let hand = usize::from(inv.get_selected_slot());
    let off = PlayerInventory::SLOT_OFFHAND;
    for source in [hand, off] {
        if source == off && !amplified {
            break;
        }
        let Some(enchants) = inv.get_item(source).get_enchantments() else {
            continue;
        };
        for (key, level) in enchants.iter() {
            if *level > 0
                && !list.contains(key)
                && !super::super::books::curse(key)
                && (36..off).chain([hand, off]).any(|other| {
                    other != source
                        && (other != off || amplified)
                        && inv.get_item(other).get_enchantment_level(key) > 0
                })
            {
                list.push(key.clone());
            }
        }
    }
    list.sort_by_key(ToString::to_string);
    list
}
fn names(keys: &[Identifier]) -> String {
    keys.iter()
        .take(4)
        .map(|k| k.to_string().replace("minecraft:", "").replace('_', " "))
        .collect::<Vec<_>>()
        .join(", ")
}

fn charge(inv: &mut PlayerInventory) -> Option<Vec<Identifier>> {
    let shard = inv.get_offhand_item();
    if !shard.is(&items::AMETHYST_SHARD) || shard.count() != 1 {
        return None;
    }
    if let Some(stored) = shard.get(STORED_ENCHANTMENTS) {
        return Some(stored.iter().map(|(key, _)| key.clone()).collect());
    }
    let keys = matching(inv, false);
    if !keys.is_empty() {
        let mut runes = ItemEnchantments::empty();
        for key in &keys {
            runes.set(key.clone(), 1);
        }
        inv.get_offhand_item_mut().set(STORED_ENCHANTMENTS, runes);
    }
    Some(keys)
}
fn release(inv: &mut PlayerInventory, slot: u8) -> Option<Vec<Identifier>> {
    let shard = inv.get_offhand_item();
    let held = inv.get_selected_item();
    if !shard.is(&items::AMETHYST_SHARD)
        || shard.count() != 1
        || slot == inv.get_selected_slot()
        || !held.is_damageable_item()
    {
        return None;
    }
    let runes: Vec<_> = shard
        .get(STORED_ENCHANTMENTS)?
        .iter()
        .filter(|(key, _)| held.get_enchantment_level(key) > 0 && !super::super::books::curse(key))
        .map(|(key, _)| key.clone())
        .collect();
    if runes.is_empty() {
        return None;
    }
    inv.get_offhand_item_mut().shrink_one();
    Some(runes)
}

impl Cast {
    pub(super) fn resonate(&mut self, p: &Player, book: &PowerBook, now: u64) {
        if self.id == 29 {
            if let Some(slot) = self.crystal_slot {
                let Some(keys) = release(&mut p.inventory.lock(), slot) else {
                    return;
                };
                report(p, &format!("Capacitor · {} +1 for 15s", names(&keys)));
                book.enchantments.lock().entry(p.id()).or_default().crystal = Pulse {
                    until: now + 15 * SECOND,
                    runes: keys.into(),
                };
                let at = p.position();
                let cue = format!("fx Enchanting 29 -1 {:.2} {:.2} {:.2} 18", at.x, at.y, at.z);
                for viewer in super::allies(&p.get_world(), at, 32.) {
                    viewer.send_packet(super::message(&cue));
                }
                self.duration = self.age;
            } else if self.age.is_multiple_of(5) {
                let mut inv = p.inventory.lock();
                let Some(keys) = charge(&mut inv) else {
                    drop(inv);
                    report(p, "Capacitor · put one amethyst shard in your offhand");
                    self.duration = self.age;
                    return;
                };
                if !keys.is_empty() {
                    self.crystal_slot = Some(inv.get_selected_slot());
                    drop(inv);
                    report(
                        p,
                        &format!("Banked {} · swap to a matching tool", names(&keys)),
                    );
                } else if self.age == 0 {
                    drop(inv);
                    report(p, "Capacitor · match your held enchantment with armour");
                }
            }
            return;
        }
        if !self.age.is_multiple_of(5) {
            return;
        }
        let amplified = self.id == 21;
        let keys = matching(&p.inventory.lock(), amplified);
        let changed = {
            let mut states = book.enchantments.lock();
            let buffs = states.entry(p.id()).or_default();
            let pulse = if amplified {
                &mut buffs.amplified
            } else {
                &mut buffs.resonance
            };
            let changed = pulse.runes.as_ref() != keys.as_slice();
            pulse.until = now + 5;
            if changed {
                pulse.runes = keys.into();
            }
            (changed || self.age == 0).then(|| Arc::clone(&pulse.runes))
        };
        if let Some(keys) = changed {
            let name = if amplified { "Amplifier" } else { "Resonance" };
            if keys.is_empty() {
                report(p, &format!("{name} · no shared enchantments"))
            } else {
                report(p, &format!("{name} · {} +1", names(&keys)))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use steel_registry::{init_vanilla_registry, item_stack::ItemStack, vanilla_enchantments as e};
    #[test]
    fn rune_matching_offhand_and_crystal_follow_real_equipment() {
        init_vanilla_registry();
        let mut inv = PlayerInventory::new();
        let mut tool = ItemStack::new(&items::DIAMOND_PICKAXE);
        tool.upgrade_enchantment(e::EFFICIENCY.key.clone(), 3);
        tool.upgrade_enchantment(e::UNBREAKING.key.clone(), 2);
        inv.set_selected_item(tool.clone());
        inv.set_offhand_item(tool.clone());
        assert!(matching(&inv, false).is_empty());
        assert_eq!(matching(&inv, true).len(), 2);
        let mut helmet = ItemStack::new(&items::IRON_HELMET);
        helmet.upgrade_enchantment(e::UNBREAKING.key.clone(), 1);
        inv.set_item(39, helmet);
        let keys = matching(&inv, false);
        assert_eq!(keys, vec![e::UNBREAKING.key.clone()]);
        let buffs = super::super::Enchantments {
            resonance: Pulse {
                until: 10,
                runes: keys.clone().into(),
            },
            ..Default::default()
        };
        let after = buffs.snapshot(&tool, 9);
        assert_eq!(after.get_enchantment_level(&e::UNBREAKING.key), 3);
        assert_eq!(after.get_enchantment_level(&e::EFFICIENCY.key), 3);
        assert_eq!(
            buffs
                .snapshot(&tool, 10)
                .get_enchantment_level(&e::UNBREAKING.key),
            2
        );
        inv.set_offhand_item(ItemStack::new(&items::AMETHYST_SHARD));
        assert_eq!(charge(&mut inv), Some(keys.clone()));
        assert!(release(&mut inv, 0).is_none());
        inv.set_selected_slot(1);
        inv.set_selected_item(ItemStack::new(&items::IRON_AXE));
        assert!(release(&mut inv, 0).is_none());
        inv.set_item(39, ItemStack::empty());
        inv.set_selected_item(tool);
        assert_eq!(release(&mut inv, 0), Some(keys));
        assert!(inv.get_offhand_item().is_empty());
        assert!(release(&mut inv, 0).is_none());
    }
}
