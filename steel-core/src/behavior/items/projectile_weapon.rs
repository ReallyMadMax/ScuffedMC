//! Vanilla `ProjectileWeaponItem`: bows and crossbows, which draw ammo from their holder and
//! fire it.

use std::sync::Arc;

use steel_registry::data_components::vanilla_components::INTANGIBLE_PROJECTILE;
use steel_registry::item_stack::ItemStack;
use steel_registry::vanilla_item_tags::ItemTag;
use steel_registry::{REGISTRY, TaggedRegistryExt as _, vanilla_items};
use steel_utils::types::InteractionHand;

use crate::behavior::ITEM_BEHAVIORS;
use crate::behavior::items::ArrowItem;
use crate::enchantment_helper;
use crate::entity::{LivingEntity, SharedEntity, apply_on_projectile_spawned};
use crate::inventory::equipment::EquipmentSlot;
use crate::world::World;

/// Vanilla `ARROW_ONLY`: anything in `#arrows`.
#[must_use]
pub fn is_arrow(stack: &ItemStack) -> bool {
    REGISTRY.items.is_in_tag(stack.item(), &ItemTag::ARROWS)
}

/// Vanilla `ARROW_OR_FIREWORK`.
#[must_use]
pub fn is_arrow_or_firework(stack: &ItemStack) -> bool {
    is_arrow(stack) || stack.is(&vanilla_items::FIREWORK_ROCKET)
}

/// Vanilla `useAmmo`: takes what one shot uses from `projectile` in place, or a free copy
/// when nothing is used (creative, infinity, or an extra multishot projectile).
pub fn use_ammo<L: LivingEntity + ?Sized>(
    weapon: &ItemStack,
    projectile: &mut ItemStack,
    holder: &L,
    force_infinite: bool,
) -> ItemStack {
    let ammo_to_use = if force_infinite
        || holder.has_infinite_materials()
        || (weapon.is(&vanilla_items::BOW) && holder.as_player().is_some_and(|p| p.arcane_flood()))
    {
        0
    } else {
        enchantment_helper::process_ammo_use(weapon, projectile, 1)
    };
    if ammo_to_use > projectile.count() {
        return ItemStack::empty();
    }
    if ammo_to_use == 0 {
        let mut copy = projectile.copy_with_count(1);
        copy.set(INTANGIBLE_PROJECTILE, ());
        return copy;
    }
    projectile.split(ammo_to_use)
}

/// Vanilla `draw`: the projectiles one shot takes from `projectile`, multishot copies free.
pub fn draw<L: LivingEntity + ?Sized>(
    weapon: &ItemStack,
    projectile: &mut ItemStack,
    shooter: &L,
) -> Vec<ItemStack> {
    if projectile.is_empty() {
        return Vec::new();
    }
    let empowered = shooter
        .as_player()
        .and_then(|player| player.ancestry_enchanted(weapon));
    let weapon = empowered.as_ref().unwrap_or(weapon);
    let count = enchantment_helper::process_projectile_count(weapon, shooter.entity_type(), 1);
    let mut copy = projectile.clone();
    let mut drawn = Vec::new();
    for i in 0..count {
        let stack = if i == 0 {
            use_ammo(weapon, projectile, shooter, false)
        } else {
            use_ammo(weapon, &mut copy, shooter, true)
        };
        if !stack.is_empty() {
            drawn.push(stack);
        }
    }
    drawn
}

/// Vanilla `ProjectileWeaponItem.createProjectile`: the ammo's arrow, or a plain one.
pub fn create_arrow(
    world: &Arc<World>,
    shooter: &SharedEntity,
    weapon: &ItemStack,
    projectile: &ItemStack,
    is_crit: bool,
) -> SharedEntity {
    let behavior = ITEM_BEHAVIORS.get_behavior(projectile.item());
    let arrow_item = behavior.as_arrow_item().unwrap_or(&ArrowItem);
    let arrow = arrow_item.create_arrow(world, projectile, shooter, Some(weapon));
    if is_crit && let Some(arrow) = arrow.as_abstract_arrow() {
        arrow.set_crit_arrow(true);
    }
    arrow
}

/// Vanilla `ProjectileWeaponItem`, reached through `ItemBehavior::as_projectile_weapon_item`.
pub trait ProjectileWeaponItem: Send + Sync {
    /// Vanilla `getAllSupportedProjectiles`: ammo taken from anywhere in an inventory.
    fn supports_projectile(&self, stack: &ItemStack) -> bool;

