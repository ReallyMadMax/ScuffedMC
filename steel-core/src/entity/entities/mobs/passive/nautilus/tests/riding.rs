//! Saddles, armor, riding, the rider's breath and dashing.

use glam::DVec3;
use steel_protocol::packets::game::{PlayerCommandAction, SPlayerCommand};
use steel_registry::item_stack::ItemStack;
use steel_registry::{vanilla_items, vanilla_mob_effects};

use super::super::{AbstractNautilus as _, DASH_COOLDOWN_TICKS};
use super::{IN_WATER, hold, interact, nautilus, sea, shared, spawn_player, tame_nautilus, tick};
use crate::behavior::InteractionResult;
use crate::entity::{AgeableMob, Entity, LivingEntity, Mob, PlayerRideableJumping, SharedEntity};
use crate::inventory::equipment::EquipmentSlot;

#[test]
fn a_tame_adult_takes_a_saddle_and_its_owner_steers_it() {
    let fixture = sea("nautilus_saddle_ride");
    let world = &fixture.world;
    let player = spawn_player(world, "Rider", IN_WATER + DVec3::X);
    let nautilus = tame_nautilus(world, IN_WATER, &player);
    hold(&player, ItemStack::new(&vanilla_items::SADDLE));

    assert_eq!(interact(&player, &nautilus), InteractionResult::Success);
    assert!(nautilus.is_saddled());

    assert_eq!(interact(&player, &nautilus), InteractionResult::Success);
    assert!(nautilus.has_passenger(player.as_ref()));
    assert_eq!(
        nautilus.controlling_passenger().map(|rider| rider.id()),
        Some(player.id())
    );
}

#[test]
fn an_unsaddled_tame_nautilus_carries_its_rider_without_being_steered() {
    let fixture = sea("nautilus_unsaddled_ride");
    let world = &fixture.world;
    let player = spawn_player(world, "Passenger", IN_WATER + DVec3::X);
    let nautilus = tame_nautilus(world, IN_WATER, &player);

    assert_eq!(interact(&player, &nautilus), InteractionResult::Success);

    assert!(nautilus.has_passenger(player.as_ref()));
    assert!(nautilus.controlling_passenger().is_none());
    assert!(!nautilus.can_jump(), "only a saddled nautilus dashes");
}

#[test]
fn wild_and_baby_nautiluses_cannot_wear_saddles_or_armor() {
    let fixture = sea("nautilus_no_saddle");
    let world = &fixture.world;
    let player = spawn_player(world, "Saddler", IN_WATER + DVec3::X);
    let wild = nautilus(world, IN_WATER);
    let baby = tame_nautilus(world, IN_WATER + DVec3::Z, &player);
    baby.set_baby(true);

    for nautilus in [&wild, &baby] {
        assert!(!nautilus.can_use_slot(EquipmentSlot::Saddle));
        assert!(!nautilus.can_use_slot(EquipmentSlot::Body));
        hold(&player, ItemStack::new(&vanilla_items::SADDLE));
        let _ = interact(&player, nautilus);
        assert!(!nautilus.is_saddled());
    }
}

#[test]
fn a_tame_adult_wears_nautilus_armor() {
    let fixture = sea("nautilus_armor");
    let world = &fixture.world;
    let player = spawn_player(world, "Armorer", IN_WATER + DVec3::X);
    let nautilus = tame_nautilus(world, IN_WATER, &player);
    hold(&player, ItemStack::new(&vanilla_items::IRON_NAUTILUS_ARMOR));

    assert_eq!(interact(&player, &nautilus), InteractionResult::Success);

    assert!(nautilus.is_wearing_body_armor());
    assert!(nautilus.can_dispenser_equip_into_slot(EquipmentSlot::Body));
    assert!(nautilus.can_dispenser_equip_into_slot(EquipmentSlot::Saddle));
}

#[test]
fn its_rider_breathes_underwater() {
    let fixture = sea("nautilus_breath");
    let world = &fixture.world;
    let player = spawn_player(world, "Diver", IN_WATER + DVec3::X);
    let nautilus = tame_nautilus(world, IN_WATER, &player);
    assert_eq!(interact(&player, &nautilus), InteractionResult::Success);

    tick(world, &[&shared(&nautilus)]);

    assert!(player.has_mob_effect(vanilla_mob_effects::BREATH_OF_THE_NAUTILUS));
}

#[test]
fn a_saddled_nautilus_dashes_when_its_rider_jumps_then_recharges() {
    let fixture = sea("nautilus_dash");
    let world = &fixture.world;
    let player = spawn_player(world, "Dasher", IN_WATER + DVec3::X);
    let nautilus = tame_nautilus(world, IN_WATER, &player);
    hold(&player, ItemStack::new(&vanilla_items::SADDLE));
    assert_eq!(interact(&player, &nautilus), InteractionResult::Success);
    assert_eq!(interact(&player, &nautilus), InteractionResult::Success);
    assert!(nautilus.can_jump());
    let entity: SharedEntity = shared(&nautilus);
    tick(world, &[&entity]);

    player.handle_player_command(SPlayerCommand {
        entity_id: player.id(),
        action: PlayerCommandAction::StartRidingJump,
        data: 80,
    });

    assert!(nautilus.is_dashing());
    assert_eq!(nautilus.jump_cooldown(), DASH_COOLDOWN_TICKS);
    let mut stopped_dashing_at = None;
    for elapsed in 1..=DASH_COOLDOWN_TICKS {
        tick(world, &[&entity]);
        if stopped_dashing_at.is_none() && !nautilus.is_dashing() {
            stopped_dashing_at = Some(elapsed);
        }
    }
    assert_eq!(
        stopped_dashing_at,
        Some(7),
        "a dash lasts until the cooldown drops below 35"
    );
    assert_eq!(nautilus.jump_cooldown(), 0, "ready again");
}

#[test]
fn a_rider_jump_without_charge_does_nothing() {
    let fixture = sea("nautilus_dash_uncharged");
    let world = &fixture.world;
    let player = spawn_player(world, "Tapper", IN_WATER + DVec3::X);
    let nautilus = tame_nautilus(world, IN_WATER, &player);
    hold(&player, ItemStack::new(&vanilla_items::SADDLE));
    assert_eq!(interact(&player, &nautilus), InteractionResult::Success);
    assert_eq!(interact(&player, &nautilus), InteractionResult::Success);

    player.handle_player_command(SPlayerCommand {
        entity_id: player.id(),
        action: PlayerCommandAction::StartRidingJump,
        data: 0,
    });

    assert!(!nautilus.is_dashing());
}

#[test]
fn sneaking_or_a_fish_in_hand_does_not_mount() {
    let fixture = sea("nautilus_no_mount");
    let world = &fixture.world;
    let player = spawn_player(world, "Sneaker", IN_WATER + DVec3::X);
    let nautilus = tame_nautilus(world, IN_WATER, &player);
    hold(&player, ItemStack::new(&vanilla_items::COD));

    let _ = interact(&player, &nautilus);

    assert!(!nautilus.has_passenger(player.as_ref()));
}

#[test]
fn babies_are_half_size() {
    let fixture = sea("nautilus_baby_size");
    let world = &fixture.world;
    let nautilus = nautilus(world, IN_WATER);
    let adult = nautilus.bounding_box();

    nautilus.set_baby(true);

    let baby = nautilus.bounding_box();
    assert!(AgeableMob::is_baby(nautilus.as_ref()));
    assert!((baby.width() * 2.0 - adult.width()).abs() < 1.0e-6);
    assert!((baby.height() * 2.0 - adult.height()).abs() < 1.0e-6);
}
