//! Enchantment workbench. All book transfers consume their source in the same inventory lock.
use crate::inventory::container::Container;
mod inscriptions;
use super::shared::report;
use super::{
    Arc, Cast, ClipBlockShape, ClipFluid, Entity, Player, PowerBook, SECOND, World, allies, message,
};
use crate::inventory::menu::kinds::EnchantmentKind;
use steel_registry::{
    REGISTRY, RegistryExt, TaggedRegistryExt, blocks::block_state_ext::BlockStateExt,
    data_components::vanilla_components::CUSTOM_NAME, item_stack::ItemStack,
    vanilla_blocks as blocks, vanilla_enchantment_tags::EnchantmentTag, vanilla_items as items,
};
use steel_utils::Identifier;
use text_components::TextComponent;

pub(super) const fn seconds(id: u8) -> Option<u64> {
    match id {
        0 | 2..=7 | 9..=17 | 19..=20 | 27..=28 => Some(1),
        22 => Some(60),
        23 => Some(4),
        _ => None,
    }
}
pub(super) fn curse(key: &Identifier) -> bool {
    REGISTRY
        .enchantments
        .by_key(key)
        .is_some_and(|e| REGISTRY.enchantments.is_in_tag(e, &EnchantmentTag::CURSE))
}
pub(super) fn entries(item: &ItemStack) -> Vec<(Identifier, u32)> {
    let mut list: Vec<_> = item
        .get_enchantments_for_crafting()
        .into_iter()
        .flat_map(|v| v.iter())
        .map(|(key, level)| (key.clone(), *level))
        .collect();
    list.sort_by_key(|(k, _)| k.to_string());
    list
}
fn display(key: &Identifier, level: u32) -> String {
    format!(
        "{} {level}",
        key.to_string()
            .trim_start_matches("minecraft:")
            .replace('_', " ")
    )
}
pub(super) fn describe(stack: &ItemStack) -> String {
    entries(stack)
        .iter()
        .map(|(key, level)| display(key, *level))
        .collect::<Vec<_>>()
        .join(", ")
}
const SEAL: &str = "ancestry_grindstone_seal";

fn seal(stack: &mut ItemStack, last: bool) -> Option<String> {
    use steel_registry::data_components::CustomData;
    let mut choices = entries(stack).into_iter().filter(|(k, _)| !curse(k));
    let (key, level) = if last {
        choices.next_back()
    } else {
        choices.next()
    }?;
    let mut tag = simdnbt::owned::NbtCompound::new();
    tag.insert(SEAL, key.to_string());
    stack.set_custom_data(&CustomData::try_from_compound(tag)?);
    Some(display(&key, level))
}

pub(crate) fn sealed(stack: &ItemStack) -> Option<Identifier> {
    use steel_registry::data_components::vanilla_components::CUSTOM_DATA;
    let key = stack
        .get(CUSTOM_DATA)?
        .as_compound()
        .string(SEAL)?
        .to_string()
        .parse::<Identifier>()
        .ok()?;
    (stack.get_enchantments_for_crafting()?.get_level(&key) > 0 && !curse(&key)).then_some(key)
}

pub(crate) fn clear_seal(stack: &mut ItemStack) {
    use steel_registry::data_components::{CustomData, vanilla_components::CUSTOM_DATA};
    let Some(existing) = stack.get(CUSTOM_DATA) else {
        return;
    };
    if existing.as_compound().string(SEAL).is_none() {
        return;
    }
    let mut tag = existing.as_compound().clone();
    tag.remove(SEAL);
    if tag.is_empty() {
        stack.remove(CUSTOM_DATA);
    } else if let Some(data) = CustomData::try_from_compound(tag) {
        stack.set(CUSTOM_DATA, data);
    }
}

