//! Vanilla `OptionalDispenseItemBehavior`s that act on the block the dispenser faces.

use std::sync::Arc;

use steel_math::{DEGREE_270, convert_to_rotation_segment};
use steel_protocol::packets::game::SoundSource;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::BlockStateProperties;
use steel_registry::item_stack::ItemStack;
use steel_registry::vanilla_game_rules::TNT_EXPLODES;
use steel_registry::{level_events, sound_events, vanilla_blocks, vanilla_game_events};
use steel_utils::Direction;
use steel_utils::axis::Axis;
use steel_utils::types::UpdateFlags;

use super::entity_targets::SulfurCubeBlockDispenseBehavior;
use super::{BlockSource, DefaultDispense, Dispensed};
use crate::behavior::blocks::{CarvedPumpkinBlock, TntBlock, WitherSkullBlock};
use crate::behavior::items::BoneMealItem;
use crate::entity::Entity as _;
use crate::world::game_event::GameEventContext;

/// `PARTICLES_AND_SOUND_PLANT_GROWTH` data vanilla sends for a dispensed bone meal.
const BONE_MEAL_PARTICLE_COUNT: i32 = 15;
const TNT_PRIMED_VOLUME: f32 = 1.0;
const TNT_PRIMED_PITCH: f32 = 1.0;

/// Vanilla `OptionalDispenseItemBehavior.playSound`.
pub(super) fn play_optional_sound(source: &BlockSource<'_>, dispensed: &Dispensed) {
    let event = if dispensed.success {
        level_events::SOUND_DISPENSER_DISPENSE
    } else {
        level_events::SOUND_DISPENSER_FAIL
    };
    source.world.level_event(event, source.pos, 0, None);
}

/// Vanilla's `BONE_MEAL` dispenser behavior.
pub struct BoneMealDispenseBehavior;

impl DefaultDispense for BoneMealDispenseBehavior {
    fn execute(&self, source: &BlockSource<'_>, mut stack: ItemStack) -> Dispensed {
        let target = source.pos.relative(source.facing());
        let grew = BoneMealItem::grow(source.world, target)
            || BoneMealItem::grow_water_plant(source.world, target, None);
        if grew {
            stack.shrink(1);
            source.world.level_event(
                level_events::PARTICLES_AND_SOUND_PLANT_GROWTH,
                target,
                BONE_MEAL_PARTICLE_COUNT,
                None,
            );
        }
        Dispensed {
            remaining: stack,
            success: grew,
        }
    }

    fn play_sound(&self, source: &BlockSource<'_>, dispensed: &Dispensed) {
        play_optional_sound(source, dispensed);
    }
}

/// Vanilla's `TNT` dispenser behavior: primes TNT in front of the dispenser.
pub struct TntDispenseBehavior;

impl DefaultDispense for TntDispenseBehavior {
    fn execute(&self, source: &BlockSource<'_>, mut stack: ItemStack) -> Dispensed {
        let world: &Arc<_> = source.world;
        if !world.get_game_rule(&TNT_EXPLODES) {
            return Dispensed {
                remaining: stack,
                success: false,
            };
        }
        let target = source.pos.relative(source.facing());
        if SulfurCubeBlockDispenseBehavior::dispense_block(world, target, &mut stack) {
            return Dispensed::success(stack);
        }
        let tnt = TntBlock::primed_entity(world, target, None);
        let position = tnt.position();
        if let Err(error) = world.try_add_entity(tnt) {
            log::debug!("failed to add dispensed TNT: {error}");
        }
        world.play_sound_at(
            &sound_events::ENTITY_TNT_PRIMED,
            SoundSource::Blocks,
            position,
            TNT_PRIMED_VOLUME,
            TNT_PRIMED_PITCH,
            None,
        );
        world.game_event(
            &vanilla_game_events::ENTITY_PLACE,
            target,
            &GameEventContext::new(None, None),
        );
        stack.shrink(1);
        Dispensed::success(stack)
    }

    fn play_sound(&self, source: &BlockSource<'_>, dispensed: &Dispensed) {
        play_optional_sound(source, dispensed);
    }
}

/// Vanilla's `CARVED_PUMPKIN` dispenser behavior: sets the pumpkin down where it completes
/// a golem.
pub struct CarvedPumpkinDispenseBehavior;

impl DefaultDispense for CarvedPumpkinDispenseBehavior {
    fn execute(&self, source: &BlockSource<'_>, mut stack: ItemStack) -> Dispensed {
        let world = source.world;
        let target = source.pos.relative(source.facing());
        if world.get_block_state(target).is_air()
            && CarvedPumpkinBlock::can_spawn_golem(world.as_ref(), target)
        {
            world.set_block(
                target,
                vanilla_blocks::CARVED_PUMPKIN.default_state(),
                UpdateFlags::UPDATE_ALL,
            );
            world.game_event(
                &vanilla_game_events::BLOCK_PLACE,
                target,
                &GameEventContext::new(None, None),
            );
            stack.shrink(1);
            return Dispensed::success(stack);
        }
        // TODO: Otherwise put the pumpkin on a living entity in front of the dispenser
        // (vanilla `EquipmentDispenseItemBehavior.dispenseEquipment`) once equipment
        // dispensing is ported; until then nothing is dispensed.
        Dispensed {
            remaining: stack,
            success: false,
        }
    }

