//! Camel husks: the camel's despawning, rabbit-foot eating, mob-steered undead kin.

use std::sync::Arc;

use glam::DVec3;
use steel_registry::item_stack::ItemStack;
use steel_registry::{vanilla_entities, vanilla_items};
use steel_utils::types::InteractionHand;

use super::{desert, on_floor, spawn_player};
use crate::entity::entities::CamelHuskEntity;
use crate::entity::{
    AbstractHorse as _, AgeableMob as _, Animal as _, ENTITIES, Mob as _, SharedEntity,
    next_entity_id,
};
use crate::world::World;

fn spawn_camel_husk(world: &Arc<World>, position: DVec3) -> Arc<CamelHuskEntity> {
    let camel_husk = Arc::new(CamelHuskEntity::new(
        &vanilla_entities::CAMEL_HUSK,
        next_entity_id(),
        position,
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<CamelHuskEntity>::clone(&camel_husk))
        .expect("the camel husk attaches to the loaded chunk");
    camel_husk
}

#[test]
fn camel_husks_eat_rabbit_feet_not_cactus() {
    let fixture = desert("camel_husk_food");
    let camel_husk = spawn_camel_husk(&fixture.world, on_floor(0, 0));

    assert!(camel_husk.is_food(&ItemStack::new(&vanilla_items::RABBIT_FOOT)));
    assert!(!camel_husk.is_food(&ItemStack::new(&vanilla_items::CACTUS)));
}

#[test]
fn camel_husks_never_breed_or_grow_up() {
    let fixture = desert("camel_husk_breeding");
    let world = &fixture.world;
    let camel_husk = spawn_camel_husk(world, on_floor(0, 0));
    let other = spawn_camel_husk(world, on_floor(4, 0));
    let player = spawn_player(world, "Keeper", on_floor(0, 3));
    player.inventory.lock().set_item_in_hand(
        InteractionHand::MainHand,
        ItemStack::with_count(&vanilla_items::RABBIT_FOOT, 3),
    );

    player.interact_on(camel_husk.as_ref(), InteractionHand::MainHand, DVec3::ZERO);
    camel_husk.set_age(-24_000);

    assert!(!camel_husk.is_in_love(), "vanilla `canFallInLove` is false");
    assert!(!camel_husk.can_mate(other.as_ref()));
    assert!(!camel_husk.is_baby(), "vanilla `canBeABaby` is false");
}

#[test]
fn camel_husks_despawn_until_a_player_touches_them() {
    let fixture = desert("camel_husk_persistence");
    let world = &fixture.world;
    let camel_husk = spawn_camel_husk(world, on_floor(0, 0));
    let player = spawn_player(world, "Keeper", on_floor(0, 3));

    assert!(camel_husk.remove_when_far_away(0.0));
    assert!(!camel_husk.is_persistence_required());

    player.interact_on(camel_husk.as_ref(), InteractionHand::MainHand, DVec3::ZERO);

    assert!(camel_husk.is_persistence_required());
}

#[test]
fn a_mob_rider_steers_a_camel_husk_and_keeps_it_off_leads() {
    let fixture = desert("camel_husk_mob_rider");
    let world = &fixture.world;
    let camel_husk = spawn_camel_husk(world, on_floor(0, 0));
    assert!(!camel_husk.is_mob_controlled());
    assert!(camel_husk.mob_can_be_leashed());

    let husk = ENTITIES
        .create(
            &vanilla_entities::HUSK,
            on_floor(0, 0),
            Arc::downgrade(world),
        )
        .expect("husks have a factory");
    world
        .try_add_entity(Arc::clone(&husk))
        .expect("the husk attaches to the loaded chunk");
    let vehicle: SharedEntity = Arc::<CamelHuskEntity>::clone(&camel_husk);
    assert!(husk.start_riding(&vehicle));

    assert!(camel_husk.is_mob_controlled());
    assert!(!camel_husk.mob_can_be_leashed());
}

#[test]
fn camel_husks_charge_four_times_as_fast() {
    let fixture = desert("camel_husk_charge");
    let camel_husk = spawn_camel_husk(&fixture.world, on_floor(0, 0));

    assert_eq!(camel_husk.charge_speed_modifier(), 4.0);
}
