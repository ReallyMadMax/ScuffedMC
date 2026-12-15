//! Dispenser behaviors reached through the registry, as a dispenser firing would.

use std::sync::Arc;

use steel_registry::blocks::BlockRef;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::{BlockStateProperties, Direction};
use steel_registry::entity_type::EntityTypeRef;
use steel_registry::item_stack::ItemStack;
use steel_registry::{vanilla_blocks, vanilla_entities, vanilla_items};
use steel_utils::types::UpdateFlags;
use steel_utils::{BlockPos, ChunkPos, Downcast as _, WorldAabb};

use super::{BlockSource, DISPENSE_BEHAVIORS};
use crate::block_entity::entities::DispenserBlockEntity;
use crate::bootstrap::init_globals;
use crate::entity::entities::{SulfurCubeEntity, ZombieEntity};
use crate::entity::{Mob as _, SharedEntity, next_entity_id};
use crate::inventory::equipment::EquipmentSlot;
use crate::test_support::{TestWorld, fresh_test_world, insert_ready_full_chunk};

const POS: BlockPos = BlockPos::new(5, 64, 5);
const SEARCH_SIZE: f64 = 3.0;

fn dispenser_facing(name: &'static str, facing: Direction) -> TestWorld {
    init_globals();
    let fixture = fresh_test_world(name);
    insert_ready_full_chunk(&fixture.world, ChunkPos::from_block_pos(POS));
    assert!(
        fixture.world.set_block(
            POS,
            vanilla_blocks::DISPENSER
                .default_state()
                .set_value(&BlockStateProperties::FACING, facing),
            UpdateFlags::UPDATE_NONE,
        )
    );
    fixture
}

fn dispense(fixture: &TestWorld, stack: ItemStack) -> ItemStack {
    let world = &fixture.world;
    let Some(entity) = world.get_block_entity(POS) else {
        panic!("the dispenser has its block entity");
    };
    let Some(dispenser) = entity.downcast_ref::<DispenserBlockEntity>() else {
        panic!("a dispenser block entity");
    };
    let source = BlockSource {
        world,
        pos: POS,
        state: world.get_block_state(POS),
        block_entity: dispenser,
    };
    DISPENSE_BEHAVIORS
        .get_dispense_method(&stack)
        .dispense(&source, stack)
}

fn entities_in_front(fixture: &TestWorld, entity_type: EntityTypeRef) -> Vec<SharedEntity> {
    fixture.world.get_entities_in_aabb_matching(
        &WorldAabb::of_size(POS.get_center(), SEARCH_SIZE, SEARCH_SIZE, SEARCH_SIZE),
        |entity| entity.entity_type() == entity_type,
    )
}

fn set(fixture: &TestWorld, pos: BlockPos, block: BlockRef) {
    assert!(
        fixture
            .world
            .set_block(pos, block.default_state(), UpdateFlags::UPDATE_NONE)
    );
}

#[test]
fn a_boat_is_dispensed_onto_water_in_front() {
    let fixture = dispenser_facing("dispense_boat", Direction::East);
    set(&fixture, POS.east(), &vanilla_blocks::WATER);

    let remaining = dispense(&fixture, ItemStack::with_count(&vanilla_items::OAK_BOAT, 2));

    assert_eq!(remaining.count(), 1);
    let boats = entities_in_front(&fixture, &vanilla_entities::OAK_BOAT);
    assert_eq!(boats.len(), 1);
    assert!(boats[0].position().x > f64::from(POS.x()) + 1.0);
}

#[test]
fn a_boat_over_dry_land_is_ejected_as_an_item() {
    let fixture = dispenser_facing("dispense_boat_dry", Direction::East);

    let remaining = dispense(&fixture, ItemStack::with_count(&vanilla_items::OAK_BOAT, 2));

    assert_eq!(remaining.count(), 1);
    assert!(entities_in_front(&fixture, &vanilla_entities::OAK_BOAT).is_empty());
    assert_eq!(
        entities_in_front(&fixture, &vanilla_entities::ITEM).len(),
        1
    );
}