    /// Vanilla `getSupportedHeldProjectiles`: ammo taken from either hand.
    fn supports_held_projectile(&self, stack: &ItemStack) -> bool {
        self.supports_projectile(stack)
    }

    /// Vanilla `getDurabilityUse`.
    fn durability_use(&self, _projectile: &ItemStack) -> i32 {
        1
    }

    /// Vanilla `createProjectile`.
    fn create_projectile(
        &self,
        world: &Arc<World>,
        shooter: &SharedEntity,
        weapon: &ItemStack,
        projectile: &ItemStack,
        is_crit: bool,
    ) -> SharedEntity {
        create_arrow(world, shooter, weapon, projectile, is_crit)
    }

    /// Vanilla `shootProjectile`: aims the created projectile.
    #[expect(
        clippy::too_many_arguments,
        reason = "mirrors vanilla's shootProjectile parameters"
    )]
    fn shoot_projectile(
        &self,
        world: &World,
        shooter: &dyn LivingEntity,
        projectile: &SharedEntity,
        index: usize,
        power: f32,
        uncertainty: f32,
        angle: f32,
        target: Option<&SharedEntity>,
    );

    /// Vanilla `shoot`: fires each projectile, fanned out by multishot, wearing `weapon`
    /// (the stack in `hand`) down in place as it goes.
    #[expect(
        clippy::too_many_arguments,
        reason = "mirrors vanilla's ProjectileWeaponItem.shoot parameters"
    )]
    fn shoot(
        &self,
        world: &Arc<World>,
        shooter: &SharedEntity,
        living: &dyn LivingEntity,
        hand: InteractionHand,
        weapon: &mut ItemStack,
        projectiles: &[ItemStack],
        power: f32,
        uncertainty: f32,
        is_crit: bool,
        target: Option<&SharedEntity>,
    ) {
        // Use a snapshot for the shot. Wear and breakage still belong to the actual weapon.
        let empowered = living
            .as_player()
            .and_then(|player| player.ancestry_enchanted(weapon));
        let max_angle = enchantment_helper::process_projectile_spread(
            empowered.as_ref().unwrap_or(weapon),
            living.entity_type(),
            0.0,
        );
        let angle_step = if projectiles.len() == 1 {
            0.0
        } else {
            2.0 * max_angle / (projectiles.len() - 1) as f32
        };
        let angle_offset = ((projectiles.len() - 1) % 2) as f32 * angle_step / 2.0;
        let mut direction = 1.0;
        let slot = EquipmentSlot::from(hand);
        for (index, projectile) in projectiles.iter().enumerate() {
            if projectile.is_empty() {
                continue;
            }
            let angle = angle_offset + direction * index.div_ceil(2) as f32 * angle_step;
            direction = -direction;
            let entity = self.create_projectile(
                world,
                shooter,
                empowered.as_ref().unwrap_or(weapon),
                projectile,
                is_crit,
            );
            self.shoot_projectile(
                world,
                living,
                &entity,
                index,
                power,
                uncertainty,
                angle,
                target,
            );
            // Vanilla `Projectile.spawnProjectile`.
            if let Err(error) = world.try_add_entity(Arc::clone(&entity)) {
                log::debug!("failed to add a fired projectile: {error}");
            } else if let Some(arrow) = entity.as_abstract_arrow()
                && let Some(player) = living.as_player()
                && let Some(server) = player.server.upgrade()
                && let Some(store) = &server.heritage
            {
                let damage = (arrow.base_damage() * f64::from(power)).ceil() as f32;
                let full_draw = is_crit && *weapon.item() == *vanilla_items::BOW;
                store.powers.remember_arrow(player, &entity);
                store
                    .powers
                    .arrow_released(player, damage, full_draw, &entity);
            }
            apply_on_projectile_spawned(world, &entity, projectile, Some(shooter));

            let item = weapon.item();
            let amount = self.durability_use(projectile);
            let infinite = living.has_infinite_materials();
            let broke = if let Some(p) = living.as_player() {
                p.ancestry_wear(weapon, amount, infinite)
            } else {
                weapon.hurt_and_break(amount, infinite)
            };
            if broke {
                living.on_equipped_item_broken(item, slot);
            }
            if weapon.is_empty() {
                break;
            }
        }
    }
}