fn extract(item: &mut ItemStack, book: &mut ItemStack, last: bool) -> bool {
    if inscriptions::bound(item)
        || !book.is(&items::BOOK)
        || book.count() != 1
        || item.count() != 1
        || item.is(&items::ENCHANTED_BOOK)
    {
        return false;
    }
    let mut list = entries(item);
    if last {
        list.reverse();
    }
    let Some((key, level)) = list.into_iter().find(|(k, _)| !curse(k)) else {
        return false;
    };
    item.set_enchantments(&[(key.clone(), 0)], false);
    *book = ItemStack::new(&items::ENCHANTED_BOOK);
    book.upgrade_enchantment(key, level);
    true
}
use steel_registry::data_components::vanilla_components::{
    ENCHANTMENTS, ItemEnchantments, STORED_ENCHANTMENTS,
};
use steel_registry::enchantment::Enchantment;

// Never restore a stale item image over a changed stack. Only roll back the
// exact pair that the binding produced, and consume that receipt once.
pub(super) struct Binding {
    before: [ItemStack; 2],
    after: [ItemStack; 2],
}
impl Binding {
    fn matches(&self, main: &ItemStack, off: &ItemStack) -> bool {
        ItemStack::matches(&self.after[0], main) && ItemStack::matches(&self.after[1], off)
    }
}
fn socket(main: &mut ItemStack, off: &mut ItemStack) -> bool {
    if inscriptions::bound(main)
        || main.count() != 1
        || !main.is_damageable_item()
        || main.has(STORED_ENCHANTMENTS)
        || !off.is(&items::ENCHANTED_BOOK)
        || off.count() != 1
    {
        return false;
    }
    let Some(stored) = off.get(STORED_ENCHANTMENTS).cloned() else {
        return false;
    };
    if stored.is_empty() || entries(main).iter().any(|(key, _)| curse(key)) {
        return false;
    }
    let mut check = ItemStack::new(main.item());
    for (key, level) in stored.iter() {
        let Some(e) = REGISTRY.enchantments.by_key(key) else {
            return false;
        };
        if curse(key)
            || !e.can_enchant(main.item())
            || *level > e.max_level
            || !Enchantment::is_compatible_with_existing(e, &check)
        {
            return false;
        }
        check.upgrade_enchantment(key.clone(), *level);
    }
    main.set(STORED_ENCHANTMENTS, stored);
    *off = ItemStack::new(&items::BOOK);
    true
}
fn switch(main: &mut ItemStack) -> bool {
    if !main.is_damageable_item() || main.count() != 1 {
        return false;
    }
    let Some(next) = main.get(STORED_ENCHANTMENTS).cloned() else {
        return false;
    };
    let active = main
        .get(ENCHANTMENTS)
        .cloned()
        .unwrap_or_else(ItemEnchantments::empty);
    if active.iter().chain(next.iter()).any(|(k, _)| curse(k)) {
        return false;
    }
    main.set(ENCHANTMENTS, next);
    main.set(STORED_ENCHANTMENTS, active);
    true
}
fn replace_curse(main: &mut ItemStack) -> bool {
    let Some((key, _)) = entries(main).into_iter().find(|(k, _)| curse(k)) else {
        return false;
    };
    let mut result = main.clone();
    result.set_enchantments(&[(key, 0)], false);
    let choices = REGISTRY
        .enchantments
        .iter_tag(&EnchantmentTag::IN_ENCHANTING_TABLE)
        .filter(|e| {
            !curse(&e.key)
                && (main.is(&items::ENCHANTED_BOOK) || e.can_enchant(main.item()))
                && Enchantment::is_compatible_with_existing(e, &result)
        })
        .collect::<Vec<_>>();
    if choices.is_empty() {
        return false;
    }
    let selected = choices[rand::random_range(0..choices.len())];
    result.upgrade_enchantment(
        selected.key.clone(),
        rand::random_range(1..=selected.max_level),
    );
    *main = result;
    true
}
impl PowerBook {
    pub(crate) fn binding_used(&self, p: &Player) {
        self.bindings.lock().remove(&p.uuid());
    }
    pub(crate) fn swap_runes(&self, p: &Player, mining: bool) -> bool {
        if mining
            && !self
                .hot_swaps
                .lock()
                .get(&p.uuid())
                .is_some_and(|until| *until > p.server().current_tick())
        {
            return false;
        }
        let mut inv = p.inventory.lock();
        let main = inv.get_selected_item_mut();
        if !switch(main) {
            return false;
        }
        let names = describe(main);
        drop(inv);
        self.binding_used(p);
        self.hot_swaps.lock().remove(&p.uuid());
        p.broadcast_inventory_changes();
        report(
            p,
            &format!(
                "{} · {}",
                if mining { "Hot Swap" } else { "Runesmith" },
                if names.is_empty() { "plain" } else { &names }
            ),
        );
        true
    }
}

