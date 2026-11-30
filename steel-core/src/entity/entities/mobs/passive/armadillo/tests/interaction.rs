//! Brushing, feeding, the scute timer and the dispenser's brush.

use std::sync::Arc;

use simdnbt::owned::NbtCompound;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::{BlockStateProperties, Direction};
use steel_registry::entity_data::ArmadilloState;
use steel_registry::item_stack::ItemStack;
use steel_registry::{vanilla_blocks, vanilla_items};
use steel_utils::types::{InteractionHand, UpdateFlags};
use steel_utils::{BlockPos, Downcast as _};

use super::{
    FLOOR_Y, field, held, hold, items_near, load, on_floor, spawn_armadillo, spawn_player, tick,
};
use crate::behavior::InteractionResult;
use crate::behavior::dispense::{BlockSource, DISPENSE_BEHAVIORS};
use crate::block_entity::entities::DispenserBlockEntity;
use crate::entity::{AgeableMob, Animal, Entity, Mob};
use crate::world::World;

/// Vanilla `mobInteract` and the dispenser behavior wear a brush down this much per scute.
const BRUSH_DAMAGE: i32 = 16;
const SCUTE_TIME_TAG: &str = "scute_time";
/// Vanilla `pickNextScuteDropTime`: five to ten minutes, in ticks.
const MIN_SCUTE_TIME: i32 = 6000;
const MAX_SCUTE_TIME: i32 = 12_000;
/// A baby's age, in ticks.
const BABY_AGE: i32 = -24_000;

fn scutes_near(world: &World, armadillo: &dyn Entity) -> i32 {
    items_near(world, armadillo.position())
        .iter()
        .filter(|item| item.is(&vanilla_items::ARMADILLO_SCUTE))
        .map(ItemStack::count)
        .sum()
}

#[test]
fn brushing_an_adult_drops_a_scute_and_wears_the_brush() {
    let fixture = field("armadillo_brushing");
    let world = &fixture.world;
    let player = spawn_player(world, "Brusher", on_floor(6.5, 4.5));
    let armadillo = spawn_armadillo(world, on_floor(4.5, 4.5));
    hold(&player, ItemStack::new(&vanilla_items::BRUSH));

    assert_eq!(
        armadillo.mob_interact(&player, InteractionHand::MainHand),
        InteractionResult::Success
    );

    assert_eq!(scutes_near(world, armadillo.as_ref()), 1);
    assert_eq!(held(&player).get_damage_value(), BRUSH_DAMAGE);
}

#[test]
fn babies_have_no_scute_to_brush_off() {
    let fixture = field("armadillo_brushing_baby");
    let world = &fixture.world;
    let player = spawn_player(world, "Brusher", on_floor(6.5, 4.5));
    let baby = spawn_armadillo(world, on_floor(4.5, 4.5));
    AgeableMob::set_age(baby.as_ref(), BABY_AGE);
    hold(&player, ItemStack::new(&vanilla_items::BRUSH));

    assert_eq!(
        baby.mob_interact(&player, InteractionHand::MainHand),
        InteractionResult::Pass
    );

    assert_eq!(scutes_near(world, baby.as_ref()), 0);
    assert_eq!(held(&player).get_damage_value(), 0);
}

#[test]
fn a_rolled_up_armadillo_can_be_brushed_but_not_fed() {
    let fixture = field("armadillo_rolled_interaction");
    let world = &fixture.world;
    let player = spawn_player(world, "Keeper", on_floor(6.5, 4.5));
    let armadillo = spawn_armadillo(world, on_floor(4.5, 4.5));
    armadillo.switch_to_state(ArmadilloState::Scared);

    hold(&player, ItemStack::new(&vanilla_items::SPIDER_EYE));
    assert_eq!(
        armadillo.mob_interact(&player, InteractionHand::MainHand),
        InteractionResult::Fail
    );
    assert!(!armadillo.is_in_love());
    assert!(!armadillo.can_fall_in_love());

    hold(&player, ItemStack::new(&vanilla_items::BRUSH));
    assert_eq!(
        armadillo.mob_interact(&player, InteractionHand::MainHand),
        InteractionResult::Success
    );
    assert_eq!(scutes_near(world, armadillo.as_ref()), 1);
}

