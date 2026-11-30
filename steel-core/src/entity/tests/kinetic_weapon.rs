//! Spear charges (vanilla `KineticWeapon.damageEntities`) and the shared spear-hit filter.

use std::sync::Arc;

use glam::DVec3;
use steel_registry::data_components::vanilla_components::KINETIC_WEAPON;
use steel_registry::item_stack::ItemStack;
use steel_registry::{init_vanilla_registry, vanilla_attributes, vanilla_blocks};
use steel_registry::{vanilla_entities, vanilla_items};
use steel_utils::types::{InteractionHand, UpdateFlags};
use steel_utils::{BlockPos, ChunkPos};

use crate::behavior::{ITEM_BEHAVIORS, init_behaviors};
use crate::block_entity::init_block_entities;
use crate::entity::attack_range::piercing_can_hit_entity;
use crate::entity::entities::{CowEntity, SilverfishEntity};
use crate::entity::kinetic_weapon::{damage_entities, motion};
use crate::entity::{
    Entity, LivingEntity, LivingEntityRef, SharedEntity, init_entities, mob_item_use,
    next_entity_id,
};
use crate::inventory::equipment::EquipmentSlot;
use crate::test_support::{
    TestWorld, advance_test_game_time_to, fresh_test_world, insert_ready_full_chunk,
};
use crate::world::World;

const FLOOR_Y: i32 = 63;
const FIELD_HALF_WIDTH: i32 = 8;
/// The charging silverfish starts here and faces +Z (yaw 0).
const CHARGER_POS: DVec3 = DVec3::new(0.5, 64.0, 0.5);
/// A cow this far ahead stands inside a mob's halved spear reach (1.0 to 2.25 blocks).
const TARGET_DISTANCE: f64 = 1.8;
/// Blocks moved per tick, 5 blocks per second.
const CHARGE_STEP: f64 = 0.25;

fn field(key: &'static str) -> TestWorld {
    init_vanilla_registry();
    init_behaviors();
    init_block_entities();
    init_entities();
    let fixture = fresh_test_world(key);
    let world = &fixture.world;
    for chunk_x in -1..=0 {
        for chunk_z in -1..=0 {
            insert_ready_full_chunk(world, ChunkPos::new(chunk_x, chunk_z));
        }
    }
    for x in -FIELD_HALF_WIDTH..FIELD_HALF_WIDTH {
        for z in -FIELD_HALF_WIDTH..FIELD_HALF_WIDTH {
            assert!(world.set_block(
                BlockPos::new(x, FLOOR_Y, z),
                vanilla_blocks::STONE.default_state(),
                UpdateFlags::UPDATE_CLIENTS
            ));
        }
    }
    fixture
}

fn add<T: Entity + 'static>(world: &Arc<World>, entity: T) -> Arc<T> {
    let entity = Arc::new(entity);
    world
        .try_add_entity(Arc::<T>::clone(&entity))
        .expect("the entity attaches to the loaded chunk");
    entity
}

fn cow(world: &Arc<World>, position: DVec3) -> Arc<CowEntity> {
    add(
        world,
        CowEntity::new(
            &vanilla_entities::COW,
            next_entity_id(),
            position,
            Arc::downgrade(world),
        ),
    )
}

/// A silverfish holding up an iron spear, last moved `step` blocks along +Z.
fn charger(world: &Arc<World>, step: f64) -> Arc<SilverfishEntity> {
    let charger = add(
        world,
        SilverfishEntity::new(
            &vanilla_entities::SILVERFISH,
            next_entity_id(),
            CHARGER_POS - DVec3::new(0.0, 0.0, step),
            Arc::downgrade(world),
        ),
    );
    charger.set_rotation((0.0, 0.0));
    charger.base().compute_known_speed();
    charger
        .try_set_position(CHARGER_POS)
        .expect("the charger moves inside the field");
    charger.base().compute_known_speed();
    charger.with_equipment_slot_mut(EquipmentSlot::MainHand, &mut |stack| {
        *stack = ItemStack::new(&vanilla_items::IRON_SPEAR);
    });
    mob_item_use::start_using_item(charger.as_ref(), InteractionHand::MainHand);
    assert!(charger.living_base().is_using_item());
    charger
}

/// Runs one charge tick right after the spear's delay.
fn charge(world: &World, charger: &Arc<SilverfishEntity>) {
    let spear = ItemStack::new(&vanilla_items::IRON_SPEAR);
    let weapon = spear
        .get(KINETIC_WEAPON)
        .expect("spears are kinetic weapons");
    let shared: SharedEntity = Arc::<SilverfishEntity>::clone(charger);
    let user = LivingEntityRef::new(&shared).expect("silverfish are living");
    let use_duration = ITEM_BEHAVIORS
        .get_behavior(spear.item())
        .get_use_duration(&spear, charger.as_ref());
    let ticks_remaining = use_duration - weapon.delay_ticks();
    damage_entities(
        weapon,
        &spear,
        ticks_remaining,
        user,
        EquipmentSlot::MainHand,
        world,
    );
}

