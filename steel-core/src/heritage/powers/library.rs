//! Books travel as item components. A linked shelf is only queried while loaded.
use super::{
    Arc, Cast, Entity, Player, PowerBook, World, WorldAabb,
    books::{describe, entries},
    message,
    shared::report,
};
use crate::{
    block_entity::entities::{CHISELED_BOOKSHELF_SLOTS, ChiseledBookShelfBlockEntity},
    entity::{RemovalReason, entities::ItemEntity},
    inventory::container::Container,
};
use steel_registry::{
    ItemStackTemplate,
    data_components::{
        components::ItemContainerContents,
        vanilla_components::{CONTAINER, CUSTOM_NAME},
    },
    item_stack::ItemStack,
    vanilla_items as items,
};
use steel_utils::{BlockPos, Downcast};
use text_components::TextComponent;

const CAPACITY: usize = 9;
fn contents(book: &ItemStack) -> Option<Vec<Option<ItemStackTemplate>>> {
    if book.count() != 1 || !book.is(&items::BOOK) {
        return None;
    }
    let stored = book.get_or_default(CONTAINER, ItemContainerContents::empty());
    let list = stored.items();
    if list.len() > CAPACITY
        || list.iter().any(|slot| {
            slot.as_ref()
                .is_none_or(|s| s.item() != &*items::ENCHANTED_BOOK)
        })
    {
        return None;
    }
    Some(list.to_vec())
}
fn pack(book: &mut ItemStack, list: Vec<Option<ItemStackTemplate>>) -> bool {
    if list.len() > CAPACITY {
        return false;
    }
    if list.is_empty() {
        book.remove(CONTAINER);
        book.remove(CUSTOM_NAME);
    } else {
        let size = list.len();
        let Ok(stored) = ItemContainerContents::new(list) else {
            return false;
        };
        book.set(CONTAINER, stored);
        book.set(
            CUSTOM_NAME,
            TextComponent::from(format!("Folio · {size}/{CAPACITY}")),
        );
    }
    true
}
fn folio(p: &Player) {
    let mut inv = p.inventory.lock();
    let mut book = inv.get_selected_item().clone();
    let Some(mut list) = contents(&book) else {
        report(p, "Hold a single plain book or a Folio");
        return;
    };
    if p.is_crouching() {
        if !inv.get_offhand_item().is_empty() {
            report(p, "Empty your offhand to withdraw a book");
            return;
        }
        let Some(Some(template)) = list.pop() else {
            report(p, "Folio · empty");
            return;
        };
        let item = template.create();
        if item.is_empty() || !pack(&mut book, list) {
            return;
        }
        inv.set_offhand_item(item);
        inv.set_selected_item(book);
        drop(inv);
        report(p, "Folio · last book moved to offhand");
        return;
    }
    let mut slots = Vec::new();
    for i in 0..36 {
        if list.len() == CAPACITY {
            break;
        }
        let item = inv.get_item(i);
        if !item.is(&items::ENCHANTED_BOOK) || item.count() != 1 || item.has(CONTAINER) {
            continue;
        }
        if let Ok(template) = ItemStackTemplate::from_stack(item) {
            slots.push(i);
            list.push(Some(template));
        }
    }
    let size = list.len();
    if !slots.is_empty() && pack(&mut book, list) {
        for i in slots {
            inv.remove_item(i, 1);
        }
        inv.set_selected_item(book);
    }
    drop(inv);
    report(p, &format!("Folio · {size}/9 books · crouch to withdraw"));
}
impl Cast {
    pub(super) fn library(&self, p: &Player, w: &Arc<World>, book: &PowerBook, pos: BlockPos) {
        if self.id == 10 {
            folio(p);
            return;
        }
        let held = p.inventory.lock().get_selected_item().clone();
        let query = entries(&held);
        if self.id == 20 {
            if !held.is(&items::BOOK)
                && !held.is(&items::ENCHANTED_BOOK)
                && !held.is(&items::WRITTEN_BOOK)
            {
                report(p, "Illumination · hold a book");
                return;
            }
            if let Some(list) = contents(&held).filter(|s| !s.is_empty()) {
                for (i, item) in list.iter().flatten().enumerate() {
                    p.send_packet(message(&format!(
                        "journal Folio {} · {}",
                        i + 1,
                        describe(&item.create())
                    )));
                }
                return;
            }
        }
        let at = if self.id == 20 {
            let Some((level, at)) = book.libraries.lock().get(&p.uuid()).cloned() else {
                report(p, "Use Index on a chiseled bookshelf first");
                return;
            };
            if !level.upgrade().is_some_and(|v| Arc::ptr_eq(&v, w)) || !w.is_loaded(at) {
                report(p, "Library is outside the loaded world");
                return;
            }
            at
        } else {
            pos
        };
        let Some(block) = w.get_block_entity(at) else {
            report(p, "Aim at a chiseled bookshelf");
            return;
        };
        let Some(shelf) = block.downcast_ref::<ChiseledBookShelfBlockEntity>() else {
            report(p, "Aim at a chiseled bookshelf");
            return;
        };
        if self.id == 16 {
            if !p.get_abilities().may_build
                || !p.may_interact(w, at)
                || p.block_action_restricted(w, at)
            {
                return;
            }
            let Some(slot) = (0..CHISELED_BOOKSHELF_SLOTS)
                .find(|&i| shelf.item(i).is_none_or(|item| item.is_empty()))
            else {
                report(p, "Bookshelf full");
                return;
            };
            for e in w.get_entities_in_aabb_matching(
                &WorldAabb::of_size(at.get_center(), 32., 32., 32.),
                |e| e.downcast_ref::<ItemEntity>().is_some(),
            ) {
                if let Some(drop) = e.as_ref().downcast_ref::<ItemEntity>()
                    && !drop.is_removed()
                    && drop.get_owner().is_none_or(|id| id == p.uuid())
                {
                    let stack = drop.get_item();
                    if stack.is(&items::ENCHANTED_BOOK)
                        && stack.count() == 1
                        && shelf.insert_book(slot, stack.clone())
                    {
                        drop.set_removed(RemovalReason::Discarded);
                        report(p, "Ex Libris · book returned to shelf");
                        return;
                    }
                }
            }
            report(p, "No loose enchanted book within reach");
            return;
        }
        if self.id == 5 {
            book.libraries
                .lock()
                .insert(p.uuid(), (Arc::downgrade(w), at));
        }
        let mut count = 0;
        for y in -2..=2 {
            for z in -3..=3 {
                for x in -3..=3 {
                    let next = at.offset(x, y, z);
                    if !w.is_loaded(next) {
                        continue;
                    }
                    let Some(block) = w.get_block_entity(next) else {
                        continue;
                    };
                    let Some(shelf) = block.downcast_ref::<ChiseledBookShelfBlockEntity>() else {
                        continue;
                    };
                    for i in 0..CHISELED_BOOKSHELF_SLOTS {
                        let Some(item) = shelf.item(i) else {
                            continue;
                        };
                        if !item.is(&items::ENCHANTED_BOOK) {
                            continue;
                        }
                        if self.id == 5
                            && !query.is_empty()
                            && !entries(&item)
                                .iter()
                                .any(|(k, _)| query.iter().any(|(q, _)| q == k))
                        {
                            continue;
                        }
                        p.send_packet(message(&format!(
                            "journal Shelf {} {} {} · {} · {}",
                            next.x(),
                            next.y(),
                            next.z(),
                            i + 1,
                            describe(&item)
                        )));
                        count += 1;
                        if count == 16 {
                            return;
                        }
                    }
                }
            }
        }
        report(p, &format!("Library · {count} matching books"));
    }
}

#[test]
fn folio_round_trips_nine_enchanted_books_without_overflow() {
    steel_registry::init_vanilla_registry();
    let mut cover = ItemStack::new(&items::BOOK);
    let mut stored = ItemStack::new(&items::ENCHANTED_BOOK);
    stored.upgrade_enchantment(steel_registry::vanilla_enchantments::FORTUNE.key.clone(), 2);
    let template = ItemStackTemplate::from_stack(&stored).unwrap();
    assert!(pack(&mut cover, vec![Some(template.clone()); 9]));
    assert!(!pack(&mut cover, vec![Some(template); 10]));
    let copy = ItemStackTemplate::from_stack(&cover).unwrap().create();
    let list = contents(&copy).unwrap();
    assert_eq!(list.len(), 9);
    for template in list.iter().flatten() {
        assert!(ItemStack::matches(&template.create(), &stored));
    }
    assert!(pack(&mut cover, vec![]));
    assert!(!cover.has(CONTAINER));
}
