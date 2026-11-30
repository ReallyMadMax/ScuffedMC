//! Brewing stand block entity implementation.

use std::array::from_fn;
use std::mem;
use std::sync::{Arc, Weak};

use simdnbt::ToNbtTag as _;
use simdnbt::borrow::{BaseNbtCompound as BorrowedNbtCompound, NbtCompound as NbtCompoundView};
use simdnbt::owned::{NbtCompound, NbtList, NbtTag};
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::{BlockStateProperties, BoolProperty, Direction};
use steel_registry::data_components::vanilla_components::BREWING_FUEL;
use steel_registry::item_stack::ItemStack;
use steel_registry::items::ItemRef;
use steel_registry::recipe::{
    BrewingInput, BrewingRecipe, CachedRecipeCheck, PotionIngredient, vanilla_recipe_property_sets,
    vanilla_recipe_types,
};
use steel_registry::{REGISTRY, level_events, vanilla_block_entity_types, vanilla_items};
use steel_utils::locks::IntoShared;
use steel_utils::nbt::NbtValueInput as _;
use steel_utils::{
    BlockPos, BlockStateId, DowncastType, DowncastTypeKey, Identifier, locks::SyncMutex,
    translations, types::UpdateFlags,
};
use text_components::TextComponent;

use crate::block_entity::container_properties::ContainerProperties;
use crate::block_entity::{BlockEntity, BlockEntityBase, ImplicitComponentGetter};
use crate::inventory::container::{Container, load_all_items};
use crate::inventory::lock::{ContainerRef, SharedContainer};
use crate::loot::{LootContext, resolve_context_float, resolve_context_int};
use crate::nameable::Nameable;
use crate::player::Player;
use crate::world::World;

/// Slots of a brewing stand.
pub const BREWING_STAND_SLOTS: usize = 5;
/// Vanilla `BrewingStandBlockEntity.INGREDIENT_SLOT`.
pub const INGREDIENT_SLOT: usize = 3;
/// Vanilla `BrewingStandBlockEntity.FUEL_SLOT`.
pub const FUEL_SLOT: usize = 4;
/// Bottle slots `0..BOTTLE_SLOTS`.
pub const BOTTLE_SLOTS: usize = 3;

const SLOTS_FOR_UP: &[usize] = &[INGREDIENT_SLOT];
const SLOTS_FOR_DOWN: &[usize] = &[0, 1, 2, INGREDIENT_SLOT];
const SLOTS_FOR_SIDES: &[usize] = &[0, 1, 2, FUEL_SLOT];
/// Vanilla brews for 400 ticks at speed multiplier one.
const BASE_BREW_TICKS: f32 = 400.0;
const DEFAULT_SPEED_MULTIPLIER: f32 = 1.0;
/// Vanilla `getUses(..., 0)` fallback when the fuel's provider cannot be resolved.
const FALLBACK_FUEL_USES: i32 = 0;
/// Load defaults vanilla uses for missing totals.
const DEFAULT_TOTAL_BREW_TIME: i32 = 400;
const DEFAULT_TOTAL_FUEL: i32 = 20;

const HAS_BOTTLE: [&BoolProperty; BOTTLE_SLOTS] = [
    &BlockStateProperties::HAS_BOTTLE_0,
    &BlockStateProperties::HAS_BOTTLE_1,
    &BlockStateProperties::HAS_BOTTLE_2,
];

/// Independently lockable brewing stand inventory and progress data.
pub struct BrewingStandContainer {
    items: [ItemStack; BREWING_STAND_SLOTS],
    brew_time: i32,
    total_brew_time: i32,
    fuel: i32,
    total_fuel: i32,
    speed_multiplier: f32,
    /// Vanilla `ingredient`: the reagent item a running brew started with.
    ingredient: Option<ItemRef>,
    /// Vanilla `lastPotionCount`; `None` until the first tick publishes bottle states.
    last_potion_count: Option<[bool; BOTTLE_SLOTS]>,
    quick_check: CachedRecipeCheck<BrewingRecipe, BrewingInput>,
}

// SAFETY: This Steel-owned key uniquely identifies brewing stand inventory/progress storage.
unsafe impl DowncastType for BrewingStandContainer {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:container/brewing_stand");
}

/// World effects a tick computed under the container lock.
#[derive(Default)]
struct BrewingTickResult {
    changed: bool,
    brewed: bool,
    dropped: Vec<ItemStack>,
    bottles: Option<[bool; BOTTLE_SLOTS]>,
}