impl Cast {
    pub(super) fn books(&mut self, p: &Arc<Player>, w: &Arc<World>, book: &PowerBook, now: u64) {
        if self.age != 0 {
            return;
        }
        let pos = w
            .clip(
                self.origin,
                self.origin + self.aim * 8.,
                ClipBlockShape::Outline,
                ClipFluid::None,
            )
            .block_pos;
        let block = w.get_block_state(pos).get_block();
        match self.id {
            0 | 3 => {
                if block != &blocks::ENCHANTING_TABLE {
                    report(p, "Aim at an enchanting table with an enchantable item.");
                    return;
                }
                let mut inv = p.inventory.lock();
                let stack = inv.get_selected_item().clone();
                if !stack.is_enchantable() {
                    report(p, "Hold an enchantable item.");
                    return;
                }
                let row = usize::from(inv.get_selected_slot()) % 3;
                if self.id == 3 {
                    if !inv.get_offhand_item().is(&items::AMETHYST_SHARD) {
                        report(p, "Hold amethyst in the offhand to reroll.");
                        return;
                    }
                    inv.get_offhand_item_mut().shrink_one();
                }
                drop(inv);
                let seed = p.experience.lock().enchantment_seed();
                let shelves = EnchantmentKind::shelves_at(w, pos) + book.extra_shelves(p, w, pos);
                if self.id == 3 || p.is_crouching() {
                    book.pin(p, w, pos, &stack, row, seed, shelves, self.id == 3);
                }
                let offers = EnchantmentKind::preview_offers(
                    seed,
                    &stack,
                    shelves,
                    book.table_pin(p, w, pos, &stack),
                );
                for (index, offer) in offers.iter().enumerate() {
                    let names = offer
                        .iter()
                        .map(|v| display(&v.enchantment.key, v.level))
                        .collect::<Vec<_>>()
                        .join(", ");
                    if !names.is_empty() {
                        p.send_packet(message(&format!("journal Offer {} · {names}", index + 1)));
                    }
                }
            }
            27 => {
                let mut inv = p.inventory.lock();
                let stack = inv.get_selected_item();
                if !stack.is(&items::ENCHANTED_BOOK) {
                    report(p, "Hold an enchanted book");
                    return;
                }
                let list = entries(stack);
                let Some((key, level)) = (if p.is_crouching() {
                    list.last()
                } else {
                    list.first()
                }) else {
                    return;
                };
                let Some(ench) = REGISTRY.enchantments.by_key(key) else {
                    return;
                };
                let Some(slot) = (0..36).find(|&i| inv.get_item(i).is(&items::LAPIS_LAZULI)) else {
                    report(p, "Cipher · carry one lapis");
                    return;
                };
                inv.remove_item(slot, 1);
                drop(inv);
                let next = if *level >= ench.max_level {
                    "maximum".to_owned()
                } else {
                    format!("next level {}", level + 1)
                };
                report(p, &format!("Cipher · {} · {next}", display(key, *level)));
            }
            2 => {
                let inv = p.inventory.lock();
                let labels = entries(inv.get_selected_item())
                    .into_iter()
                    .filter(|(k, _)| curse(k))
                    .map(|(k, l)| display(&k, l))
                    .collect::<Vec<_>>();
                let text = labels.join(" · ");
                report(
                    p,
                    if text.is_empty() {
                        "No held curse · watch for red warnings in trade offers"
                    } else {
                        &text
                    },
                );
            }
            4 => {
                let mut inv = p.inventory.lock();
                let name = inv.get_offhand_item().get(CUSTOM_NAME).cloned();
                let stack = inv.get_selected_item_mut();
                let label = describe(stack);
                if label.is_empty() {
                    report(
                        p,
                        "Hold enchanted gear. A named item in your offhand supplies its name.",
                    );
                    return;
                }
                stack.set(
                    CUSTOM_NAME,
                    name.unwrap_or_else(|| TextComponent::from(label)),
                );
            }
            5 | 10 | 16 | 20 => self.library(p, w, book, pos),
            17 => {
                if !p
                    .inventory
                    .lock()
                    .get_selected_item()
                    .has(STORED_ENCHANTMENTS)
                {
                    report(p, "Use Runesmith on a tool first");
                    return;
                }
                book.hot_swaps.lock().insert(p.uuid(), now + 30 * SECOND);
                report(p, "Hot Swap · start mining within 30 seconds");
            }
            28 => {
                if block != &blocks::LECTERN {
                    report(p, "Errata · aim at a lectern");
                    return;
                }
                let mut inv = p.inventory.lock();
                let mut bindings = book.bindings.lock();
                if !bindings
                    .get(&p.uuid())
                    .is_some_and(|r| r.matches(inv.get_selected_item(), inv.get_offhand_item()))
                {
                    report(
                        p,
                        "Errata · hold the unchanged results of your last unused binding",
                    );
                    return;
                }
                if let Some(binding) = bindings.remove(&p.uuid()) {
                    let [main, off] = binding.before;
                    inv.set_selected_item(main);
                    inv.set_offhand_item(off);
                    drop(bindings);
                    drop(inv);
                    report(p, "Errata · binding reversed");
                }
            }
            12 => {
                let mut inv = p.inventory.lock();
                let name = seal(inv.get_selected_item_mut(), p.is_crouching());
                drop(inv);
                if let Some(name) = name {
                    report(
                        p,
                        &format!("Seal · {name} survives the next grindstone use"),
                    );
                } else {
                    report(p, "Seal · hold an item with a non-curse enchantment");
                }
            }
            23 => {
                let table = block == &blocks::ENCHANTING_TABLE
                    && p.is_within_block_interaction_range(pos)
                    && p.may_interact(w, pos);
                let mut inv = p.inventory.lock();
                let mut main = inv.get_selected_item().clone();
                let star = (0..36)
                    .chain([40])
                    .find(|&slot| inv.get_item(slot).is(&items::NETHER_STAR));
                match inscriptions::page(&mut main, p.uuid(), table, star.is_some()) {
                    Ok((msg, paid)) => {
                        if paid && let Some(slot) = star {
                            inv.remove_item(slot, 1);
                        }
                        inv.set_selected_item(main);
                        drop(inv);
                        book.binding_used(p);
                        report(p, &msg);
                    }
                    Err(msg) => {
                        drop(inv);
                        self.duration = 0;
                        report(p, msg);
                    }
                }
            }
            6 | 9 | 13..=15 => {
                if self.id == 6 && block != &blocks::LECTERN {
                    report(p, "Binding · aim at a lectern");
                    return;
                }
                let mut inv = p.inventory.lock();
                let mut main = inv.get_selected_item().clone();
                let mut off = inv.get_offhand_item().clone();
                let before = [main.clone(), off.clone()];
                match self.id {
                    6 => {
                        if !main.is(&items::ENCHANTED_BOOK) || !ItemStack::matches(&main, &off) {
                            report(p, "Hold two identical enchanted books, one in each hand.");
                            return;
                        }
                        let mut raised = false;
                        for (key, level) in entries(&main) {
                            if REGISTRY
                                .enchantments
                                .by_key(&key)
                                .is_some_and(|e| level < e.max_level)
                            {
                                main.upgrade_enchantment(key, level + 1);
                                raised = true;
                            }
                        }
                        if !raised {
                            report(p, "All enchantments are already at maximum level.");
                            return;
                        }
                        off.shrink_one();
                    }
                    9 => {
                        if !replace_curse(&mut main) {
                            report(
                                p,
                                "Hold a cursed item with space for a compatible enchantment",
                            );
                            return;
                        }
                    }
                    13 => {
                        if !extract(&mut main, &mut off, p.is_crouching()) {
                            report(p, "Hold enchanted gear and one blank book in the offhand.");
                            return;
                        }
                    }
                    14 => {
                        if !socket(&mut main, &mut off) {
                            report(p, "Hold unsocketed gear and a compatible enchanted book");
                            return;
                        }
                    }
                    15 => {
                        let lectern = block == &blocks::LECTERN
                            && p.is_within_block_interaction_range(pos)
                            && p.may_interact(w, pos);
                        if let Err(msg) =
                            inscriptions::margin(&mut main, &mut off, p.uuid(), lectern)
                        {
                            drop(inv);
                            report(p, msg);
                            self.duration = 0;
                            return;
                        }
                    }
                    _ => return,
                }
                book.bindings.lock().insert(
                    p.uuid(),
                    Binding {
                        before,
                        after: [main.clone(), off.clone()],
                    },
                );
                let names = describe(&main);
                inv.set_selected_item(main);
                inv.set_offhand_item(off);
                drop(inv);
                if self.id == 15 {
                    report(p, &format!("Marginalia · {names} · no XP spent"));
                } else if self.id == 14 {
                    report(p, "Runesmith · crouch and swap hands to switch");
                } else {
                    report(
                        p,
                        &format!(
                            "{} · {names}",
                            if self.id == 9 {
                                "Palimpsest"
                            } else {
                                "Binding"
                            }
                        ),
                    );
                }
            }
            7 => book.light_lamp(p, w, pos, now),
            11 => {
                let Some(receiver) = allies(w, p.position(), 6.)
                    .into_iter()
                    .find(|a| a.id() != p.id() && a.is_crouching())
                else {
                    report(p, "Ask the recipient to crouch within 6 blocks.");
                    return;
                };
                if p.experience.lock().level() == 0 {
                    report(p, "You need one level.");
                    return;
                }
                p.give_experience_levels(-1);
                receiver.give_experience_levels(1);
            }
            19 => book.inscribe(p, w, pos),
            22 => {
                let stack = p.inventory.lock().get_selected_item().clone();
                if stack.is_damageable_item() {
                    book.feedback.lock().insert(
                        p.id(),
                        (
                            now + self.duration,
                            entries(&stack).iter().map(|(_, lvl)| *lvl as i32 * 5).sum(),
                            stack.item,
                        ),
                    );
                }
            }
            _ => {}
        }
    }
}

