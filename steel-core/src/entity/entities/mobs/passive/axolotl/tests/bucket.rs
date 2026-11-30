//! Scooping axolotls into buckets and breeding them with buckets of tropical fish.

use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::data_components::vanilla_components::{AXOLOTL_VARIANT, BUCKET_ENTITY_DATA};
use steel_registry::entity_variant::AxolotlVariant;
use steel_registry::fluid::FluidStateExt as _;
use steel_registry::item_stack::ItemStack;
use steel_registry::{vanilla_entities, vanilla_items};
use steel_utils::types::{GameType, InteractionHand};
use steel_utils::{BlockPos, Downcast as _, WorldAabb};

use super::{FLOOR_Y, IN_WATER, ON_LAND, axolotl, held, hold, pool, spawn_player};
use crate::behavior::InteractionResult;
use crate::entity::ai::brain::memory;
use crate::entity::entities::AxolotlEntity;
use crate::entity::{AgeableMob, Animal, Bucketable, Entity, LivingEntity, Mob, SharedEntity};
use crate::inventory::container::Container as _;
use crate::player::Player;
use crate::player::game_mode::use_item;
use crate::world::World;

/// Where a player looking straight down from [`ON_LAND`] pours a bucket.
const RELEASE_POS: BlockPos = BlockPos::new(13, FLOOR_Y + 1, 8);
const BABY_AGE: i32 = -12_000;
const HUNTING_COOLDOWN: i64 = 1234;

fn axolotls(world: &World) -> Vec<SharedEntity> {
    world.get_entities_of_class_matching(
        &WorldAabb::new(0.0, 0.0, 0.0, 16.0, 128.0, 16.0),
        |entity| entity.entity_type() == &vanilla_entities::AXOLOTL,
    )
}

#[test]
fn an_axolotl_round_trips_through_a_bucket_with_its_variant_age_and_hunting_cooldown() {
    let fixture = pool("axolotl_bucket");
    let world = &fixture.world;
    let scooped = axolotl(world, IN_WATER);
    scooped.set_variant(AxolotlVariant::Gold);
    scooped.set_age(BABY_AGE);
    scooped.set_age_locked(true);
    scooped.living_base().brain().set_memory_with_expiry(
        &memory::HAS_HUNTING_COOLDOWN,
        true,
        HUNTING_COOLDOWN,
    );
    let player = spawn_player(world, ON_LAND);
    hold(&player, ItemStack::new(&vanilla_items::WATER_BUCKET));

    assert_eq!(
        scooped.mob_interact(&player, InteractionHand::MainHand),
        InteractionResult::Success
    );

    assert!(scooped.is_removed());
    let filled = held(&player);
    assert!(filled.is(&vanilla_items::AXOLOTL_BUCKET));
    assert_eq!(filled.get(AXOLOTL_VARIANT), Some(&AxolotlVariant::Gold));
    let Some(entity_data) = filled.get(BUCKET_ENTITY_DATA) else {
        panic!("the bucket keeps the axolotl's data");
    };
    let tag = entity_data.as_compound();
    assert_eq!(tag.int("Age"), Some(BABY_AGE));
    assert_eq!(tag.byte("AgeLocked"), Some(1));
    assert_eq!(tag.long("HuntingCooldown"), Some(HUNTING_COOLDOWN));

    player.set_rotation((0.0, 90.0));
    assert!(use_item(&player, world, InteractionHand::MainHand).consumes_action());
    assert!(
        world
            .get_block_state(RELEASE_POS)
            .get_fluid_state()
            .is_water()
    );
    let released = axolotls(world);
    let [released] = released.as_slice() else {
        panic!("one axolotl is released, found {}", released.len());
    };
    let Some(released) = released.downcast_ref::<AxolotlEntity>() else {
        panic!("an axolotl is released");
    };
    assert_eq!(released.variant(), AxolotlVariant::Gold);
    assert_eq!(released.get_age(), BABY_AGE);
    assert!(released.is_age_locked());
    assert!(released.from_bucket());
    assert_eq!(
        released
            .living_base()
            .brain()
            .time_until_expiry(&memory::HAS_HUNTING_COOLDOWN),
        Some(HUNTING_COOLDOWN)
    );
}

