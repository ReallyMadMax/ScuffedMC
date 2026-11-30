//! The food tables of vanilla `handleEating` overrides.

use steel_registry::item_stack::ItemStack;
use steel_registry::vanilla_items;

/// What one item does for a horse when eaten.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HorseFood {
    /// Health restored.
    pub heal: f32,
    /// Seconds a baby grows up by.
    pub age_up: i32,
    /// Temper gained.
    pub temper: i32,
    /// Whether a tamed adult falls in love from it.
    pub breeds: bool,
}

impl HorseFood {
    /// Food that does nothing.
    pub const NOTHING: Self = Self::new(0.0, 0, 0, false);
    /// Vanilla horse food: wheat.
    const HORSE_WHEAT: Self = Self::new(2.0, 20, 3, false);
    /// Vanilla horse food: sugar.
    const HORSE_SUGAR: Self = Self::new(1.0, 30, 3, false);
    /// Vanilla horse food: a hay block.
    const HORSE_HAY_BLOCK: Self = Self::new(20.0, 180, 0, false);
    /// Vanilla horse food: an apple.
    const HORSE_APPLE: Self = Self::new(3.0, 60, 3, false);
    /// Vanilla horse food: a red mushroom.
    const HORSE_RED_MUSHROOM: Self = Self::new(3.0, 0, 3, false);
    /// Vanilla horse food: a carrot.
    const HORSE_CARROT: Self = Self::new(3.0, 60, 3, false);
    /// Vanilla horse food: a golden carrot, which breeds.
    const HORSE_GOLDEN_CARROT: Self = Self::new(4.0, 60, 5, true);
    /// Vanilla horse food: a golden or enchanted golden apple, which breeds.
    const HORSE_GOLDEN_APPLE: Self = Self::new(10.0, 240, 10, true);
    /// Vanilla llama food: wheat.
    const LLAMA_WHEAT: Self = Self::new(2.0, 10, 3, false);
    /// Vanilla llama food: a hay block, which breeds.
    const LLAMA_HAY_BLOCK: Self = Self::new(10.0, 90, 6, true);

    const fn new(heal: f32, age_up: i32, temper: i32, breeds: bool) -> Self {
        Self {
            heal,
            age_up,
            temper,
            breeds,
        }
    }

    /// The `AbstractHorse.handleEating` value of `item_stack`.
    #[must_use]
    pub fn of_horse(item_stack: &ItemStack) -> Self {
        if item_stack.is(&vanilla_items::WHEAT) {
            Self::HORSE_WHEAT
        } else if item_stack.is(&vanilla_items::SUGAR) {
            Self::HORSE_SUGAR
        } else if item_stack.is(&vanilla_items::HAY_BLOCK) {
            Self::HORSE_HAY_BLOCK
        } else if item_stack.is(&vanilla_items::APPLE) {
            Self::HORSE_APPLE
        } else if item_stack.is(&vanilla_items::RED_MUSHROOM) {
            Self::HORSE_RED_MUSHROOM
        } else if item_stack.is(&vanilla_items::CARROT) {
            Self::HORSE_CARROT
        } else if item_stack.is(&vanilla_items::GOLDEN_CARROT) {
            Self::HORSE_GOLDEN_CARROT
        } else if item_stack.is(&vanilla_items::GOLDEN_APPLE)
            || item_stack.is(&vanilla_items::ENCHANTED_GOLDEN_APPLE)
        {
            Self::HORSE_GOLDEN_APPLE
        } else {
            Self::NOTHING
        }
    }

    /// The `Llama.handleEating` value of `item_stack`.
    #[must_use]
    pub fn of_llama(item_stack: &ItemStack) -> Self {
        if item_stack.is(&vanilla_items::WHEAT) {
            Self::LLAMA_WHEAT
        } else if item_stack.is(&vanilla_items::HAY_BLOCK) {
            Self::LLAMA_HAY_BLOCK
        } else {
            Self::NOTHING
        }
    }
}
