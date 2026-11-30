//! Vanilla `ProjectileDispenseBehavior`.

use std::sync::Arc;

use glam::DVec3;

use steel_registry::item_stack::ItemStack;
use steel_registry::items::ItemRef;
use steel_registry::level_events;

use super::{BlockSource, DefaultDispense, Dispensed};
use crate::behavior::ITEM_BEHAVIORS;
use crate::behavior::items::{DispenseConfig, ProjectileItem};
use crate::enchantment_helper;

/// Vanilla `ProjectileDispenseBehavior`: launches a `ProjectileItem` out of the dispenser.
pub struct ProjectileDispenseBehavior {
    item: ItemRef,
}

impl ProjectileDispenseBehavior {
    /// Vanilla `new ProjectileDispenseBehavior(item)`; `None` unless the item is a
    /// `ProjectileItem` (vanilla throws).
    #[must_use]
    pub fn new(item: ItemRef) -> Option<Self> {
        ITEM_BEHAVIORS
            .get_behavior(item)
            .as_projectile_item()
            .map(|_| Self { item })
    }

    fn config(&self) -> DispenseConfig {
        ITEM_BEHAVIORS
            .get_behavior(self.item)
            .as_projectile_item()
            .map_or(DispenseConfig::DEFAULT, ProjectileItem::dispense_config)
    }
}

impl DefaultDispense for ProjectileDispenseBehavior {
    fn execute(&self, source: &BlockSource<'_>, mut stack: ItemStack) -> Dispensed {
        let behavior = ITEM_BEHAVIORS.get_behavior(self.item);
        let Some(projectile_item) = behavior.as_projectile_item() else {
            return Dispensed::success(stack);
        };
        let config = projectile_item.dispense_config();
        let direction = source.facing();
        let position = (config.position)(source, direction);
        let entity = projectile_item.as_projectile(source.world, position, &stack, direction);
        // Vanilla `Projectile.spawnProjectileUsingShoot`: shoot, add, then spawn effects.
        if let Some(projectile) = entity.as_projectile() {
            projectile.shoot(
                DVec3::from(direction.offset_vec()),
                config.power,
                config.uncertainty,
            );
        }
        match source.world.try_add_entity(Arc::clone(&entity)) {
            Ok(()) => {
                enchantment_helper::on_projectile_spawned(
                    source.world,
                    &mut stack,
                    entity.as_ref(),
                    None,
                );
            }
            Err(error) => log::debug!("failed to spawn dispensed projectile: {error}"),
        }
        stack.shrink(1);
        Dispensed::success(stack)
    }

    fn play_sound(&self, source: &BlockSource<'_>, _dispensed: &Dispensed) {
        let event = self
            .config()
            .override_dispense_event
            .unwrap_or(level_events::SOUND_DISPENSER_PROJECTILE_LAUNCH);
        source.world.level_event(event, source.pos, 0, None);
    }
}

#[cfg(test)]
mod tests {
    use steel_registry::blocks::block_state_ext::BlockStateExt as _;
    use steel_registry::blocks::properties::{BlockStateProperties, Direction};
    use steel_registry::data_components::PotionContents;
    use steel_registry::{
        init_vanilla_registry, vanilla_blocks, vanilla_entities, vanilla_items, vanilla_potions,
    };
    use steel_utils::{BlockPos, ChunkPos, Downcast as _, WorldAabb, types::UpdateFlags};

    use steel_registry::entity_type::EntityTypeRef;

    use super::*;
    use crate::behavior::dispense::DISPENSE_BEHAVIORS;
    use crate::behavior::init_behaviors;
    use crate::block_entity::entities::DispenserBlockEntity;
    use crate::block_entity::init_block_entities;
    use crate::entity::entities::{ArrowEntity, FireworkRocketEntity};
    use crate::entity::{AbstractArrow as _, ArrowPickup, SharedEntity};
    use crate::test_support::{TestWorld, fresh_test_world, insert_ready_full_chunk};

    const POS: BlockPos = BlockPos::new(5, 64, 5);
    const SEARCH_SIZE: f64 = 3.0;

    /// Dispenses one of `count` `item`s from an east-facing dispenser and returns the
    /// world, the slot's remaining stack and the entities of `launched` it spawned.
    fn dispense_east(
        name: &'static str,
        item: ItemRef,
        count: i32,
        launched: EntityTypeRef,
    ) -> (TestWorld, ItemStack, Vec<SharedEntity>) {
        init_vanilla_registry();
        dispense_stack_east(name, ItemStack::with_count(item, count), launched)
    }