#[test]
fn a_bucket_without_a_hunting_cooldown_releases_a_hungry_axolotl() {
    let fixture = pool("axolotl_bucket_hungry");
    let world = &fixture.world;
    let scooped = axolotl(world, IN_WATER);
    let player = spawn_player(world, ON_LAND);
    hold(&player, ItemStack::new(&vanilla_items::WATER_BUCKET));
    let _ = scooped.mob_interact(&player, InteractionHand::MainHand);
    let filled = held(&player);
    let Some(entity_data) = filled.get(BUCKET_ENTITY_DATA) else {
        panic!("the bucket keeps the axolotl's data");
    };
    assert_eq!(entity_data.as_compound().long("HuntingCooldown"), None);

    let released = axolotl(world, IN_WATER);
    released.living_base().brain().set_memory_with_expiry(
        &memory::HAS_HUNTING_COOLDOWN,
        true,
        HUNTING_COOLDOWN,
    );
    released.load_from_bucket_tag(&entity_data.copy_tag());

    assert!(
        !released
            .living_base()
            .brain()
            .has_memory_value(&memory::HAS_HUNTING_COOLDOWN)
    );
}

#[test]
fn a_bucket_of_tropical_fish_makes_an_axolotl_fall_in_love_and_leaves_a_water_bucket() {
    let fixture = pool("axolotl_tropical_fish_love");
    let world = &fixture.world;
    let fed = axolotl(world, IN_WATER);
    let player = spawn_player(world, ON_LAND);
    hold(
        &player,
        ItemStack::new(&vanilla_items::TROPICAL_FISH_BUCKET),
    );

    assert_eq!(
        fed.mob_interact(&player, InteractionHand::MainHand),
        InteractionResult::SuccessServer
    );

    assert!(fed.is_in_love());
    let left = held(&player);
    assert!(left.is(&vanilla_items::WATER_BUCKET), "{left:?}");
    assert_eq!(left.count(), 1);
}

#[test]
fn a_creative_player_keeps_the_tropical_fish_and_gets_one_water_bucket() {
    let fixture = pool("axolotl_tropical_fish_creative");
    let world = &fixture.world;
    let player = spawn_player(world, ON_LAND);
    player.restore_game_modes(GameType::Creative, None);
    hold(
        &player,
        ItemStack::new(&vanilla_items::TROPICAL_FISH_BUCKET),
    );
    let count_water_buckets = |player: &Player| {
        let inventory = player.inventory.lock();
        (0..inventory.get_container_size())
            .map(|slot| inventory.get_item(slot))
            .filter(|item| item.is(&vanilla_items::WATER_BUCKET))
            .count()
    };

    for _ in 0..2 {
        let fed = axolotl(world, IN_WATER);
        let _ = fed.mob_interact(&player, InteractionHand::MainHand);
        assert!(fed.is_in_love());
    }

    assert!(held(&player).is(&vanilla_items::TROPICAL_FISH_BUCKET));
    assert_eq!(count_water_buckets(&player), 1);
}

#[test]
fn babies_fed_tropical_fish_grow_up_faster() {
    let fixture = pool("axolotl_baby_feeding");
    let world = &fixture.world;
    let baby = axolotl(world, IN_WATER);
    baby.set_age(baby.get_baby_start_age());
    let player = spawn_player(world, ON_LAND);
    hold(
        &player,
        ItemStack::new(&vanilla_items::TROPICAL_FISH_BUCKET),
    );

    assert_eq!(
        baby.mob_interact(&player, InteractionHand::MainHand),
        InteractionResult::Success
    );

    assert!(baby.get_age() > baby.get_baby_start_age());
    assert!(held(&player).is(&vanilla_items::WATER_BUCKET));
}