#[test]
fn armor_is_put_on_a_mob_in_front() {
    let fixture = dispenser_facing("dispense_armor", Direction::East);
    let zombie = Arc::new(ZombieEntity::new(
        &vanilla_entities::ZOMBIE,
        next_entity_id(),
        POS.east().get_bottom_center(),
        Arc::downgrade(&fixture.world),
    ));
    // Vanilla mobs only take dispensed equipment when they can pick up loot.
    zombie.set_can_pick_up_loot(true);
    let zombie_entity: SharedEntity = Arc::<ZombieEntity>::clone(&zombie);
    assert!(fixture.world.try_add_entity(zombie_entity).is_ok());

    let remaining = dispense(&fixture, ItemStack::new(&vanilla_items::IRON_HELMET));

    assert!(remaining.is_empty());
    assert!(
        zombie
            .equipment_in_slot(EquipmentSlot::Head)
            .is(&vanilla_items::IRON_HELMET)
    );
}

#[test]
fn a_swallowable_block_feeds_a_sulfur_cube_in_front() {
    let fixture = dispenser_facing("dispense_sulfur_cube", Direction::East);
    let cube = Arc::new(SulfurCubeEntity::new(
        &vanilla_entities::SULFUR_CUBE,
        next_entity_id(),
        POS.east().get_bottom_center(),
        Arc::downgrade(&fixture.world),
    ));
    let cube_entity: SharedEntity = Arc::<SulfurCubeEntity>::clone(&cube);
    assert!(fixture.world.try_add_entity(cube_entity).is_ok());

    let remaining = dispense(&fixture, ItemStack::with_count(&vanilla_items::STONE, 3));

    assert_eq!(remaining.count(), 2);
    assert!(
        cube.equipment_in_slot(EquipmentSlot::Body)
            .is(&vanilla_items::STONE)
    );
}

#[test]
fn flint_and_steel_lights_a_fire_in_front() {
    let fixture = dispenser_facing("dispense_flint", Direction::East);
    set(&fixture, POS.east().below(), &vanilla_blocks::STONE);

    let remaining = dispense(&fixture, ItemStack::new(&vanilla_items::FLINT_AND_STEEL));

    assert_eq!(
        fixture.world.get_block_state(POS.east()).get_block(),
        &vanilla_blocks::FIRE
    );
    assert_eq!(remaining.get_damage_value(), 1);
}

#[test]
fn a_shulker_box_is_placed_in_front() {
    let fixture = dispenser_facing("dispense_shulker_box", Direction::East);

    let remaining = dispense(&fixture, ItemStack::new(&vanilla_items::SHULKER_BOX));

    assert!(remaining.is_empty());
    let placed = fixture.world.get_block_state(POS.east());
    assert_eq!(placed.get_block(), &vanilla_blocks::SHULKER_BOX);
}

#[test]
fn a_trident_is_shot_out() {
    let fixture = dispenser_facing("dispense_trident", Direction::East);

    let remaining = dispense(&fixture, ItemStack::new(&vanilla_items::TRIDENT));

    assert!(remaining.is_empty());
    assert_eq!(
        entities_in_front(&fixture, &vanilla_entities::TRIDENT).len(),
        1
    );
}

#[test]
fn a_boat_dispensed_onto_water_faces_away_from_the_dispenser() {
    let fixture = dispenser_facing("dispense_boat_yaw", Direction::East);
    set(&fixture, POS.east(), &vanilla_blocks::WATER);

    let _ = dispense(&fixture, ItemStack::new(&vanilla_items::OAK_BOAT));

    let boats = entities_in_front(&fixture, &vanilla_entities::OAK_BOAT);
    let Some(boat) = boats.first() else {
        panic!("a boat was dispensed");
    };
    assert!((boat.rotation().0 - Direction::East.to_yaw()).abs() < f32::EPSILON);
}

#[test]
fn tnt_dispensed_at_a_sulfur_cube_is_swallowed_instead_of_primed() {
    let fixture = dispenser_facing("dispense_tnt_into_cube", Direction::East);
    let cube = Arc::new(SulfurCubeEntity::new(
        &vanilla_entities::SULFUR_CUBE,
        next_entity_id(),
        POS.east().get_bottom_center(),
        Arc::downgrade(&fixture.world),
    ));
    let cube_entity: SharedEntity = Arc::<SulfurCubeEntity>::clone(&cube);
    assert!(fixture.world.try_add_entity(cube_entity).is_ok());

    let remaining = dispense(&fixture, ItemStack::with_count(&vanilla_items::TNT, 2));

    assert_eq!(remaining.count(), 1);
    assert!(
        cube.equipment_in_slot(EquipmentSlot::Body)
            .is(&vanilla_items::TNT)
    );
    assert!(entities_in_front(&fixture, &vanilla_entities::TNT).is_empty());
}