    /// Dispenses one of `stack` from an east-facing dispenser and returns the world, the
    /// slot's remaining stack and the entities of `launched` it spawned.
    fn dispense_stack_east(
        name: &'static str,
        stack: ItemStack,
        launched: EntityTypeRef,
    ) -> (TestWorld, ItemStack, Vec<SharedEntity>) {
        init_vanilla_registry();
        init_behaviors();
        init_block_entities();
        let fixture = fresh_test_world(name);
        let world = &fixture.world;
        insert_ready_full_chunk(world, ChunkPos::from_block_pos(POS));
        assert!(
            world.set_block(
                POS,
                vanilla_blocks::DISPENSER
                    .default_state()
                    .set_value(&BlockStateProperties::FACING, Direction::East),
                UpdateFlags::UPDATE_NONE
            )
        );
        let entity = world.get_block_entity(POS).expect("dispenser entity");
        let dispenser = entity
            .downcast_ref::<DispenserBlockEntity>()
            .expect("dispenser");
        let source = BlockSource {
            world,
            pos: POS,
            state: world.get_block_state(POS),
            block_entity: dispenser,
        };
        let remaining = DISPENSE_BEHAVIORS
            .get_dispense_method(&stack)
            .dispense(&source, stack);

        let entities = world.get_entities_in_aabb_matching(
            &WorldAabb::of_size(
                POS.east().get_center(),
                SEARCH_SIZE,
                SEARCH_SIZE,
                SEARCH_SIZE,
            ),
            |entity| entity.entity_type() == launched,
        );
        (fixture, remaining, entities)
    }

    #[test]
    fn snowballs_launch_along_the_dispenser_facing() {
        let (_world, remaining, snowballs) = dispense_east(
            "dispense_snowball",
            &vanilla_items::SNOWBALL,
            2,
            &vanilla_entities::SNOWBALL,
        );

        assert_eq!(remaining.count(), 1);
        assert_eq!(snowballs.len(), 1);
        assert!(snowballs[0].velocity().x > 0.0, "launched east");
    }

    #[test]
    fn fire_charges_launch_as_small_fireballs() {
        let (_world, remaining, fireballs) = dispense_east(
            "dispense_fire_charge",
            &vanilla_items::FIRE_CHARGE,
            2,
            &vanilla_entities::SMALL_FIREBALL,
        );

        assert_eq!(remaining.count(), 1);
        assert_eq!(fireballs.len(), 1);
        assert!(fireballs[0].velocity().x > 0.0, "launched east");
        assert!(fireballs[0].projectile_owner().is_none());
    }

    #[test]
    fn wind_charges_launch_from_dispensers() {
        let (_world, remaining, charges) = dispense_east(
            "dispense_wind_charge",
            &vanilla_items::WIND_CHARGE,
            2,
            &vanilla_entities::WIND_CHARGE,
        );

        assert_eq!(remaining.count(), 1);
        assert_eq!(charges.len(), 1);
        assert!(charges[0].velocity().x > 0.0, "launched east");
    }

    #[test]
    fn firework_rockets_launch_sideways_from_dispensers() {
        let (_world, remaining, rockets) = dispense_east(
            "dispense_firework_rocket",
            &vanilla_items::FIREWORK_ROCKET,
            2,
            &vanilla_entities::FIREWORK_ROCKET,
        );

        assert_eq!(remaining.count(), 1);
        assert_eq!(rockets.len(), 1);
        let rocket = rockets[0]
            .downcast_ref::<FireworkRocketEntity>()
            .expect("firework rocket");
        assert!(rocket.is_shot_at_angle());
        assert!(rockets[0].velocity().x > 0.0, "launched east");
    }

    #[test]
    fn arrows_launch_as_pickable_arrows() {
        let (_world, remaining, arrows) = dispense_east(
            "dispense_arrow",
            &vanilla_items::ARROW,
            2,
            &vanilla_entities::ARROW,
        );

        assert_eq!(remaining.count(), 1);
        assert_eq!(arrows.len(), 1);
        let arrow = arrows[0].downcast_ref::<ArrowEntity>().expect("arrow");
        assert_eq!(arrow.pickup(), ArrowPickup::Allowed);
        assert_eq!(arrow.pickup_item_stack_origin().count(), 1);
        assert!(arrows[0].velocity().x > 0.0, "launched east");
    }

    #[test]
    fn tipped_arrows_keep_their_potion_when_dispensed() {
        init_vanilla_registry();
        let tipped = PotionContents::create_item_stack(
            &vanilla_items::TIPPED_ARROW,
            &vanilla_potions::POISON,
        );
        let (_world, _remaining, arrows) = dispense_stack_east(
            "dispense_tipped_arrow",
            tipped.copy_with_count(2),
            &vanilla_entities::ARROW,
        );

        assert_eq!(arrows.len(), 1);
        let arrow = arrows[0].downcast_ref::<ArrowEntity>().expect("arrow");
        assert!(
            arrow
                .pickup_item_stack_origin()
                .is(&vanilla_items::TIPPED_ARROW)
        );
        assert_ne!(arrow.color(), -1);
    }

    #[test]
    fn spectral_arrows_launch_from_dispensers() {
        let (_world, remaining, arrows) = dispense_east(
            "dispense_spectral_arrow",
            &vanilla_items::SPECTRAL_ARROW,
            2,
            &vanilla_entities::SPECTRAL_ARROW,
        );

        assert_eq!(remaining.count(), 1);
        assert_eq!(arrows.len(), 1);
        assert!(arrows[0].velocity().x > 0.0, "launched east");
    }
}
