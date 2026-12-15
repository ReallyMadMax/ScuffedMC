//! A bound wand owns its ingredients. Transfer ownership to the table's real
//! input slots in one change, leaving the output as an ordinary recipe preview.
use super::{ItemStack, Rune, Spell, i};
use steel_registry::{
    ItemStackTemplate,
    data_components::{components::ItemContainerContents, vanilla_components::CONTAINER},
};

const CENTER: usize = 4;
const SLOTS: usize = 9;

pub(super) fn bind(grid: &[ItemStack], mut wand: ItemStack) -> Option<ItemStack> {
    let mut slots = Vec::with_capacity(SLOTS);
    for input in grid {
        if input.has(CONTAINER) {
            return None;
        }
        slots.push(if input.is_empty() {
            None
        } else {
            Some(ItemStackTemplate::from_stack(&input.copy_with_count(1)).ok()?)
        });
    }
    while slots.last().is_some_and(Option::is_none) {
        slots.pop();
    }
    wand.set(CONTAINER, ItemContainerContents::new(slots).ok()?);
    Some(wand)
}

pub(crate) fn unpack(grid: &[ItemStack]) -> Option<[ItemStack; SLOTS]> {
    if grid.len() != SLOTS
        || grid
            .iter()
            .enumerate()
            .any(|(index, stack)| index != CENTER && !stack.is_empty())
    {
        return None;
    }
    let wand = &grid[CENTER];
    if wand.count() != 1 {
        return None;
    }
    let spell = Spell::read(wand)?;
    let contents = wand.get(CONTAINER)?;
    let slots = contents.items();
    if slots.len() > SLOTS
        || slots
            .iter()
            .flatten()
            .any(|s| s.count() != 1 || s.get(CONTAINER).is_some())
    {
        return None;
    }
    let items = std::array::from_fn(|index| {
        slots
            .get(index)
            .and_then(Option::as_ref)
            .map_or_else(ItemStack::empty, ItemStackTemplate::create)
    });
    // Validate category, order, ranks and capacity before changing a single input.
    let (mut resolved, _) = super::resolve(&items)?;
    if resolved != spell {
        // Before the ingredient reassignment, raw pearls and totems bound other
        // effects. Check that entire recipe, leaving the stored stacks intact.
        let modifiers = items[CENTER + 1..].iter().filter(|s| !s.is_empty());
        for (rune, stack) in resolved.runes.iter_mut().zip(modifiers) {
            if stack.is(&i::ENDER_PEARL) {
                *rune = Rune::Homing;
            } else if stack.is(&i::TOTEM_OF_UNDYING) {
                *rune = Rune::Totem;
            }
        }
    }
    (resolved == spell).then_some(items)
}
