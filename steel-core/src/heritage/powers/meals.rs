//! Camp cooking uses vanilla recipe results and ordinary consumable components.
use super::{
    Arc, Cast, Entity, LivingEntity, Player, PowerBook, Survival, Weak, World, allies,
    campcraft::cue,
    effect,
    field::give,
    shared::{accessible_chest, report},
};
use crate::{
    block_entity::{BlockEntity, entities::ChestBlockEntity},
    inventory::{container::Container, lock::ContainerLockGuard},
};
use steel_registry::{
    REGISTRY,
    blocks::block_state_ext::BlockStateExt,
    data_components::{
        components::{Consumable, FoodProperties},
        vanilla_components::{CONSUMABLE, CUSTOM_NAME, FOOD, USE_REMAINDER},
    },
    item_stack::ItemStack,
    recipe::{SingleItemRecipeInput, vanilla_recipe_types},
    vanilla_blocks as b, vanilla_items as items,
};
use steel_utils::{BlockPos, Downcast as _};
use text_components::TextComponent;

pub(super) struct Warmth {
    player: Weak<Player>,
    world: Weak<World>,
    started: i64,
}
fn time(w: &World) -> Option<i64> {
    w.clock_total_ticks(&steel_registry::vanilla_world_clocks::OVERWORLD)
}
pub(super) fn dawn(start: i64, now: i64) -> bool {
    now.div_euclid(24000) != start.div_euclid(24000)
        || now.rem_euclid(24000) < 1000 && start.rem_euclid(24000) >= 12000
}

pub(super) struct Pantry {
    world: Weak<World>,
    chest: Weak<dyn BlockEntity>,
}

