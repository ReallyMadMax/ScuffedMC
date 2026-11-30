//! Scooping fish into buckets and pouring them back out.

use std::sync::Arc;

use steel_registry::DyeColor;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::data_components::vanilla_components::{
    BUCKET_ENTITY_DATA, SALMON_SIZE, TROPICAL_FISH_BASE_COLOR, TROPICAL_FISH_PATTERN,
    TROPICAL_FISH_PATTERN_COLOR,
};
use steel_registry::entity_type::EntityTypeRef;
use steel_registry::entity_variant::{SalmonVariant, TropicalFishPattern};
use steel_registry::fluid::FluidStateExt as _;
use steel_registry::item_stack::ItemStack;
use steel_registry::items::ItemRef;
use steel_registry::{vanilla_entities, vanilla_items};
use steel_utils::types::InteractionHand;
use steel_utils::{BlockPos, Downcast as _, WorldAabb};
use text_components::TextComponent;

use super::{FLOOR_Y, IN_WATER, ON_LAND, held, hold, pool, save_and_load, spawn, spawn_player};
use crate::behavior::InteractionResult;
use crate::entity::entities::{CodEntity, SalmonEntity, TropicalFishEntity, TropicalFishVariant};
use crate::entity::{Bucketable, Entity, LivingEntity, Mob, SharedEntity, next_entity_id};
use crate::player::Player;
use crate::player::game_mode::use_item;
use crate::world::World;

/// Where a player looking straight down from [`ON_LAND`] pours a bucket.
const RELEASE_POS: BlockPos = BlockPos::new(14, FLOOR_Y + 1, 8);

fn entities_of(world: &World, entity_type: EntityTypeRef) -> Vec<SharedEntity> {
    world.get_entities_of_class_matching(
        &WorldAabb::new(0.0, 0.0, 0.0, 16.0, 128.0, 16.0),
        |entity| entity.entity_type() == entity_type,
    )
}

/// Pours the held bucket at [`RELEASE_POS`] and returns the one fish it releases.
fn pour(world: &Arc<World>, player: &Arc<Player>, entity_type: EntityTypeRef) -> SharedEntity {
    player.set_rotation((0.0, 90.0));
    assert!(use_item(player, world, InteractionHand::MainHand).consumes_action());
    assert!(
        world
            .get_block_state(RELEASE_POS)
            .get_fluid_state()
            .is_water(),
        "the bucket pours its water"
    );
    assert!(held(player).is(&vanilla_items::BUCKET));
    let released = entities_of(world, entity_type);
    let [released] = released.as_slice() else {
        panic!("one fish is released, found {}", released.len());
    };
    Arc::clone(released)
}

fn scoop(fish: &dyn Mob, player: &Player, bucket: ItemRef) -> ItemStack {
    hold(player, ItemStack::new(&vanilla_items::WATER_BUCKET));
    assert_eq!(
        fish.mob_interact(player, InteractionHand::MainHand),
        InteractionResult::Success
    );
    assert!(
        fish.is_removed(),
        "the fish leaves the world for the bucket"
    );
    let filled = held(player);
    assert!(filled.is(bucket));
    filled
}

#[test]
fn a_cod_round_trips_through_a_bucket_and_never_despawns_after() {
    let fixture = pool("fish_cod_bucket");
    let world = &fixture.world;
    let cod = spawn(
        world,
        CodEntity::new(
            &vanilla_entities::COD,
            next_entity_id(),
            IN_WATER,
            Arc::downgrade(world),
        ),
    );
    assert!(cod.remove_when_far_away(f64::MAX), "wild fish despawn");
    let name = TextComponent::plain("Codsworth");
    cod.set_custom_name(Some(name.clone()));
    cod.set_health(2.0);
    cod.set_no_ai(true);
    let player = spawn_player(world, super::ON_LAND);

    let filled = scoop(cod.as_ref(), &player, &vanilla_items::COD_BUCKET);
    let Some(entity_data) = filled.get(BUCKET_ENTITY_DATA) else {
        panic!("the bucket keeps the fish's data");
    };
    let tag = entity_data.as_compound();
    assert_eq!(tag.float("Health"), Some(2.0));
    assert_eq!(tag.byte("NoAI"), Some(1));
    assert_eq!(tag.byte("Silent"), None, "only set flags are kept");

    let released = pour(world, &player, &vanilla_entities::COD);
    let released = released
        .downcast_ref::<CodEntity>()
        .expect("a cod is released");
    assert_eq!(released.custom_name(), Some(name));
    assert!((released.get_health() - 2.0).abs() < f32::EPSILON);
    assert!(released.is_no_ai());
    assert!(released.from_bucket());
    assert!(released.requires_custom_persistence());
    released.set_custom_name(None);
    assert!(
        !released.remove_when_far_away(f64::MAX),
        "bucketed fish stay"
    );

    let reloaded = CodEntity::new(
        &vanilla_entities::COD,
        next_entity_id(),
        IN_WATER,
        Arc::downgrade(world),
    );
    let nbt = save_and_load(released, &reloaded);
    assert_eq!(nbt.byte("FromBucket"), Some(1));
    assert!(reloaded.from_bucket(), "FromBucket survives a save");
}

