//! Shearing the pumpkin off, and saving whether it is on.

use std::io::Cursor;
use std::sync::{Arc, Weak};

use glam::DVec3;
use simdnbt::borrow::read_compound as read_borrowed_compound;
use simdnbt::owned::NbtCompound;
use steel_registry::item_stack::ItemStack;
use steel_registry::{vanilla_entities, vanilla_items};
use steel_utils::types::InteractionHand;
use steel_utils::{Downcast as _, WorldAabb};

use super::super::SnowGolemEntity;
use super::{field, init, on_floor, spawn_golem};
use crate::behavior::InteractionResult;
use crate::entity::entities::ItemEntity;
use crate::entity::{Entity, LivingEntity, next_entity_id};
use crate::player::{Player, ResetReason};
use crate::test_support::TestPlayerBuilder;
use crate::world::World;

const SEARCH_SIZE: f64 = 6.0;

fn spawn_player(world: &Arc<World>) -> Arc<Player> {
    let player = TestPlayerBuilder::new(Arc::clone(world), "Shepherd", next_entity_id()).build();
    player.set_client_loaded(true);
    assert!(player.try_set_position(on_floor(8.5, 10.5)).is_ok());
    assert!(world.add_player(Arc::clone(&player), ResetReason::InitialJoin));
    player
}

fn held(player: &Player) -> ItemStack {
    player
        .inventory
        .lock()
        .get_item_in_hand(InteractionHand::MainHand)
        .clone()
}

fn dropped_pumpkins(world: &World, around: DVec3) -> usize {
    world
        .get_entities_in_aabb_matching(
            &WorldAabb::of_size(around, SEARCH_SIZE, SEARCH_SIZE, SEARCH_SIZE),
            |entity| {
                entity
                    .downcast_ref::<ItemEntity>()
                    .is_some_and(|item| item.get_item().is(&vanilla_items::CARVED_PUMPKIN))
            },
        )
        .len()
}

#[test]
fn shears_take_the_pumpkin_off_once() {
    let fixture = field("snow_golem_shearing");
    let world = &fixture.world;
    let golem = spawn_golem(world, on_floor(8.5, 8.5));
    let player = spawn_player(world);
    player.inventory.lock().set_item_in_hand(
        InteractionHand::MainHand,
        ItemStack::new(&vanilla_items::SHEARS),
    );
    assert!(golem.has_pumpkin());

    assert_eq!(
        player.interact_on(golem.as_ref(), InteractionHand::MainHand, DVec3::ZERO),
        InteractionResult::Success
    );
    assert!(!golem.has_pumpkin());
    assert_eq!(dropped_pumpkins(world, golem.position()), 1);
    assert_eq!(held(&player).get_damage_value(), 1, "the shears wear");

    assert_eq!(
        player.interact_on(golem.as_ref(), InteractionHand::MainHand, DVec3::ZERO),
        InteractionResult::Pass,
        "a bare head has nothing left to shear"
    );
    assert_eq!(dropped_pumpkins(world, golem.position()), 1);
}

fn reload(nbt: &NbtCompound) -> SnowGolemEntity {
    let mut bytes = Vec::new();
    nbt.write(&mut bytes);
    let borrowed = read_borrowed_compound(&mut Cursor::new(&bytes))
        .unwrap_or_else(|error| panic!("test nbt should reborrow: {error}"));
    let loaded = SnowGolemEntity::new(&vanilla_entities::SNOW_GOLEM, 2, DVec3::ZERO, Weak::new());
    loaded.load_persistent_living_data((&borrowed).into());
    loaded.load_additional((&borrowed).into());
    loaded
}

#[test]
fn whether_it_wears_a_pumpkin_survives_saving() {
    init();
    for pumpkin in [true, false] {
        let golem =
            SnowGolemEntity::new(&vanilla_entities::SNOW_GOLEM, 1, DVec3::ZERO, Weak::new());
        golem.set_pumpkin(pumpkin);
        let mut nbt = NbtCompound::new();
        golem.save_persistent_living_data(&mut nbt);
        golem.save_additional(&mut nbt);

        assert_eq!(nbt.byte("Pumpkin"), Some(i8::from(pumpkin)));
        assert_eq!(reload(&nbt).has_pumpkin(), pumpkin);
    }
    assert!(
        reload(&NbtCompound::new()).has_pumpkin(),
        "a golem saved without the key wears one"
    );
}