fn mix(stacks: &[ItemStack]) -> Option<ItemStack> {
    if stacks.len() != 3 {
        return None;
    }
    let mut nutrition = 0i32;
    let mut saturation = 0.;
    let mut effects = Vec::new();
    for s in stacks {
        let food = s.get(FOOD)?;
        nutrition = nutrition.saturating_add(food.nutrition());
        saturation += food.saturation();
        effects.extend_from_slice(s.get(CONSUMABLE)?.on_consume_effects());
    }
    if effects.len() > 32 {
        return None;
    }
    let mut meal = ItemStack::new(&items::DRIED_KELP);
    let base = meal.get(CONSUMABLE)?;
    let edible =
        Consumable::new(1.2, base.animation(), base.sound().clone(), true, effects).ok()?;
    meal.set(CONSUMABLE, edible);
    meal.set(
        FOOD,
        FoodProperties::new(nutrition.min(20), saturation.min(20.), true).ok()?,
    );
    meal.set(CUSTOM_NAME, TextComponent::from("Trail Mix"));
    Some(meal)
}
fn ingredients(p: &Player) -> Option<(ItemStack, Vec<ItemStack>)> {
    let mut inv = p.inventory.lock();
    let mut slots = Vec::new();
    let mut stacks = Vec::new();
    for i in 0..36 {
        let stack = inv.get_item(i);
        if stack.is_empty() || !stack.has(FOOD) || !stack.has(CONSUMABLE) {
            continue;
        }
        for _ in 0..stack.count().min(3 - stacks.len() as i32) {
            slots.push(i);
            stacks.push(stack.copy_with_count(1));
        }
        if stacks.len() == 3 {
            break;
        }
    }
    let meal = mix(&stacks)?;
    let mut returns = Vec::new();
    for slot in slots {
        let removed = inv.remove_item(slot, 1);
        if let Some(remainder) = removed.get(USE_REMAINDER) {
            returns.push(remainder.convert_into().create());
        }
    }
    Some((meal, returns))
}
pub(super) fn cook(p: &Player) -> Option<ItemStack> {
    let mut inv = p.inventory.lock();
    let held = inv.get_selected_item();
    if held.count() < 4 {
        return None;
    }
    let input = SingleItemRecipeInput::new(held.copy_with_count(1));
    let recipe = REGISTRY
        .recipes
        .find_match(&vanilla_recipe_types::CAMPFIRE_COOKING, &input)?;
    let food = recipe.data().result.create();
    if !food.has(FOOD) {
        return None;
    }
    inv.with_selected_item_mut(|s| s.shrink(4));
    Some(food.copy_with_count(4))
}
impl PowerBook {
    fn pantry(
        &self,
        p: &Player,
        w: &Arc<World>,
        pos: BlockPos,
    ) -> Result<Option<ItemStack>, &'static str> {
        if p.is_within_block_interaction_range(pos) && accessible_chest(p, w, pos) {
            let Some((level, home)) = self.camp_at(p, 0) else {
                return Err("Pantry · mark your camp first");
            };
            if !level.ptr_eq(&Arc::downgrade(w)) || pos.get_center().distance_squared(home) > 64. {
                return Err("Pantry · link a chest within eight blocks of camp");
            }
            let chest = w.get_block_entity(pos).ok_or("Pantry · missing chest")?;
            self.pantries.lock().insert(
                p.uuid(),
                Pantry {
                    world: level,
                    chest: Arc::downgrade(&chest),
                },
            );
            return Ok(None);
        }
        let chest = {
            let links = self.pantries.lock();
            let link = links
                .get(&p.uuid())
                .ok_or("Pantry · cast at a chest beside your camp to link it")?;
            if !link.world.ptr_eq(&Arc::downgrade(w)) {
                return Err("Pantry · return to your camp dimension");
            }
            link.chest
                .upgrade()
                .ok_or("Pantry · chest unloaded or replaced")?
        };
        let at = chest.get_block_pos();
        if !w.is_loaded(at)
            || !p.may_interact(w, at)
            || !w
                .get_block_entity(at)
                .is_some_and(|be| Arc::ptr_eq(&be, &chest))
            || !chest
                .downcast_ref::<ChestBlockEntity>()
                .is_some_and(|be| be.can_open(p))
            || chest
                .as_randomizable_container()
                .is_some_and(|c| c.loot_table().is_some())
        {
            return Err("Pantry · chest unavailable");
        }
        let src = chest.container_ref().ok_or("Pantry · chest unavailable")?;
        let mut guard = ContainerLockGuard::lock_all(&[&src]).map_err(|_| "Pantry · chest busy")?;
        let id = src.container_id();
        let contents = guard.get(id).ok_or("Pantry · chest unavailable")?;
        let i = (0..contents.get_container_size())
            .find(|&i| {
                let s = contents.get_item(i);
                !s.is_empty() && s.has(FOOD) && s.has(CONSUMABLE)
            })
            .ok_or("Pantry · out of food")?;
        guard
            .remove_item(id, i, 1)
            .map(Some)
            .ok_or("Pantry · chest busy")
    }
    pub(super) fn expire_meals(&self) {
        let mut expired = Vec::new();
        self.hearth_buffs.lock().retain(|_, warmth| {
            let Some(p) = warmth.player.upgrade() else {
                return false;
            };
            if warmth
                .world
                .upgrade()
                .and_then(|w| time(&w))
                .is_none_or(|now| dawn(warmth.started, now))
            {
                expired.push(p);
                return false;
            }
            true
        });
        for p in expired {
            if p.mob_effect(effect::ABSORPTION)
                .is_some_and(|e| e.amplifier() == 4)
            {
                p.remove_mob_effect(effect::ABSORPTION);
            }
        }
    }
    pub(crate) fn share_meal(&self, p: &Player, w: &Arc<World>) {
        let at = p.position();
        let active = self.running.lock();
        let Some(c) = active.iter().find(|c| {
            c.class == Survival
                && c.id == 13
                && c.level.ptr_eq(&Arc::downgrade(w))
                && c.anchor.is_some_and(|a| a.distance_squared(at) <= 64.)
        }) else {
            return;
        };
        let Some(fire) = c.anchor else {
            return;
        };
        let Some(started) = time(w) else {
            return;
        };
        if !super::campcraft::lit(w, BlockPos::from(fire))
            || c.inn_day.is_none_or(|start| dawn(start, started))
        {
            return;
        }
        drop(active);
        for a in allies(w, fire, 8.) {
            let mut buffs = self.hearth_buffs.lock();
            if buffs.contains_key(&a.uuid())
                || a.mob_effect(effect::ABSORPTION)
                    .is_some_and(|e| e.amplifier() >= 4)
            {
                continue;
            }
            buffs.insert(
                a.uuid(),
                Warmth {
                    player: Arc::downgrade(&a),
                    world: Arc::downgrade(w),
                    started,
                },
            );
            drop(buffs);
            effect(
                a.as_ref(),
                effect::ABSORPTION,
                24000 - started.rem_euclid(24000) as i32,
                4,
            );
            report(&a, "Hearth · ten golden hearts until sunrise");
            cue(w, "meal", a.position(), fire, 32.);
        }
    }
}
impl Cast {
    pub(super) fn meal(&self, p: &Player, w: &Arc<World>, book: &PowerBook, pos: BlockPos) {
        match self.id {
            5 => {
                let block = w.get_block_state(pos).get_block();
                if !p.is_within_block_interaction_range(pos)
                    || !p.may_interact(w, pos)
                    || (block != &b::CAULDRON && block != &b::WATER_CAULDRON)
                {
                    report(p, "Hot Pot · aim at a nearby cauldron");
                    return;
                }
                let Some(food) = cook(p) else {
                    report(p, "Hot Pot · hold four raw portions of campfire food");
                    return;
                };
                give(p, w, food);
                report(p, "Hot Pot · four servings cooked");
                cue(w, "meal", pos.get_center(), p.position(), 32.);
            }
            9 => match book.pantry(p, w, pos) {
                Ok(None) => report(
                    p,
                    "Pantry · chest linked, cast away from it to fetch a meal",
                ),
                Ok(Some(food)) => {
                    give(p, w, food);
                    report(p, "Pantry · retrieved one meal");
                    cue(w, "meal", p.position(), p.position(), 32.);
                }
                Err(msg) => report(p, msg),
            },
            10 => {
                let Some((meal, returns)) = ingredients(p) else {
                    report(p, "Trail Mix · carry three foods in inventory order");
                    return;
                };
                for item in returns {
                    give(p, w, item);
                }
                give(p, w, meal);
                report(p, "Trail Mix · eat the ration for all three food effects");
                cue(w, "meal", p.position(), p.position(), 32.);
            }
            _ => {}
        }
    }
    pub(super) fn hearth(&mut self, p: &Player, w: &World) {
        if !self.age.is_multiple_of(10) {
            return;
        }
        if self.age == 0 {
            self.inn_day = time(w);
            report(
                p,
                "Hearth · eat within eight blocks to share ten golden hearts",
            );
        }
        if self
            .inn_day
            .zip(time(w))
            .is_none_or(|(start, now)| dawn(start, now))
            || self
                .anchor
                .is_none_or(|a| !super::campcraft::lit(w, BlockPos::from(a)))
        {
            self.duration = self.age;
        } else {
            self.duration = self.duration.max(self.age + 20);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        behavior::init_behaviors,
        entity::{init_entities, next_entity_id},
        player::ResetReason,
        test_support::{TestPlayerBuilder, fresh_test_world, insert_ready_full_chunk},
    };
    use steel_registry::{ItemStackTemplate, init_vanilla_registry};
    use steel_utils::{ChunkPos, types::UpdateFlags};

    #[test]
    fn ration_retains_effects_chest_loses_one_and_cauldron_needs_four() {
        init_vanilla_registry();
        init_behaviors();
        init_entities();
        let fixture = fresh_test_world("camp_meals");
        let w = &fixture.world;
        insert_ready_full_chunk(w, ChunkPos::new(0, 0));
        let p = TestPlayerBuilder::new(Arc::clone(w), "Chef", next_entity_id()).build();
        assert!(w.add_player(Arc::clone(&p), ResetReason::InitialJoin));
        let _ = p.mark_joined_world();
        let pos = BlockPos::new(6, 65, 7);
        p.teleport_to(pos.get_center() + glam::DVec3::X * 2.)
            .unwrap();
        let book = PowerBook::default();
        p.inventory
            .lock()
            .set_selected_item(ItemStack::with_count(&items::BEEF, 3));
        assert!(cook(&p).is_none());
        assert_eq!(p.inventory.lock().get_selected_item().count(), 3);
        p.inventory
            .lock()
            .set_selected_item(ItemStack::with_count(&items::BEEF, 4));
        let meal = cook(&p).unwrap();
        assert!(meal.is(&items::COOKED_BEEF) && meal.count() == 4);
        assert!(p.inventory.lock().get_selected_item().is_empty());
        let apple = ItemStack::new(&items::GOLDEN_APPLE);
        let count = apple.get(CONSUMABLE).unwrap().on_consume_effects().len();
        assert!(count > 0);
        {
            let mut inv = p.inventory.lock();
            inv.set_item(0, apple);
            inv.set_item(1, ItemStack::new(&items::BREAD));
        }
        assert!(ingredients(&p).is_none());
        p.inventory
            .lock()
            .set_item(2, ItemStack::new(&items::BEETROOT_SOUP));
        let (ration, returns) = ingredients(&p).unwrap();
        assert_eq!(returns.len(), 1);
        assert!(returns[0].is(&items::BOWL));
        let stored = ItemStackTemplate::from_stack(&ration).unwrap().create();
        assert_eq!(
            stored.get(CONSUMABLE).unwrap().on_consume_effects().len(),
            count
        );
        assert_eq!(stored.get(FOOD).unwrap().nutrition(), 15);
        book.mark_camp(&p, w, p.position());
        w.set_block(pos, b::CHEST.default_state(), UpdateFlags::UPDATE_ALL);
        let be = w.get_block_entity(pos).unwrap();
        let chest = be.container_ref().unwrap();
        {
            let mut guard = ContainerLockGuard::lock_all(&[&chest]).unwrap();
            assert!(guard.set_item(chest.container_id(), 3, meal));
        }
        assert!(book.pantry(&p, w, pos).unwrap().is_none());
        p.teleport_to(pos.get_center() + glam::DVec3::X * 9.)
            .unwrap();
        let got = book.pantry(&p, w, pos.above()).unwrap().unwrap();
        assert!(got.is(&items::COOKED_BEEF) && got.count() == 1);
        {
            let guard = ContainerLockGuard::lock_all(&[&chest]).unwrap();
            assert_eq!(
                guard.get(chest.container_id()).unwrap().get_item(3).count(),
                3
            );
        }
        w.set_block(pos, b::AIR.default_state(), UpdateFlags::UPDATE_ALL);
        w.set_block(pos, b::CHEST.default_state(), UpdateFlags::UPDATE_ALL);
        assert!(book.pantry(&p, w, pos.above()).is_err());
    }
}
