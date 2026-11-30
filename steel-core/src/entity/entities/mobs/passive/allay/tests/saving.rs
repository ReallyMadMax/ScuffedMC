//! Saving and loading.

use std::sync::Arc;

use simdnbt::owned::{NbtCompound, NbtList};
use steel_registry::item_stack::ItemStack;
use steel_registry::{vanilla_entities, vanilla_items};
use steel_utils::{BlockPos, GlobalPos};
use uuid::Uuid;

use super::super::{AllayAi, AllayEntity};
use super::{ALLAY_START, allay, floor, load, load_persistent, save, stack};
use crate::entity::ai::brain::memory;
use crate::entity::{LivingEntity, next_entity_id};

#[test]
fn inventory_cooldown_and_liked_targets_survive_saving() {
    let fixture = floor("allay_saving");
    let world = &fixture.world;
    let original = allay(world, ALLAY_START);
    let liked_player = Uuid::from_u128(0x1234_5678_9abc_def0_1234_5678_9abc_def0);
    let note_block = BlockPos::new(3, 64, 5);
    original
        .living_base()
        .brain()
        .set_memory(&memory::LIKED_PLAYER, liked_player);
    AllayAi::hear_noteblock(&original, world, note_block);
    original
        .living_base()
        .brain()
        .set_memory(&memory::ITEM_PICKUP_COOLDOWN_TICKS, 17);
    let _ = original
        .inventory
        .lock()
        .add_item(&stack(&vanilla_items::DIAMOND, 9));
    original.set_duplication_cooldown(1234);
    let mut saved = save(&original);
    let mut living = NbtCompound::new();
    original.save_persistent_living_data(&mut living);
    for (key, value) in living.iter() {
        saved.insert(key.to_str().into_owned(), value.clone());
    }

    let loaded = Arc::new(AllayEntity::new(
        &vanilla_entities::ALLAY,
        next_entity_id(),
        ALLAY_START,
        Arc::downgrade(world),
    ));
    load(loaded.as_ref(), &saved);
    load_persistent(loaded.as_ref(), &saved);

    let carried = loaded.inventory_items();
    assert_eq!(carried.len(), 1);
    assert!(ItemStack::matches(
        &carried[0],
        &stack(&vanilla_items::DIAMOND, 9)
    ));
    assert_eq!(loaded.duplication_cooldown(), 1234);
    assert!(!loaded.can_duplicate());
    let brain = loaded.living_base().brain();
    assert_eq!(brain.get_memory(&memory::LIKED_PLAYER), Some(liked_player));
    assert_eq!(
        brain.get_memory(&memory::LIKED_NOTEBLOCK_POSITION),
        Some(GlobalPos::new(world.key.clone(), note_block))
    );
    assert_eq!(
        brain.get_memory(&memory::LIKED_NOTEBLOCK_COOLDOWN_TICKS),
        Some(super::super::ai::TIME_TO_FORGET_NOTEBLOCK)
    );
    assert_eq!(
        brain.get_memory(&memory::ITEM_PICKUP_COOLDOWN_TICKS),
        Some(17)
    );
    assert!(
        saved.compound("listener").is_some(),
        "the vibration data is saved"
    );
}

#[test]
fn a_fresh_allay_saves_an_empty_inventory_and_no_cooldown() {
    let fixture = floor("allay_saving_defaults");
    let world = &fixture.world;
    let saved = save(&allay(world, ALLAY_START));

    assert_eq!(saved.long("DuplicationCooldown"), Some(0));
    assert!(matches!(saved.list("Inventory"), Some(NbtList::Empty)));
}