#[test]
fn a_tropical_fish_keeps_its_look_through_a_bucket() {
    let fixture = pool("fish_tropical_bucket");
    let world = &fixture.world;
    let fish = spawn(
        world,
        TropicalFishEntity::new(
            &vanilla_entities::TROPICAL_FISH,
            next_entity_id(),
            IN_WATER,
            Arc::downgrade(world),
        ),
    );
    let variant =
        TropicalFishVariant::new(TropicalFishPattern::Betty, DyeColor::Lime, DyeColor::Purple);
    fish.set_variant(variant);
    let player = spawn_player(world, ON_LAND);

    let filled = scoop(fish.as_ref(), &player, &vanilla_items::TROPICAL_FISH_BUCKET);
    // These components are what the client builds the bucket's tooltip from.
    assert_eq!(
        filled.get(TROPICAL_FISH_PATTERN),
        Some(&TropicalFishPattern::Betty)
    );
    assert_eq!(filled.get(TROPICAL_FISH_BASE_COLOR), Some(&DyeColor::Lime));
    assert_eq!(
        filled.get(TROPICAL_FISH_PATTERN_COLOR),
        Some(&DyeColor::Purple)
    );

    let released = pour(world, &player, &vanilla_entities::TROPICAL_FISH);
    let released = released
        .downcast_ref::<TropicalFishEntity>()
        .expect("a tropical fish is released");
    assert_eq!(
        released.variant(),
        variant,
        "the bucket overrides the spawn roll"
    );
    assert!(released.from_bucket());
}

#[test]
fn a_salmon_keeps_its_size_through_a_bucket() {
    let fixture = pool("fish_salmon_bucket");
    let world = &fixture.world;
    let salmon = spawn(
        world,
        SalmonEntity::new(
            &vanilla_entities::SALMON,
            next_entity_id(),
            IN_WATER,
            Arc::downgrade(world),
        ),
    );
    salmon.set_variant(SalmonVariant::Large);
    let player = spawn_player(world, ON_LAND);

    let filled = scoop(salmon.as_ref(), &player, &vanilla_items::SALMON_BUCKET);
    assert_eq!(filled.get(SALMON_SIZE), Some(&SalmonVariant::Large));

    let released = pour(world, &player, &vanilla_entities::SALMON);
    let released = released
        .downcast_ref::<SalmonEntity>()
        .expect("a salmon is released");
    assert_eq!(released.variant(), SalmonVariant::Large);
    assert!(released.from_bucket());
}

#[test]
fn only_water_buckets_scoop_up_fish() {
    let fixture = pool("fish_bucket_needs_water");
    let world = &fixture.world;
    let cod = spawn(
        world,
        CodEntity::new(
            &vanilla_entities::COD,
            next_entity_id(),
            IN_WATER,
            Arc::downgrade(world),
        ),
    );
    let player = spawn_player(world, ON_LAND);
    hold(&player, ItemStack::new(&vanilla_items::BUCKET));

    assert_eq!(
        cod.mob_interact(&player, InteractionHand::MainHand),
        InteractionResult::Pass
    );
    assert!(!cod.is_removed());
    assert!(LivingEntity::is_alive(cod.as_ref()));
}
