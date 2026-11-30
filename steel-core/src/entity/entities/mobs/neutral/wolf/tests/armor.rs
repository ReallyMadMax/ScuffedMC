//! Wolf armor: fitting, absorbing damage, cracking, mending and shearing.

use std::sync::Arc;

use steel_registry::item_stack::ItemStack;
use steel_registry::packets::play::C_LEVEL_PARTICLES;
use steel_registry::{vanilla_biomes, vanilla_damage_types, vanilla_items};
use steel_utils::types::InteractionHand;

use super::{
    count_packets, held, hold, meadow, on_floor, recorded_player, spawn_player, tamed_wolf,
};
use crate::behavior::InteractionResult;
use crate::entity::damage::DamageSource;
use crate::entity::entities::WolfEntity;
use crate::entity::{Entity, LivingEntity, Mob, TamableAnimal};
use crate::inventory::equipment::EquipmentSlot;
use crate::player::Player;
use crate::world::World;

/// Vanilla wolf armor's `max_damage`.
const WOLF_ARMOR_DURABILITY: i32 = 64;

fn interact(wolf: &WolfEntity, player: &Player) -> InteractionResult {
    Mob::mob_interact(wolf, player, InteractionHand::MainHand)
}

fn body(wolf: &WolfEntity) -> ItemStack {
    let mut body = ItemStack::empty();
    wolf.with_equipment_slot(EquipmentSlot::Body, &mut |item| {
        body = item.copy_with_count(item.count());
    });
    body
}

fn wear_damaged_armor(wolf: &WolfEntity, damage: i32) {
    let mut armor = ItemStack::new(&vanilla_items::WOLF_ARMOR);
    armor.set_damage_value(damage);
    wolf.living_base()
        .equipment()
        .lock()
        .set(EquipmentSlot::Body, armor);
}

fn mob_attack(world: &Arc<World>, wolf: &WolfEntity, amount: f32) {
    let attacker = super::wolf(world, on_floor(-3, -3));
    assert!(wolf.hurt_server(
        world,
        &DamageSource::direct(&vanilla_damage_types::MOB_ATTACK, attacker),
        amount
    ));
}

#[test]
fn only_the_owner_fits_armor_and_only_on_a_grown_wolf_without_any() {
    let fixture = meadow("wolf_armor_fit", &vanilla_biomes::FOREST);
    let world = &fixture.world;
    let owner = spawn_player(world, "Owner", on_floor(0, 0));
    let stranger = spawn_player(world, "Stranger", on_floor(0, 3));
    let wolf = tamed_wolf(world, on_floor(2, 0), &owner);
    let pup = tamed_wolf(world, on_floor(3, 0), &owner);
    pup.set_baby(true);

    hold(&stranger, &vanilla_items::WOLF_ARMOR, 1);
    let _ = interact(&wolf, &stranger);
    assert!(body(&wolf).is_empty(), "a stranger cannot fit armor");

    hold(&owner, &vanilla_items::WOLF_ARMOR, 2);
    let _ = interact(&pup, &owner);
    assert!(body(&pup).is_empty(), "a pup wears no armor");
    assert_eq!(interact(&wolf, &owner), InteractionResult::Success);
    assert!(body(&wolf).is(&vanilla_items::WOLF_ARMOR));
    assert_eq!(held(&owner).count(), 1);
    let _ = interact(&wolf, &owner);
    assert_eq!(held(&owner).count(), 1, "a wolf wears one armor");
    assert!(wolf.is_persistence_required());
}

#[test]
fn armor_takes_the_damage_instead_of_the_wolf_unless_the_damage_bypasses_it() {
    let fixture = meadow("wolf_armor_absorb", &vanilla_biomes::FOREST);
    let world = &fixture.world;
    let owner = spawn_player(world, "Owner", on_floor(0, 0));
    let wolf = tamed_wolf(world, on_floor(2, 0), &owner);
    wear_damaged_armor(&wolf, 0);
    let health = wolf.get_health();

    mob_attack(world, &wolf, 2.5);
    assert_eq!(wolf.get_health(), health, "the armor took the bite");
    assert_eq!(body(&wolf).get_damage_value(), 3, "rounded up");

    wolf.set_invulnerable_time(0);
    assert!(wolf.hurt_server(
        world,
        &DamageSource::environment(&vanilla_damage_types::STARVE),
        2.0
    ));
    assert_eq!(wolf.get_health(), health - 2.0, "starving bypasses armor");
    assert_eq!(body(&wolf).get_damage_value(), 3);
}

