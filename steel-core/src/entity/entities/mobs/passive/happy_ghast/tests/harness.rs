use steel_registry::item_stack::ItemStack;
use steel_registry::{sound_events, vanilla_entities, vanilla_items};

use super::{SKY, hold, interact, sky, spawn_ghast, spawn_player};
use crate::entity::{Entity, LivingEntity, Mob};
use crate::inventory::equipment::EquipmentSlot;
use steel_utils::types::InteractionHand;

#[test]
fn a_harness_in_hand_is_equipped_and_shears_take_it_off() {
    let fixture = sky("happy_ghast_harness");
    let world = &fixture.world;
    let ghast = spawn_ghast(world, SKY, false);
    let player = spawn_player(world, "Rider", SKY);
    hold(&player, ItemStack::new(&vanilla_items::WHITE_HARNESS));

    assert!(interact(&player, &ghast).consumes_action());

    assert!(ghast.is_wearing_body_armor());
    assert!(
        ghast
            .living_base()
            .equipment()
            .lock()
            .get_ref(EquipmentSlot::Body)
            .is(&vanilla_items::WHITE_HARNESS)
    );
    assert!(
        player
            .inventory
            .lock()
            .get_item_in_hand(InteractionHand::MainHand)
            .is_empty()
    );
    assert!(!player.is_passenger(), "equipping does not mount");

    hold(&player, ItemStack::new(&vanilla_items::SHEARS));
    assert!(interact(&player, &ghast).consumes_action());
    assert!(!ghast.is_wearing_body_armor());
    let dropped = world
        .get_entities_in_aabb_matching(&ghast.bounding_box().inflate(4.0), |entity| {
            entity.entity_type() == &vanilla_entities::ITEM
        });
    assert_eq!(dropped.len(), 1, "the harness drops");
}

#[test]
fn ghastlings_cannot_wear_a_harness() {
    let fixture = sky("happy_ghast_baby_harness");
    let world = &fixture.world;
    let ghastling = spawn_ghast(world, SKY, true);
    let player = spawn_player(world, "Rider", SKY);
    hold(&player, ItemStack::new(&vanilla_items::WHITE_HARNESS));

    interact(&player, &ghastling);

    assert!(!ghastling.is_wearing_body_armor());
}

#[test]
fn the_harness_sounds_come_from_vanilla_data() {
    let fixture = sky("happy_ghast_harness_sound");
    let ghast = spawn_ghast(&fixture.world, SKY, false);
    let harness = ItemStack::new(&vanilla_items::WHITE_HARNESS);

    assert_eq!(
        LivingEntity::equip_sound(ghast.as_ref(), EquipmentSlot::Body, &harness)
            .map(|sound| sound.key.clone()),
        Some(sound_events::ENTITY_HAPPY_GHAST_EQUIP.key.clone())
    );
    assert!(ghast.can_shear_equipment(&spawn_player(&fixture.world, "Shearer", SKY)));
}
