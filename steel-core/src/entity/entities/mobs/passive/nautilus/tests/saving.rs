//! Saving and loading.

use crate::entity::OwnableEntity as _;
use std::sync::Arc;

use glam::DVec3;
use simdnbt::owned::NbtCompound;
use steel_registry::item_stack::ItemStack;
use steel_registry::{vanilla_entities, vanilla_items};

use super::super::NautilusEntity;
use super::{
    IN_WATER, hold, interact, load, load_persistent, nautilus, sea, spawn_player, tame_nautilus,
};
use crate::behavior::InteractionResult;
use crate::entity::ai::brain::memory;
use crate::entity::{AgeableMob, Entity, LivingEntity, Mob, TamableAnimal, next_entity_id};
use crate::world::World;

fn reload(world: &Arc<World>, original: &NautilusEntity) -> Arc<NautilusEntity> {
    let mut saved = NbtCompound::new();
    original.save_additional(&mut saved);
    let mut living = NbtCompound::new();
    original.save_persistent_living_data(&mut living);
    for (key, value) in living.iter() {
        saved.insert(key.to_str().into_owned(), value.clone());
    }
    let loaded = Arc::new(NautilusEntity::new(
        &vanilla_entities::NAUTILUS,
        next_entity_id(),
        IN_WATER,
        Arc::downgrade(world),
    ));
    load(loaded.as_ref(), &saved);
    load_persistent(loaded.as_ref(), &saved);
    loaded
}

#[test]
fn owner_age_saddle_and_cooldowns_survive_saving() {
    let fixture = sea("nautilus_saving");
    let world = &fixture.world;
    let player = spawn_player(world, "Archivist", IN_WATER + DVec3::X);
    let original = tame_nautilus(world, IN_WATER, &player);
    hold(&player, ItemStack::new(&vanilla_items::SADDLE));
    assert_eq!(interact(&player, &original), InteractionResult::Success);
    original.set_ordered_to_sit(true);
    let brain = original.living_base().brain();
    brain.set_memory(&memory::ATTACK_TARGET_COOLDOWN, 1234);
    brain.set_memory(&memory::CHARGE_COOLDOWN_TICKS, 12);

    let loaded = reload(world, &original);

    assert!(loaded.is_tame());
    assert_eq!(
        loaded.owner_reference().map(|owner| owner.uuid()),
        Some(player.uuid())
    );
    assert!(loaded.is_ordered_to_sit());
    assert!(loaded.is_in_sitting_pose());
    assert!(loaded.is_saddled());
    let brain = loaded.living_base().brain();
    assert_eq!(
        brain.get_memory(&memory::ATTACK_TARGET_COOLDOWN),
        Some(1234)
    );
    assert_eq!(brain.get_memory(&memory::CHARGE_COOLDOWN_TICKS), Some(12));
}

#[test]
fn a_wild_baby_reloads_wild_and_young() {
    let fixture = sea("nautilus_saving_wild");
    let world = &fixture.world;
    let original = nautilus(world, IN_WATER);
    original.set_baby(true);

    let loaded = reload(world, &original);

    assert!(!loaded.is_tame());
    assert_eq!(loaded.owner_reference().map(|owner| owner.uuid()), None);
    assert!(AgeableMob::is_baby(loaded.as_ref()));
    let _ = loaded.is_persistence_required();
}