    fn play_sound(&self, source: &BlockSource<'_>, dispensed: &Dispensed) {
        play_optional_sound(source, dispensed);
    }
}

/// Vanilla `Direction.toYRot`: `(data2d & 3) * 90`, which makes up and down face east.
const fn vanilla_y_rot(direction: Direction) -> f32 {
    if matches!(direction.get_axis(), Axis::Y) {
        DEGREE_270
    } else {
        direction.to_yaw()
    }
}

/// Vanilla's `WITHER_SKELETON_SKULL` dispenser behavior: sets the skull down where it
/// completes a wither.
pub struct WitherSkullDispenseBehavior;

impl DefaultDispense for WitherSkullDispenseBehavior {
    fn execute(&self, source: &BlockSource<'_>, mut stack: ItemStack) -> Dispensed {
        let world = source.world;
        let direction = source.facing();
        let target = source.pos.relative(direction);
        if world.get_block_state(target).is_air()
            && WitherSkullBlock::can_spawn_mob(world, target, &stack)
        {
            let rotation = convert_to_rotation_segment(vanilla_y_rot(direction));
            world.set_block(
                target,
                vanilla_blocks::WITHER_SKELETON_SKULL
                    .default_state()
                    .set_value(&BlockStateProperties::ROTATION_16, rotation),
                UpdateFlags::UPDATE_ALL,
            );
            world.game_event(
                &vanilla_game_events::BLOCK_PLACE,
                target,
                &GameEventContext::new(None, None),
            );
            WitherSkullBlock::check_spawn(world, target);
            stack.shrink(1);
            return Dispensed::success(stack);
        }
        // TODO: Otherwise put the skull on a living entity in front of the dispenser
        // (vanilla `EquipmentDispenseItemBehavior.dispenseEquipment`) once equipment
        // dispensing is ported; until then nothing is dispensed.
        Dispensed {
            remaining: stack,
            success: false,
        }
    }

    fn play_sound(&self, source: &BlockSource<'_>, dispensed: &Dispensed) {
        play_optional_sound(source, dispensed);
    }
}

#[cfg(test)]
mod tests {
    use steel_registry::blocks::properties::{BlockStateProperties, Direction};
    use steel_registry::{init_vanilla_registry, vanilla_blocks, vanilla_entities, vanilla_items};
    use steel_utils::{BlockPos, ChunkPos, Downcast as _, WorldAabb, types::UpdateFlags};

    use super::*;
    use crate::behavior::dispense::{DISPENSE_BEHAVIORS, DispenseItemBehavior};
    use crate::behavior::init_behaviors;
    use crate::block_entity::entities::DispenserBlockEntity;
    use crate::block_entity::init_block_entities;
    use crate::entity::init_entities;
    use crate::test_support::{TestWorld, fresh_test_world, insert_ready_full_chunk};

    const POS: BlockPos = BlockPos::new(5, 64, 5);
    const SEARCH_SIZE: f64 = 2.0;

    fn fixture(name: &'static str) -> TestWorld {
        fixture_facing(name, Direction::Up)
    }

    fn fixture_facing(name: &'static str, facing: Direction) -> TestWorld {
        init_vanilla_registry();
        init_behaviors();
        init_block_entities();
        init_entities();
        let fixture = fresh_test_world(name);
        insert_ready_full_chunk(&fixture.world, ChunkPos::from_block_pos(POS));
        assert!(
            fixture.world.set_block(
                POS,
                vanilla_blocks::DISPENSER
                    .default_state()
                    .set_value(&BlockStateProperties::FACING, facing),
                UpdateFlags::UPDATE_NONE
            )
        );
        fixture
    }

    fn dispense(
        fixture: &TestWorld,
        behavior: &dyn DispenseItemBehavior,
        stack: ItemStack,
    ) -> ItemStack {
        let world = &fixture.world;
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
        behavior.dispense(&source, stack)
    }

    fn primed_tnt_above(fixture: &TestWorld) -> usize {
        fixture
            .world
            .get_entities_in_aabb_matching(
                &WorldAabb::of_size(
                    POS.above().get_center(),
                    SEARCH_SIZE,
                    SEARCH_SIZE,
                    SEARCH_SIZE,
                ),
                |entity| entity.entity_type() == &vanilla_entities::TNT,
            )
            .len()
    }

    #[test]
    fn tnt_is_primed_in_front_of_the_dispenser() {
        let fixture = fixture("dispense_tnt");

        let remaining = dispense(
            &fixture,
            &TntDispenseBehavior,
            ItemStack::with_count(&vanilla_items::TNT, 2),
        );

        assert_eq!(remaining.count(), 1);
        assert_eq!(primed_tnt_above(&fixture), 1);
    }

