//! Shared operations used by compiled item modifier functions.
use std::mem;

use steel_registry::recipe::{SingleItemRecipeInput, vanilla_recipe_types};
use steel_registry::{
    DyeColor, REGISTRY,
    data_components::vanilla_components::{
        ADDITIONAL_TRADE_COST, BLOCK_STATE, CUSTOM_NAME, DYED_COLOR, DyedItemColor,
        POTION_CONTENTS, PotionContents, SUSPICIOUS_STEW_EFFECTS, SuspiciousStewEffect,
        SuspiciousStewEffects,
    },
    enchantment::{Enchantment, EnchantmentRef},
    item_stack::ItemStack,
    mob_effect::MobEffectRef,
    potion::PotionRef,
    vanilla_items,
};
use steel_utils::{
    Identifier,
    random::{Random, RandomSource},
};

use crate::behavior::MOB_EFFECT_BEHAVIORS;
use crate::enchantment_helper::{enchant, enchant_item};
use crate::nameable::Nameable;

/// Vanilla `Enchantment.getMinLevel`, the same for every enchantment.
const MIN_ENCHANTMENT_LEVEL: i32 = 1;
/// Vanilla `EnchantRandomlyFunction.enchantItem`'s trade cost:
/// `2 + nextInt(5 + level * 10) + 3 * level`.
const ENCHANT_RANDOMLY_BASE_TRADE_COST: i32 = 2;
const ENCHANT_RANDOMLY_TRADE_COST_SPREAD: i32 = 5;
const ENCHANT_RANDOMLY_TRADE_COST_SPREAD_PER_LEVEL: i32 = 10;
const ENCHANT_RANDOMLY_TRADE_COST_PER_LEVEL: i32 = 3;
/// Vanilla `SetStewEffectFunction` scales non-instant durations from seconds to ticks.
const TICKS_PER_SECOND: i32 = 20;

/// The supported custom-name projection of a block entity's collected components.
pub(super) fn copy_block_entity_name(ctx: &super::LootContext<'_>, item: &mut ItemStack) {
    let Some(block_entity) = ctx.block_entity else {
        return;
    };
    // Entities without `Nameable`, such as copper golem statues, keep the name among
    // their collected components.
    let name = block_entity.as_nameable().map_or_else(
        || block_entity.collect_components().get(CUSTOM_NAME),
        Nameable::custom_name,
    );
    if let Some(name) = name {
        item.set(CUSTOM_NAME, name);
    }
}

/// Vanilla `CopyComponentsFunction` from the `block_entity` source: applies the block
/// entity's collected components that pass the include/exclude filter.
///
/// `minecraft:custom_name` is copied separately through [`copy_block_entity_name`].
pub(super) fn copy_block_entity_components(
    ctx: &super::LootContext<'_>,
    item: &mut ItemStack,
    include: Option<&[Identifier]>,
    exclude: &[Identifier],
) {
    let Some(block_entity) = ctx.block_entity else {
        return;
    };
    let components = block_entity.collect_components();
    for (key, data) in components.iter() {
        if include.is_some_and(|include| !include.contains(key))
            || exclude.contains(key)
            || key == CUSTOM_NAME.key()
        {
            continue;
        }
        if !item.set_raw(key.clone(), data.clone()) {
            log::warn!("copy_components skipped invalid block entity component {key}");
        }
    }
}

/// Vanilla `CopyBlockState`: copies the context block state's `properties` into the
/// item's `block_state` component, keeping what it already holds.
pub(super) fn copy_block_state(
    ctx: &super::LootContext<'_>,
    item: &mut ItemStack,
    properties: &[&str],
) {
    let Some(state) = ctx.block_state else {
        return;
    };
    let mut item_state = item.get(BLOCK_STATE).cloned().unwrap_or_default();
    for property in properties {
        if let Some(value) = REGISTRY.blocks.get_property_str(state, property) {
            item_state = item_state.with(property, value);
        }
    }
    item.set(BLOCK_STATE, item_state);
}

pub(super) fn set_enchantment(item: &mut ItemStack, key: Identifier, level: i32, add: bool) {
    let Some(enchantments) = item.get_enchantments_for_crafting() else {
        return;
    };
    let base = if add {
        enchantments.get_level(&key) as i32
    } else {
        0
    };
    item.set_enchantments(
        &[(
            key,
            base.wrapping_add(level)
                .clamp(0, Enchantment::MAX_LEVEL as i32) as u32,
        )],
        false,
    );
}

/// Vanilla `EnchantRandomlyFunction.run`: one random enchantment from `options` at a
/// random level, turning books into enchanted books.
pub(super) fn enchant_randomly(
    item: &mut ItemStack,
    random: &mut RandomSource,
    options: impl Iterator<Item = EnchantmentRef>,
    only_compatible: bool,
    include_additional_cost: bool,
) {
    let target_is_book = item.is(&vanilla_items::BOOK);
    let should_check_compatibility = !target_is_book && only_compatible;
    let compatible: Vec<EnchantmentRef> = options
        .filter(|candidate| !should_check_compatibility || candidate.can_enchant(item.item))
        .collect();
    if compatible.is_empty() {
        log::warn!(
            "Couldn't find a compatible enchantment for {}",
            item.item.key
        );
        return;
    }
    // Vanilla `Util.getRandomSafe`.
    let enchantment = compatible[random.next_i32_bounded(compatible.len() as i32) as usize];
    // Vanilla `Mth.nextInt(random, minLevel, maxLevel)`; every enchantment's minimum is 1.
    let max_level = enchantment.max_level as i32;
    let level = if MIN_ENCHANTMENT_LEVEL >= max_level {
        MIN_ENCHANTMENT_LEVEL
    } else {
        random.next_i32_bounded(max_level - MIN_ENCHANTMENT_LEVEL + 1) + MIN_ENCHANTMENT_LEVEL
    };
    if target_is_book {
        *item = ItemStack::new(&vanilla_items::ENCHANTED_BOOK);
    }
    enchant(item, enchantment, level as u32);
    if include_additional_cost {
        let cost = ENCHANT_RANDOMLY_BASE_TRADE_COST
            + random.next_i32_bounded(
                ENCHANT_RANDOMLY_TRADE_COST_SPREAD
                    + level * ENCHANT_RANDOMLY_TRADE_COST_SPREAD_PER_LEVEL,
            )
            + ENCHANT_RANDOMLY_TRADE_COST_PER_LEVEL * level;
        item.set(ADDITIONAL_TRADE_COST, cost);
    }
}

