use std::sync::Arc;

use glam::DVec3;
use steel_registry::item_stack::ItemStack;
use steel_registry::vanilla_items;

use super::super::goals::tempt_goal;
use super::{SKY, hold, sky, spawn_ghast, spawn_player};
use crate::entity::ai::control::MoveControlOperation;
use crate::entity::ai::goal::Goal;
use crate::entity::{LivingEntity, Mob, SharedEntity};
use crate::inventory::equipment::EquipmentSlot;

/// Within the tempt range, past the goal's seven-block stop distance.
const PLAYER_OFFSET: DVec3 = DVec3::new(12.0, 0.0, 0.0);

#[test]
fn harnesses_tempt_unharnessed_adults_and_steer_their_move_control() {
    let fixture = sky("happy_ghast_tempt");
    let world = &fixture.world;
    let ghast = spawn_ghast(world, SKY, false);
    let entity: SharedEntity = Arc::<super::super::HappyGhastEntity>::clone(&ghast);
    let player = spawn_player(world, "Tempter", SKY + PLAYER_OFFSET);
    let mut goal = tempt_goal();

    hold(&player, ItemStack::new(&vanilla_items::STICK));
    assert!(!goal.can_use(ghast.as_ref()), "only tempt items tempt");

    hold(&player, ItemStack::new(&vanilla_items::WHITE_HARNESS));
    assert!(goal.can_use(ghast.as_ref()));
    goal.start(ghast.as_ref());
    goal.tick(ghast.as_ref(), &entity);

    let move_control = ghast.mob_base().controls().lock().move_control;
    assert_eq!(move_control.operation(), MoveControlOperation::MoveTo);
    let wanted = move_control.wanted_position();
    assert!(
        wanted.x >= SKY.x && wanted.x <= SKY.x + PLAYER_OFFSET.x,
        "steers somewhere between it and the player: {wanted}"
    );
    assert!(
        ghast.mob_base().navigation().lock().is_done(),
        "it steers directly, without a path"
    );

    ghast.living_base().equipment().lock().set(
        EquipmentSlot::Body,
        ItemStack::new(&vanilla_items::WHITE_HARNESS),
    );
    let mut goal = tempt_goal();
    assert!(
        !goal.can_use(ghast.as_ref()),
        "a harnessed ghast ignores harnesses"
    );
    hold(&player, ItemStack::new(&vanilla_items::SNOWBALL));
    assert!(goal.can_use(ghast.as_ref()), "but follows food");
}