#[test]
fn spider_eyes_make_armadillos_fall_in_love() {
    let fixture = field("armadillo_feeding");
    let world = &fixture.world;
    let player = spawn_player(world, "Keeper", on_floor(6.5, 4.5));
    let armadillo = spawn_armadillo(world, on_floor(4.5, 4.5));

    hold(&player, ItemStack::new(&vanilla_items::WHEAT));
    assert_eq!(
        armadillo.mob_interact(&player, InteractionHand::MainHand),
        InteractionResult::Pass
    );
    assert!(!armadillo.is_in_love());

    hold(
        &player,
        ItemStack::with_count(&vanilla_items::SPIDER_EYE, 2),
    );
    assert_eq!(
        armadillo.mob_interact(&player, InteractionHand::MainHand),
        InteractionResult::SuccessServer
    );
    assert!(armadillo.is_in_love());
    assert_eq!(held(&player).count(), 1);
}

#[test]
fn an_armadillo_sheds_a_scute_when_its_timer_runs_out() {
    let fixture = field("armadillo_shedding");
    let world = &fixture.world;
    let armadillo = spawn_armadillo(world, on_floor(4.5, 4.5));
    let mut nbt = NbtCompound::new();
    nbt.insert(SCUTE_TIME_TAG, 2);
    load(armadillo.as_ref(), &nbt);

    tick(world, &[&armadillo]);
    assert_eq!(scutes_near(world, armadillo.as_ref()), 0, "one tick left");
    tick(world, &[&armadillo]);
    assert_eq!(scutes_near(world, armadillo.as_ref()), 1);

    let mut saved = NbtCompound::new();
    armadillo.save_additional(&mut saved);
    let next = saved.int(SCUTE_TIME_TAG).expect("the timer is saved");
    assert!(
        (MIN_SCUTE_TIME..MAX_SCUTE_TIME).contains(&next),
        "the next scute comes in five to ten minutes: {next}"
    );
}

#[test]
fn a_baby_sheds_nothing_until_it_grows_up_with_its_timer_run_out() {
    let fixture = field("armadillo_shedding_baby");
    let world = &fixture.world;
    let baby = spawn_armadillo(world, on_floor(4.5, 4.5));
    let mut nbt = NbtCompound::new();
    nbt.insert(SCUTE_TIME_TAG, 1);
    load(baby.as_ref(), &nbt);
    AgeableMob::set_age(baby.as_ref(), BABY_AGE);

    tick(world, &[&baby]);
    tick(world, &[&baby]);
    assert_eq!(scutes_near(world, baby.as_ref()), 0);
    let mut saved = NbtCompound::new();
    baby.save_additional(&mut saved);
    assert!(
        saved.int(SCUTE_TIME_TAG).is_some_and(|time| time < 0),
        "the timer keeps running out"
    );

    AgeableMob::set_age(baby.as_ref(), 0);
    tick(world, &[&baby]);
    assert_eq!(
        scutes_near(world, baby.as_ref()),
        1,
        "the grown-up sheds at once"
    );
}

#[test]
fn a_dispenser_brushes_the_armadillo_in_front_of_it() {
    let fixture = field("armadillo_dispenser_brush");
    let world = &fixture.world;
    let dispenser_pos = BlockPos::new(4, FLOOR_Y + 1, 4);
    assert!(
        world.set_block(
            dispenser_pos,
            vanilla_blocks::DISPENSER
                .default_state()
                .set_value(&BlockStateProperties::FACING, Direction::East),
            UpdateFlags::UPDATE_NONE
        )
    );
    let entity = world
        .get_block_entity(dispenser_pos)
        .expect("the dispenser has a block entity");
    let dispenser = entity
        .downcast_ref::<DispenserBlockEntity>()
        .expect("a dispenser block entity");
    let source = BlockSource {
        world,
        pos: dispenser_pos,
        state: world.get_block_state(dispenser_pos),
        block_entity: dispenser,
    };
    let brush = ItemStack::new(&vanilla_items::BRUSH);
    let behavior = DISPENSE_BEHAVIORS.get_dispense_method(&brush);

    let kept = behavior.dispense(&source, brush.clone());
    assert_eq!(kept.get_damage_value(), 0, "no armadillo, no wear");
    assert!(kept.is(&vanilla_items::BRUSH));

    let armadillo = spawn_armadillo(world, on_floor(5.5, 4.5));
    let kept = behavior.dispense(&source, brush);
    assert!(kept.is(&vanilla_items::BRUSH), "the brush stays inside");
    assert_eq!(kept.get_damage_value(), BRUSH_DAMAGE);
    assert_eq!(scutes_near(world, armadillo.as_ref()), 1);

    let baby = Arc::clone(&armadillo);
    AgeableMob::set_age(baby.as_ref(), BABY_AGE);
    let kept = behavior.dispense(&source, kept);
    assert_eq!(
        kept.get_damage_value(),
        BRUSH_DAMAGE,
        "babies are not brushed"
    );
    assert_eq!(scutes_near(world, armadillo.as_ref()), 1);
}