impl PowerBook {
    pub(crate) fn release_xp(
        &self,
        player: &Player,
        item: steel_registry::items::ItemRef,
        now: u64,
    ) {
        let mut feedback = self.feedback.lock();
        if feedback
            .get(&player.id())
            .is_some_and(|&(until, _, kind)| kind == item && now < until)
            && let Some((_, xp, _)) = feedback.remove(&player.id())
        {
            drop(feedback);
            player.give_experience_points(xp);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use steel_registry::vanilla_enchantments as ench;
    #[test]
    fn seal_keeps_one_rune_and_curses_once_on_both_books_and_tools() {
        use crate::inventory::menu::kinds::GrindstoneKind;
        steel_registry::init_vanilla_registry();
        for item in [&items::ENCHANTED_BOOK, &items::DIAMOND_PICKAXE] {
            for last in [true, false] {
                let mut stack = ItemStack::new(item);
                stack.upgrade_enchantment(ench::EFFICIENCY.key.clone(), 4);
                stack.upgrade_enchantment(ench::UNBREAKING.key.clone(), 3);
                stack.upgrade_enchantment(ench::VANISHING_CURSE.key.clone(), 1);
                assert!(seal(&mut stack, last).is_some());
                let key = if last {
                    &ench::UNBREAKING.key
                } else {
                    &ench::EFFICIENCY.key
                };
                assert_eq!(sealed(&stack).as_ref(), Some(key));
                let once = GrindstoneKind::remove_non_curses_from(stack);
                assert_eq!(entries(&once).len(), 2);
                assert_eq!(
                    once.get_enchantments_for_crafting().unwrap().get_level(key),
                    if last { 3 } else { 4 }
                );
                assert!(sealed(&once).is_none());
                let twice = GrindstoneKind::remove_non_curses_from(once);
                assert_eq!(
                    entries(&twice),
                    vec![(ench::VANISHING_CURSE.key.clone(), 1)]
                );
            }
        }
    }
    #[test]
    fn bookbinder_moves_one_enchantment_without_copying_it() {
        steel_registry::init_vanilla_registry();
        let mut main = ItemStack::new(&items::DIAMOND_PICKAXE);
        main.upgrade_enchantment(ench::EFFICIENCY.key.clone(), 4);
        main.upgrade_enchantment(ench::UNBREAKING.key.clone(), 2);
        let mut off = ItemStack::with_count(&items::BOOK, 2);
        assert!(!extract(&mut main, &mut off, false));
        assert_eq!(entries(&main).len(), 2);
        off.shrink_one();
        assert!(extract(&mut main, &mut off, false));
        assert_eq!(entries(&main), vec![(ench::UNBREAKING.key.clone(), 2)]);
        assert_eq!(entries(&off), vec![(ench::EFFICIENCY.key.clone(), 4)]);
        assert!(!extract(&mut main, &mut off, true));
    }

    #[test]
    fn socket_round_trip_preserves_both_loadouts_and_rejects_overwriting() {
        steel_registry::init_vanilla_registry();
        let mut tool = ItemStack::new(&items::DIAMOND_PICKAXE);
        tool.upgrade_enchantment(ench::SILK_TOUCH.key.clone(), 1);
        let mut book = ItemStack::new(&items::ENCHANTED_BOOK);
        book.upgrade_enchantment(ench::FORTUNE.key.clone(), 3);
        let mut second = book.clone();
        assert!(socket(&mut tool, &mut book));
        assert!(book.is(&items::BOOK));
        assert!(!socket(&mut tool, &mut second));
        let initial = tool.clone();
        assert!(switch(&mut tool));
        assert_eq!(entries(&tool), vec![(ench::FORTUNE.key.clone(), 3)]);
        assert!(switch(&mut tool));
        assert!(ItemStack::matches(&tool, &initial));
    }
    #[test]
    fn errata_requires_both_unchanged_output_stacks() {
        steel_registry::init_vanilla_registry();
        let mut gear = ItemStack::new(&items::DIAMOND_PICKAXE);
        gear.upgrade_enchantment(ench::EFFICIENCY.key.clone(), 4);
        let mut off = ItemStack::new(&items::BOOK);
        let before = [gear.clone(), off.clone()];
        assert!(extract(&mut gear, &mut off, false));
        let receipt = Binding {
            before,
            after: [gear.clone(), off.clone()],
        };
        assert!(receipt.matches(&gear, &off));
        gear.upgrade_enchantment(ench::UNBREAKING.key.clone(), 1);
        assert!(!receipt.matches(&gear, &off));
        assert!(!receipt.matches(&receipt.after[0], &ItemStack::new(&items::BOOK)));
    }
    #[test]
    fn palimpsest_replaces_only_the_curse_with_a_valid_bonus() {
        steel_registry::init_vanilla_registry();
        let mut tool = ItemStack::new(&items::DIAMOND_PICKAXE);
        tool.upgrade_enchantment(ench::VANISHING_CURSE.key.clone(), 1);
        tool.upgrade_enchantment(ench::SILK_TOUCH.key.clone(), 1);
        assert!(replace_curse(&mut tool));
        assert_eq!(entries(&tool).len(), 2);
        assert_eq!(tool.get_enchantment_level(&ench::SILK_TOUCH.key), 1);
        assert_eq!(tool.get_enchantment_level(&ench::FORTUNE.key), 0);
        assert!(!replace_curse(&mut tool));
    }
}
