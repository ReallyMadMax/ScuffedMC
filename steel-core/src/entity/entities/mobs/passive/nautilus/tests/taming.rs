//! Taming with pufferfish, feeding and the interaction order.

use crate::entity::OwnableEntity as _;
use std::sync::Arc;

use glam::DVec3;
use steel_registry::item_stack::ItemStack;
use steel_registry::{vanilla_items, vanilla_mob_effects};

use super::super::NautilusEntity;
use super::{
    IN_WATER, MAX_TAMING_ATTEMPTS, held, hold, interact, nautilus, sea, spawn_player, stack,
    tame_nautilus,
};
use crate::behavior::InteractionResult;
use crate::entity::{
    AgeableMob, Animal as _, Entity as _, LivingEntity, Mob, MobEffectInstance, RemovalReason,
    TamableAnimal,
};
use crate::world::World;

#[test]
fn wild_adults_are_tamed_with_pufferfish_one_attempt_at_a_time() {
    let fixture = sea("nautilus_taming");
    let world = &fixture.world;
    let nautilus = nautilus(world, IN_WATER);
    let player = spawn_player(world, "Tamer", IN_WATER + DVec3::X);
    let supply = i32::try_from(MAX_TAMING_ATTEMPTS).expect("fits");
    hold(&player, stack(&vanilla_items::PUFFERFISH, supply));

    let mut attempts = 0;
    while !nautilus.is_tame() && attempts < MAX_TAMING_ATTEMPTS {
        assert_eq!(
            interact(&player, &nautilus),
            InteractionResult::SuccessServer
        );
        attempts += 1;
    }

    assert!(
        nautilus.is_tame(),
        "tamed within {MAX_TAMING_ATTEMPTS} pufferfish"
    );
    assert_eq!(
        nautilus.owner_reference().map(|owner| owner.uuid()),
        Some(player.uuid())
    );
    let attempts = i32::try_from(attempts).expect("fits");
    assert_eq!(
        held(&player).count(),
        supply - attempts,
        "one fish per attempt"
    );
    assert!(
        nautilus.is_persistence_required(),
        "interacting makes it persistent"
    );
}

#[test]
fn a_pufferfish_bucket_tames_and_leaves_a_water_bucket() {
    let fixture = sea("nautilus_taming_bucket");
    let world = &fixture.world;
    let nautilus = nautilus(world, IN_WATER);
    let player = spawn_player(world, "Bucketeer", IN_WATER + DVec3::X);

    hold(&player, ItemStack::new(&vanilla_items::PUFFERFISH_BUCKET));
    assert_eq!(
        interact(&player, &nautilus),
        InteractionResult::SuccessServer
    );

    assert!(held(&player).is(&vanilla_items::WATER_BUCKET));
}

#[test]
fn other_fish_neither_tame_nor_breed_a_wild_adult() {
    let fixture = sea("nautilus_cod_wild");
    let world = &fixture.world;
    let nautilus = nautilus(world, IN_WATER);
    let player = spawn_player(world, "Angler", IN_WATER + DVec3::X);
    hold(&player, stack(&vanilla_items::COD, 3));

    let _ = interact(&player, &nautilus);

    assert!(!nautilus.is_tame());
    assert!(!nautilus.is_in_love());
    assert_eq!(held(&player).count(), 3);
}

#[test]
fn a_hurt_tame_nautilus_eats_fish_to_heal() {
    let fixture = sea("nautilus_feeding");
    let world = &fixture.world;
    let player = spawn_player(world, "Feeder", IN_WATER + DVec3::X);
    let nautilus = tame_nautilus(world, IN_WATER, &player);
    nautilus.set_health(5.0);
    hold(&player, stack(&vanilla_items::COD, 2));

    assert_eq!(interact(&player, &nautilus), InteractionResult::Success);

    assert!(
        (nautilus.get_health() - 9.0).abs() < f32::EPSILON,
        "{}",
        nautilus.get_health()
    );
    assert_eq!(held(&player).count(), 1);
}