/// Vanilla `EnchantWithLevelsFunction.run`.
pub(super) fn enchant_with_levels(
    item: &mut ItemStack,
    random: &mut RandomSource,
    enchantment_cost: i32,
    options: impl Iterator<Item = EnchantmentRef>,
    include_additional_cost: bool,
) {
    *item = enchant_item(random, mem::take(item), enchantment_cost, options);
    if include_additional_cost && !item.is_empty() && enchantment_cost > 0 {
        item.set(ADDITIONAL_TRADE_COST, enchantment_cost);
    }
}

/// Vanilla `SetRandomDyesFunction.run`: blends `rolls` uniformly picked dyes into the
/// item's color, leaving a single item.
pub(super) fn set_random_dyes(item: &mut ItemStack, random: &mut RandomSource, rolls: i32) {
    if rolls <= 0 {
        return;
    }
    let dyes = (0..rolls)
        .map(|_| DyeColor::VALUES[random.next_i32_bounded(DyeColor::VALUES.len() as i32) as usize])
        .collect::<Vec<_>>();
    let color = DyedItemColor::apply_dyes(item.get(DYED_COLOR).copied(), &dyes);
    *item = item.copy_with_count(1);
    item.set(DYED_COLOR, color);
}

/// Vanilla `SetRandomPotionFunction.run`: one potion from `options`, if any.
pub(super) fn set_random_potion(
    item: &mut ItemStack,
    random: &mut RandomSource,
    options: &[PotionRef],
) {
    if options.is_empty() {
        return;
    }
    let potion = options[random.next_i32_bounded(options.len() as i32) as usize];
    set_potion(item, potion);
}

/// Vanilla `SetStewEffectFunction.run` after picking: adds the effect for `duration`,
/// given in seconds unless the effect is instantaneous.
pub(super) fn add_stew_effect(item: &mut ItemStack, effect: MobEffectRef, duration: i32) {
    let instantaneous = MOB_EFFECT_BEHAVIORS
        .get_behavior(effect)
        .as_instantaneous()
        .is_some();
    let duration = if instantaneous {
        duration
    } else {
        duration.wrapping_mul(TICKS_PER_SECOND)
    };
    let mut effects = item
        .get(SUSPICIOUS_STEW_EFFECTS)
        .map_or_else(Vec::new, |effects| effects.effects().to_vec());
    effects.push(SuspiciousStewEffect::new(effect, duration));
    item.set(SUSPICIOUS_STEW_EFFECTS, SuspiciousStewEffects::new(effects));
}

pub(super) fn set_potion(item: &mut ItemStack, potion: PotionRef) {
    let contents = item.get_or_default(POTION_CONTENTS, PotionContents::empty());
    item.set(POTION_CONTENTS, contents.with_potion(potion));
}

/// Sets a damageable item's remaining durability to the `damage` fraction,
/// added to its current fraction when `add` is set.
pub(super) fn set_damage(item: &mut ItemStack, damage: f32, add: bool) {
    // Vanilla evaluates this provider with `getFloat`, which maps non-finite results to zero.
    let damage = if damage.is_finite() { damage } else { 0.0 };
    let max_damage = item.get_max_damage();
    let base = if add {
        1.0 - item.get_damage_value() as f32 / max_damage as f32
    } else {
        0.0
    };
    let pct = 1.0 - steel_math::clamp_f32(damage + base, 0.0, 1.0);
    item.set_damage_value((pct * max_damage as f32).floor() as i32);
}

pub(super) fn smelt(item: &mut ItemStack, use_input_count: bool) {
    if item.is_empty() {
        return;
    }
    let input = SingleItemRecipeInput::new(item.copy_with_count(item.count()));
    let Some(recipe) = REGISTRY
        .recipes
        .find_match(&vanilla_recipe_types::SMELTING, &input)
    else {
        log::warn!(
            "Couldn't smelt {} because there is no smelting recipe",
            item.item.key
        );
        return;
    };
    let mut result = recipe.data().result.create();
    if result.is_empty() {
        return;
    }
    let count = if use_input_count { item.count() } else { 1 };
    result.set_count(
        count
            .wrapping_mul(result.count())
            .min(result.max_stack_size()),
    );
    *item = result;
}

pub(super) fn uniform_bonus(
    item: &mut ItemStack,
    random: &mut RandomSource,
    level: i32,
    multiplier: i32,
) {
    let bonus = random.next_i32_bounded(multiplier * level + 1);
    item.set_count(item.count().wrapping_add(bonus));
}