    #[test]
    fn bone_meal_grows_the_faced_crop_and_is_consumed() {
        let fixture = fixture("dispense_bone_meal");
        let world = &fixture.world;
        let crop = POS.above();
        assert!(world.set_block(
            crop,
            vanilla_blocks::WHEAT.default_state(),
            UpdateFlags::UPDATE_NONE
        ));

        let remaining = dispense(
            &fixture,
            &BoneMealDispenseBehavior,
            ItemStack::with_count(&vanilla_items::BONE_MEAL, 2),
        );

        assert_eq!(remaining.count(), 1);
        assert!(
            world
                .get_block_state(crop)
                .get_value(&BlockStateProperties::AGE_7)
                > 0
        );
    }

    #[test]
    fn bone_meal_without_a_target_is_kept() {
        let fixture = fixture("dispense_bone_meal_nothing");

        let remaining = dispense(
            &fixture,
            &BoneMealDispenseBehavior,
            ItemStack::with_count(&vanilla_items::BONE_MEAL, 2),
        );

        assert_eq!(remaining.count(), 2);
    }

    /// Two snow blocks under the block east of the dispenser.
    fn build_snow_golem_body(fixture: &TestWorld) -> BlockPos {
        let head = POS.east();
        for pos in [head.below(), head.below().below()] {
            assert!(fixture.world.set_block(
                pos,
                vanilla_blocks::SNOW_BLOCK.default_state(),
                UpdateFlags::UPDATE_NONE
            ));
        }
        head
    }

    fn snow_golems(fixture: &TestWorld, head: BlockPos) -> usize {
        fixture
            .world
            .get_entities_in_aabb_matching(
                &WorldAabb::of_size(head.get_center(), 6.0, 6.0, 6.0),
                |entity| entity.entity_type() == &vanilla_entities::SNOW_GOLEM,
            )
            .len()
    }

    #[test]
    fn a_carved_pumpkin_goes_where_it_completes_a_golem() {
        let fixture = fixture_facing("dispense_pumpkin_golem", Direction::East);
        let head = build_snow_golem_body(&fixture);
        let pumpkins = ItemStack::with_count(&vanilla_items::CARVED_PUMPKIN, 2);

        let remaining = dispense(
            &fixture,
            DISPENSE_BEHAVIORS.get_dispense_method(&pumpkins),
            pumpkins.clone(),
        );

        assert_eq!(remaining.count(), 1);
        assert_eq!(snow_golems(&fixture, head), 1);
        assert!(
            fixture.world.get_block_state(head).is_air(),
            "the pumpkin became the golem's head"
        );
    }

    #[test]
    fn a_carved_pumpkin_without_a_golem_to_finish_is_kept() {
        let fixture = fixture_facing("dispense_pumpkin_no_golem", Direction::East);

        let remaining = dispense(
            &fixture,
            &CarvedPumpkinDispenseBehavior,
            ItemStack::with_count(&vanilla_items::CARVED_PUMPKIN, 2),
        );

        assert_eq!(remaining.count(), 2);
        assert!(fixture.world.get_block_state(POS.east()).is_air());
    }

    #[test]
    fn a_carved_pumpkin_only_goes_into_air() {
        let fixture = fixture_facing("dispense_pumpkin_occupied", Direction::East);
        let head = build_snow_golem_body(&fixture);
        assert!(fixture.world.set_block(
            head,
            vanilla_blocks::COBWEB.default_state(),
            UpdateFlags::UPDATE_NONE
        ));

        let remaining = dispense(
            &fixture,
            &CarvedPumpkinDispenseBehavior,
            ItemStack::with_count(&vanilla_items::CARVED_PUMPKIN, 2),
        );

        assert_eq!(remaining.count(), 2);
        assert_eq!(snow_golems(&fixture, head), 0);
    }

    #[test]
    fn a_wither_skeleton_skull_goes_where_it_completes_a_wither() {
        let fixture = fixture_facing("dispense_wither_skull", Direction::East);
        let world = &fixture.world;
        let head = POS.east();
        let arms = head.below();
        let base = [arms.north(), arms, arms.south(), arms.below()];
        for pos in base {
            assert!(world.set_block(
                pos,
                vanilla_blocks::SOUL_SAND.default_state(),
                UpdateFlags::UPDATE_NONE
            ));
        }
        for pos in [head.north(), head.south()] {
            assert!(world.set_block(
                pos,
                vanilla_blocks::WITHER_SKELETON_SKULL.default_state(),
                UpdateFlags::UPDATE_ALL
            ));
        }
        let skulls = ItemStack::with_count(&vanilla_items::WITHER_SKELETON_SKULL, 2);

        let remaining = dispense(
            &fixture,
            DISPENSE_BEHAVIORS.get_dispense_method(&skulls),
            skulls.clone(),
        );

        assert_eq!(remaining.count(), 1);
        let withers = world.get_entities_in_aabb_matching(
            &WorldAabb::of_size(head.get_center(), 8.0, 8.0, 8.0),
            |entity| entity.entity_type() == &vanilla_entities::WITHER,
        );
        assert_eq!(withers.len(), 1);
        assert!(world.get_block_state(head).is_air());
    }
}