/// Fuel stats resolved outside the container lock.
struct FuelRefill {
    uses: i32,
    speed_multiplier: f32,
}

impl BrewingStandContainer {
    fn new() -> Self {
        Self {
            items: from_fn(|_| ItemStack::empty()),
            brew_time: 0,
            total_brew_time: 0,
            fuel: 0,
            total_fuel: 0,
            speed_multiplier: DEFAULT_SPEED_MULTIPLIER,
            ingredient: None,
            last_potion_count: None,
            quick_check: CachedRecipeCheck::new(&vanilla_recipe_types::BREWING),
        }
    }

    /// Client data slots: brew time, fuel, total brew time, total fuel.
    #[must_use]
    pub(crate) const fn data(&self) -> [i16; 4] {
        [
            self.brew_time as i16,
            self.fuel as i16,
            self.total_brew_time as i16,
            self.total_fuel as i16,
        ]
    }

    /// The fuel's providers when vanilla would refuel this tick.
    fn pending_fuel(&self) -> Option<(Identifier, Identifier)> {
        if self.fuel > 0 {
            return None;
        }
        self.items[FUEL_SLOT]
            .get(BREWING_FUEL)
            .map(|fuel| (fuel.uses.clone(), fuel.speed_multiplier.clone()))
    }

    /// Vanilla `isBrewable`.
    fn is_brewable(&mut self) -> bool {
        let ingredient = self.items[INGREDIENT_SLOT].clone();
        if ingredient.is_empty()
            || !REGISTRY
                .recipes
                .property_set(&vanilla_recipe_property_sets::BREWING_REAGENTS)
                .test(&ingredient)
        {
            return false;
        }
        for bottle in 0..BOTTLE_SLOTS {
            let stack = self.items[bottle].clone();
            if !stack.is_empty()
                && self
                    .quick_check
                    .find_match(
                        &REGISTRY.recipes,
                        &BrewingInput::new(stack, ingredient.clone()),
                    )
                    .is_some()
            {
                return true;
            }
        }
        false
    }

    /// Vanilla `doBrew`, returning the reagent remainder to drop.
    fn do_brew(&mut self) -> Option<ItemStack> {
        let ingredient = self.items[INGREDIENT_SLOT].clone();
        for bottle in 0..BOTTLE_SLOTS {
            let input = BrewingInput::new(self.items[bottle].clone(), ingredient.clone());
            if let Some(recipe) = self.quick_check.find_match(&REGISTRY.recipes, &input) {
                self.items[bottle] = recipe.data().assemble(&input);
            }
        }
        let (ingredient, dropped) = Self::consume_with_remainder(ingredient);
        self.items[INGREDIENT_SLOT] = ingredient;
        dropped
    }

    /// Shrinks `stack` by one; its crafting remainder replaces it when used up, else drops.
    fn consume_with_remainder(mut stack: ItemStack) -> (ItemStack, Option<ItemStack>) {
        let remainder = stack.item().get_crafting_remainder();
        stack.shrink(1);
        if remainder.is_empty() {
            (stack, None)
        } else if stack.is_empty() {
            (remainder, None)
        } else {
            (stack, Some(remainder))
        }
    }

    fn potion_bits(&self) -> [bool; BOTTLE_SLOTS] {
        from_fn(|bottle| !self.items[bottle].is_empty())
    }

    /// Vanilla `serverTick` after fuel providers were resolved.
    fn tick(&mut self, refill: Option<FuelRefill>) -> BrewingTickResult {
        let mut result = BrewingTickResult::default();

        if let Some(refill) = refill
            && self.fuel <= 0
            && self.items[FUEL_SLOT].has(BREWING_FUEL)
        {
            self.fuel = refill.uses;
            self.total_fuel = self.fuel;
            self.speed_multiplier = refill.speed_multiplier;
            let (fuel, dropped) = Self::consume_with_remainder(self.items[FUEL_SLOT].clone());
            self.items[FUEL_SLOT] = fuel;
            result.dropped.extend(dropped);
            result.changed = true;
        }

        let brewable = self.is_brewable();
        let ingredient = self.items[INGREDIENT_SLOT].clone();
        if self.brew_time > 0 {
            self.brew_time -= 1;
            if self.brew_time == 0 && brewable {
                result.dropped.extend(self.do_brew());
                result.brewed = true;
            } else if !brewable || self.ingredient.is_none_or(|item| !ingredient.is(item)) {
                self.brew_time = 0;
            }
            result.changed = true;
        } else if brewable && self.fuel > 0 {
            let speed = if self.speed_multiplier > 0.0 {
                self.speed_multiplier
            } else {
                DEFAULT_SPEED_MULTIPLIER
            };
            self.fuel -= 1;
            self.brew_time = (BASE_BREW_TICKS / speed).ceil() as i32;
            self.total_brew_time = self.brew_time;
            self.ingredient = Some(ingredient.item());
            result.changed = true;
        }

        let bits = self.potion_bits();
        if self.last_potion_count != Some(bits) {
            self.last_potion_count = Some(bits);
            result.bottles = Some(bits);
        }
        result
    }
}