#[test]
fn mob_charge_damage_scales_with_relative_speed() {
    let fixture = field("kinetic_damage_scales");
    let world = &fixture.world;
    let target = cow(world, CHARGER_POS + DVec3::new(0.0, 0.0, TARGET_DISTANCE));
    let charger = charger(world, CHARGE_STEP);
    let max_health = target.get_health();

    charge(world, &charger);

    let spear = ItemStack::new(&vanilla_items::IRON_SPEAR);
    let multiplier = spear
        .get(KINETIC_WEAPON)
        .expect("spears are kinetic weapons")
        .damage_multiplier();
    let base_damage = charger
        .attributes()
        .lock()
        .get_base_value(vanilla_attributes::ATTACK_DAMAGE)
        .expect("silverfish attack") as f32;
    let relative_speed = CHARGE_STEP * 20.0;
    let expected = base_damage + (relative_speed * f64::from(multiplier)).floor() as f32;
    assert_eq!(max_health - target.get_health(), expected);
}

#[test]
fn mob_charge_hits_a_target_again_only_after_the_contact_cooldown() {
    let fixture = field("kinetic_contact_cooldown");
    let world = &fixture.world;
    let target = cow(world, CHARGER_POS + DVec3::new(0.0, 0.0, TARGET_DISTANCE));
    target
        .attributes()
        .lock()
        .set_base_value(vanilla_attributes::MAX_HEALTH, 100.0);
    target.set_health(100.0);
    let charger = charger(world, CHARGE_STEP);
    let cooldown = ItemStack::new(&vanilla_items::IRON_SPEAR)
        .get(KINETIC_WEAPON)
        .expect("spears are kinetic weapons")
        .contact_cooldown_ticks();

    charge(world, &charger);
    let after_first = target.get_health();
    assert!(after_first < 100.0);

    // Clear hurt invulnerability so only the contact cooldown can block the hit.
    target.set_invulnerable_time(0);
    advance_test_game_time_to(world, world.game_time() + i64::from(cooldown) - 1);
    charge(world, &charger);
    assert_eq!(target.get_health(), after_first);

    target.set_invulnerable_time(0);
    advance_test_game_time_to(world, world.game_time() + 1);
    charge(world, &charger);
    assert!(target.get_health() < after_first);
}

#[test]
fn standing_mob_charge_does_not_hit() {
    let fixture = field("kinetic_standing");
    let world = &fixture.world;
    let target = cow(world, CHARGER_POS + DVec3::new(0.0, 0.0, TARGET_DISTANCE));
    let charger = charger(world, 0.0);
    let max_health = target.get_health();

    charge(world, &charger);

    assert_eq!(target.get_health(), max_health);
    assert!(target.velocity().z.abs() < f64::EPSILON);
}

#[test]
fn riding_mob_charges_at_its_vehicle_speed() {
    let fixture = field("kinetic_vehicle_speed");
    let world = &fixture.world;
    let vehicle = cow(world, CHARGER_POS - DVec3::new(0.0, 0.0, 1.0));
    vehicle.base().compute_known_speed();
    vehicle
        .try_set_position(CHARGER_POS)
        .expect("the vehicle moves inside the field");
    vehicle.base().compute_known_speed();
    let rider = charger(world, 0.0);
    let vehicle_entity: SharedEntity = Arc::<CowEntity>::clone(&vehicle);
    assert!(rider.start_riding_with_force(&vehicle_entity, true));

    assert_eq!(motion(rider.as_ref()), vehicle.known_speed() * 20.0);
    assert!(rider.base().known_speed().length() < f64::EPSILON);
}

#[test]
fn spear_hits_skip_invulnerable_targets() {
    let fixture = field("kinetic_invulnerable");
    let world = &fixture.world;
    let jabber = cow(world, CHARGER_POS);
    let target = cow(world, CHARGER_POS + DVec3::new(0.0, 0.0, TARGET_DISTANCE));
    assert!(piercing_can_hit_entity(jabber.as_ref(), target.as_ref()));

    target.set_invulnerable_time(10);
    assert!(!piercing_can_hit_entity(jabber.as_ref(), target.as_ref()));

    target.set_invulnerable_time(0);
    target.set_invulnerable(true);
    assert!(!piercing_can_hit_entity(jabber.as_ref(), target.as_ref()));
}