#[test]
fn armor_worn_out_breaks_off() {
    let fixture = meadow("wolf_armor_breaks", &vanilla_biomes::FOREST);
    let world = &fixture.world;
    let owner = spawn_player(world, "Owner", on_floor(0, 0));
    let wolf = tamed_wolf(world, on_floor(2, 0), &owner);
    wear_damaged_armor(&wolf, WOLF_ARMOR_DURABILITY - 1);

    mob_attack(world, &wolf, 4.0);
    assert!(body(&wolf).is_empty());
}

#[test]
fn armor_cracks_with_shards_only_when_it_looks_more_worn() {
    let fixture = meadow("wolf_armor_cracks", &vanilla_biomes::FOREST);
    let world = &fixture.world;
    let (owner, packets) = recorded_player(world, "Owner", on_floor(0, 0));
    let wolf = tamed_wolf(world, on_floor(2, 0), &owner);
    wear_damaged_armor(&wolf, 0);

    mob_attack(world, &wolf, 1.0);
    assert_eq!(
        count_packets(&packets, C_LEVEL_PARTICLES),
        0,
        "63/64 still looks whole"
    );
    wolf.set_invulnerable_time(0);
    mob_attack(world, &wolf, 3.0);
    assert_eq!(
        count_packets(&packets, C_LEVEL_PARTICLES),
        1,
        "60/64 is below the first crack fraction"
    );
}

#[test]
fn a_scute_mends_a_sitting_wolfs_armor_by_an_eighth_and_otherwise_sits_it_down() {
    let fixture = meadow("wolf_armor_repair", &vanilla_biomes::FOREST);
    let world = &fixture.world;
    let owner = spawn_player(world, "Owner", on_floor(0, 0));
    let wolf = tamed_wolf(world, on_floor(2, 0), &owner);
    wear_damaged_armor(&wolf, 20);
    hold(&owner, &vanilla_items::ARMADILLO_SCUTE, 3);

    let _ = interact(&wolf, &owner);
    assert_eq!(
        body(&wolf).get_damage_value(),
        20,
        "a standing wolf sits instead"
    );
    assert!(wolf.is_ordered_to_sit());

    wolf.set_in_sitting_pose(true);
    assert_eq!(interact(&wolf, &owner), InteractionResult::Success);
    assert_eq!(body(&wolf).get_damage_value(), 12, "an eighth of 64 mended");
    assert_eq!(held(&owner).count(), 2, "sitting down took no scute");
}

#[test]
fn only_the_owner_shears_off_the_armor() {
    let fixture = meadow("wolf_armor_shears", &vanilla_biomes::FOREST);
    let world = &fixture.world;
    let owner = spawn_player(world, "Owner", on_floor(0, 0));
    let stranger = spawn_player(world, "Stranger", on_floor(0, 3));
    let wolf = tamed_wolf(world, on_floor(2, 0), &owner);
    wear_damaged_armor(&wolf, 0);
    hold(&stranger, &vanilla_items::SHEARS, 1);
    hold(&owner, &vanilla_items::SHEARS, 1);

    assert!(!wolf.attempt_to_shear_equipment(&stranger, InteractionHand::MainHand));
    assert!(body(&wolf).is(&vanilla_items::WOLF_ARMOR));
    assert!(wolf.attempt_to_shear_equipment(&owner, InteractionHand::MainHand));
    assert!(body(&wolf).is_empty());
    assert!(wolf.is_tame());
}

#[test]
fn only_the_armors_repair_material_mends_it() {
    let fixture = meadow("wolf_armor_wrong_repair", &vanilla_biomes::FOREST);
    let world = &fixture.world;
    let owner = spawn_player(world, "Owner", on_floor(0, 0));
    let wolf = tamed_wolf(world, on_floor(2, 0), &owner);
    wear_damaged_armor(&wolf, 20);
    wolf.set_in_sitting_pose(true);
    hold(&owner, &vanilla_items::STICK, 1);

    let _ = interact(&wolf, &owner);

    assert_eq!(body(&wolf).get_damage_value(), 20);
    assert_eq!(held(&owner).count(), 1);
}