impl Container for BrewingStandContainer {
    fn items(&self) -> &[ItemStack] {
        &self.items
    }

    fn items_mut(&mut self) -> &mut [ItemStack] {
        &mut self.items
    }

    fn set_changed(&mut self) {}

    /// Vanilla `BrewingStandBlockEntity.canPlaceItem`.
    fn can_place_item(&self, slot: usize, stack: &ItemStack) -> bool {
        match slot {
            FUEL_SLOT => stack.has(BREWING_FUEL),
            INGREDIENT_SLOT => REGISTRY
                .recipes
                .property_set(&vanilla_recipe_property_sets::BREWING_REAGENTS)
                .test(stack),
            _ => PotionIngredient::is_potion_input(stack) && self.items[slot].is_empty(),
        }
    }

    fn slots_for_face(&self, direction: Direction) -> Option<&'static [usize]> {
        Some(match direction {
            Direction::Up => SLOTS_FOR_UP,
            Direction::Down => SLOTS_FOR_DOWN,
            _ => SLOTS_FOR_SIDES,
        })
    }

    fn can_take_item_through_face(
        &self,
        slot: usize,
        stack: &ItemStack,
        _direction: Direction,
    ) -> bool {
        slot != INGREDIENT_SLOT || stack.is(&vanilla_items::GLASS_BOTTLE)
    }
}

/// Vanilla `BrewingStandBlockEntity`.
pub struct BrewingStandBlockEntity {
    base: Arc<BlockEntityBase>,
    container: Arc<SyncMutex<BrewingStandContainer>>,
    container_ref: ContainerRef,
    properties: ContainerProperties,
}

// SAFETY: This Steel-owned key uniquely identifies `BrewingStandBlockEntity`.
unsafe impl DowncastType for BrewingStandBlockEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:block_entity/brewing_stand");
}

impl BrewingStandBlockEntity {
    /// Creates an empty brewing stand.
    #[must_use]
    pub fn new(level: Weak<World>, pos: BlockPos, state: BlockStateId) -> Self {
        let base = Arc::new(BlockEntityBase::new(
            &vanilla_block_entity_types::BREWING_STAND,
            level,
            pos,
            state,
        ));
        let container = BrewingStandContainer::new().into_shared();
        let shared: SharedContainer = Arc::<SyncMutex<BrewingStandContainer>>::clone(&container);
        Self {
            container_ref: ContainerRef::owned_by_block_entity(shared, Arc::clone(&base)),
            base,
            container,
            properties: ContainerProperties::default(),
        }
    }

    /// Checks the container lock (vanilla `BaseContainerBlockEntity.canOpen`).
    pub(crate) fn can_open(&self, player: &Player) -> bool {
        self.properties.can_open(player)
    }

    /// Vanilla `getUses` / `getSpeedMultiplier` with `getLootContext`.
    fn resolve_fuel(&self, world: &World, uses: &Identifier, speed: &Identifier) -> FuelRefill {
        let pos = self.base.pos();
        let state = self.base.block_state();
        let resolved = world.with_loot_random(None, 0, |rng| {
            let mut ctx = LootContext::new(rng)
                .with_world(world)
                .with_block_state(state)
                .with_block_entity(self)
                .with_origin(pos.get_center());
            Ok(FuelRefill {
                uses: resolve_context_int(uses, &mut ctx, FALLBACK_FUEL_USES),
                speed_multiplier: resolve_context_float(speed, &mut ctx, DEFAULT_SPEED_MULTIPLIER),
            })
        });
        resolved.unwrap_or(FuelRefill {
            uses: FALLBACK_FUEL_USES,
            speed_multiplier: DEFAULT_SPEED_MULTIPLIER,
        })
    }

