use std::io::Cursor;
use std::sync::Weak;

use glam::DVec3;
use simdnbt::borrow::read_compound as read_borrowed_compound;
use simdnbt::owned::NbtCompound;
use steel_registry::item_stack::ItemStack;
use steel_registry::{init_vanilla_registry, vanilla_entities, vanilla_items};

use super::super::HappyGhastEntity;
use super::is_baby;
use crate::entity::ai::navigation::NavigationType;
use crate::entity::{AgeableMob, Entity, LivingEntity, Mob};
use crate::inventory::equipment::EquipmentSlot;

const STILL_TIMEOUT: i32 = 7;

fn round_trip(ghast: &HappyGhastEntity) -> HappyGhastEntity {
    let mut nbt = NbtCompound::new();
    ghast.save_additional(&mut nbt);
    let mut bytes = Vec::new();
    nbt.write(&mut bytes);
    let borrowed = read_borrowed_compound(&mut Cursor::new(&bytes))
        .unwrap_or_else(|error| panic!("test nbt should reborrow: {error}"));
    let loaded = HappyGhastEntity::new(&vanilla_entities::HAPPY_GHAST, 2, DVec3::ZERO, Weak::new());
    loaded.load_additional((&borrowed).into());
    loaded
}

#[test]
fn still_timeout_and_harness_survive_saving() {
    init_vanilla_registry();
    let ghast = HappyGhastEntity::new(&vanilla_entities::HAPPY_GHAST, 1, DVec3::ZERO, Weak::new());
    ghast.living_base().equipment().lock().set(
        EquipmentSlot::Body,
        ItemStack::new(&vanilla_items::WHITE_HARNESS),
    );
    ghast.set_server_still_timeout(STILL_TIMEOUT);

    let mut nbt = NbtCompound::new();
    ghast.save_additional(&mut nbt);
    assert_eq!(nbt.int("still_timeout"), Some(STILL_TIMEOUT));

    let loaded = round_trip(&ghast);
    assert_eq!(loaded.server_still_timeout(), STILL_TIMEOUT);
    assert!(loaded.stays_still());
    assert!(loaded.is_wearing_body_armor());
}

#[test]
fn saved_ghastlings_load_as_ghastlings() {
    init_vanilla_registry();
    let ghastling =
        HappyGhastEntity::new(&vanilla_entities::HAPPY_GHAST, 1, DVec3::ZERO, Weak::new());
    ghastling.set_baby(true);

    let loaded = round_trip(&ghastling);

    assert!(is_baby(&loaded));
    assert_eq!(loaded.get_age(), ghastling.get_age());
    assert_eq!(
        loaded.mob_base().navigation().lock().navigation_type(),
        NavigationType::BabyFlying
    );
    assert!(
        loaded
            .mob_base()
            .goal_selector()
            .lock()
            .available_goal_priorities()
            .is_empty()
    );
}