#[test]
fn a_full_health_tame_nautilus_falls_in_love_with_fish() {
    let fixture = sea("nautilus_love");
    let world = &fixture.world;
    let player = spawn_player(world, "Matchmaker", IN_WATER + DVec3::X);
    let nautilus = tame_nautilus(world, IN_WATER, &player);
    hold(&player, stack(&vanilla_items::SALMON, 2));

    assert_eq!(
        interact(&player, &nautilus),
        InteractionResult::SuccessServer
    );

    assert!(nautilus.is_in_love());
    assert_eq!(held(&player).count(), 1);
}

#[test]
fn a_baby_grows_from_fish_instead_of_being_tamed() {
    let fixture = sea("nautilus_baby_food");
    let world = &fixture.world;
    let nautilus = nautilus(world, IN_WATER);
    nautilus.set_baby(true);
    let age = nautilus.get_age();
    let player = spawn_player(world, "Nanny", IN_WATER + DVec3::X);
    hold(&player, stack(&vanilla_items::PUFFERFISH, 2));

    assert_eq!(interact(&player, &nautilus), InteractionResult::Success);

    assert!(!nautilus.is_tame());
    assert!(nautilus.get_age() > age, "it grew");
}

#[test]
fn poison_does_not_affect_it() {
    let fixture = sea("nautilus_poison");
    let world = &fixture.world;
    let nautilus = nautilus(world, IN_WATER);

    assert!(!nautilus.can_be_affected(&MobEffectInstance::with_duration(
        vanilla_mob_effects::POISON,
        100,
        0
    )));
    assert!(nautilus.can_be_affected(&MobEffectInstance::with_duration(
        vanilla_mob_effects::SPEED,
        100,
        0
    )));
}

#[test]
fn wild_ones_despawn_and_tame_ones_persist() {
    let fixture = sea("nautilus_despawn");
    let world = &fixture.world;
    let wild = nautilus(world, IN_WATER);
    let player = spawn_player(world, "Keeper", IN_WATER + DVec3::X);
    let tame = tame_nautilus(world, IN_WATER + DVec3::Z, &player);

    assert!(Mob::remove_when_far_away(wild.as_ref(), f64::MAX));
    assert!(!Mob::requires_custom_persistence(wild.as_ref()));
    assert!(Mob::requires_custom_persistence(tame.as_ref()));
}

/// Wild nautiluses fed one pufferfish each: about one in three is tamed.
#[test]
fn a_third_of_feedings_tame() {
    const NAUTILUSES: usize = 300;
    /// More than five standard deviations around the expected 100.
    const MIN_TAMED: usize = 55;
    const MAX_TAMED: usize = 145;
    let fixture = sea("nautilus_taming_rate");
    let world = &fixture.world;
    let player = spawn_player(world, "Statistician", IN_WATER + DVec3::X);
    let mut tamed = 0;
    for _ in 0..NAUTILUSES {
        let nautilus = nautilus(world, IN_WATER);
        hold(&player, ItemStack::new(&vanilla_items::PUFFERFISH));
        assert_eq!(
            interact(&player, &nautilus),
            InteractionResult::SuccessServer
        );
        tamed += usize::from(nautilus.is_tame());
        nautilus.set_removed(RemovalReason::Discarded);
    }

    assert!((MIN_TAMED..=MAX_TAMED).contains(&tamed), "{tamed} tamed");
}

#[test]
fn a_free_tame_nautilus_stays_near_home_closer_when_saddled() {
    let fixture = sea("nautilus_home");
    let world = &fixture.world;
    let player = spawn_player(world, "Homeowner", IN_WATER + DVec3::X);
    let nautilus = tame_nautilus(world, IN_WATER, &player);
    let entity = super::shared(&nautilus);
    super::tick(world, &[&entity]);
    assert_eq!(nautilus.home_radius(), 32, "unsaddled adults roam wider");
    assert_eq!(nautilus.home_position(), nautilus.block_position());

    hold(&player, ItemStack::new(&vanilla_items::SADDLE));
    assert_eq!(interact(&player, &nautilus), InteractionResult::Success);
    super::tick(world, &[&entity]);
    assert_eq!(nautilus.home_radius(), 16);

    let wild = nautilus_in(world);
    super::tick(world, &[&super::shared(&wild)]);
    assert!(!wild.has_home(), "wild nautiluses have no home");
}

fn nautilus_in(world: &Arc<World>) -> Arc<NautilusEntity> {
    nautilus(world, IN_WATER + DVec3::Z)
}