    fn server_tick(&self, world: &Arc<World>) {
        // Providers may read the block entity, so they resolve before the container is locked.
        let pending = self.container.lock().pending_fuel();
        let refill = pending.map(|(uses, speed)| self.resolve_fuel(world, &uses, &speed));
        let result = self.container.lock().tick(refill);

        let pos = self.base.pos();
        for item in result.dropped {
            world.drop_item_stack(pos, item);
        }
        if result.brewed {
            world.level_event(level_events::SOUND_BREWING_STAND_BREW, pos, 0, None);
        }
        if result.changed {
            self.base.set_changed();
        }
        if let Some(bottles) = result.bottles {
            let mut state = world.get_block_state(pos);
            if HAS_BOTTLE
                .iter()
                .all(|property| state.try_get_value(*property).is_some())
            {
                for (property, has_bottle) in HAS_BOTTLE.iter().zip(bottles) {
                    state = state.set_value(*property, has_bottle);
                }
                world.set_block(pos, state, UpdateFlags::UPDATE_CLIENTS);
            }
        }
    }
}

impl BlockEntity for BrewingStandBlockEntity {
    fn base(&self) -> &BlockEntityBase {
        &self.base
    }

    fn tick(&self, world: &Arc<World>) {
        self.server_tick(world);
    }

    fn pre_remove_side_effects(&self, pos: BlockPos, _state: BlockStateId) {
        let items = mem::replace(
            &mut self.container.lock().items,
            from_fn(|_| ItemStack::empty()),
        );
        let Some(world) = self.get_level() else {
            return;
        };
        for item in items {
            world.drop_item_stack(pos, item);
        }
    }

    fn load_additional(&self, nbt: &BorrowedNbtCompound<'_>) {
        self.properties.load(nbt);
        let nbt: NbtCompoundView<'_, '_> = nbt.into();
        let mut stand = self.container.lock();
        stand.items.fill(ItemStack::empty());
        load_all_items(nbt, &mut stand.items);
        stand.brew_time = nbt.int_value("BrewTime").unwrap_or(0);
        stand.total_brew_time = nbt
            .int_value("total_brew_time")
            .unwrap_or(DEFAULT_TOTAL_BREW_TIME);
        stand.ingredient = (stand.brew_time > 0).then(|| stand.items[INGREDIENT_SLOT].item());
        stand.fuel = nbt.int_value("Fuel").unwrap_or(0);
        stand.total_fuel = nbt.int_value("total_fuel").unwrap_or(DEFAULT_TOTAL_FUEL);
        stand.speed_multiplier = nbt
            .float_value("speed_multiplier")
            .unwrap_or(DEFAULT_SPEED_MULTIPLIER);
    }

    fn save_additional(&self, nbt: &mut NbtCompound) {
        self.properties.save(nbt);
        let stand = self.container.lock();
        nbt.insert("BrewTime", stand.brew_time);
        nbt.insert("total_brew_time", stand.total_brew_time);
        let mut items = Vec::new();
        for (slot, stack) in stand.items.iter().enumerate() {
            if !stack.is_empty()
                && let NbtTag::Compound(mut item) = stack.clone().to_nbt_tag()
            {
                item.insert("Slot", slot as i8);
                items.push(item);
            }
        }
        nbt.insert("Items", NbtList::Compound(items));
        nbt.insert("Fuel", stand.fuel);
        nbt.insert("total_fuel", stand.total_fuel);
        nbt.insert("speed_multiplier", stand.speed_multiplier);
    }

    fn apply_implicit_components(&self, components: &mut ImplicitComponentGetter<'_>) {
        self.properties.apply_components(components);
    }

    fn container_ref(&self) -> Option<ContainerRef> {
        Some(self.container_ref.clone())
    }

    fn as_nameable(&self) -> Option<&dyn Nameable> {
        Some(self)
    }
}

impl Nameable for BrewingStandBlockEntity {
    fn custom_name(&self) -> Option<TextComponent> {
        self.properties.custom_name()
    }

    fn name(&self) -> TextComponent {
        self.properties
            .custom_name()
            .unwrap_or_else(|| translations::CONTAINER_BREWING.msg().component())
    }
}
