//! Tadpole growth, feeding, bucketing and drowning.

use std::io::Cursor;
use std::sync::Arc;

use glam::DVec3;
use simdnbt::borrow::read_compound;
use simdnbt::owned::NbtCompound;
use steel_registry::blocks::BlockRef;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::data_components::vanilla_components::BUCKET_ENTITY_DATA;
use steel_registry::fluid::FluidStateExt as _;
use steel_registry::item_stack::ItemStack;
use steel_registry::{init_vanilla_registry, vanilla_blocks, vanilla_entities, vanilla_items};
use steel_utils::types::{InteractionHand, UpdateFlags};
use steel_utils::{BlockPos, ChunkPos, Downcast as _, WorldAabb};
use text_components::TextComponent;

use super::{TICKS_TO_BE_FROG, TadpoleEntity};
use crate::behavior::{InteractionResult, init_behaviors};
use crate::entity::{Entity, LivingEntity, Mob, init_entities, next_entity_id};
use crate::player::game_mode::use_item;
use crate::player::{Player, ResetReason};
use crate::test_support::{
    TestPlayerBuilder, TestWorld, advance_test_game_time_to, fresh_test_world,
    insert_ready_full_chunk,
};
use crate::world::World;

const FLOOR_Y: i32 = 60;
const WATER_TOP_Y: i32 = 63;
/// Where tadpoles swim, inside the pool.
const IN_WATER: DVec3 = DVec3::new(4.5, 62.0, 4.5);
/// Dry ground east of the pool.
const ON_LAND: DVec3 = DVec3::new(12.5, 61.0, 8.5);

/// A chunk with a stone floor at [`FLOOR_Y`] and water up to [`WATER_TOP_Y`] over
/// its western half.
fn pond(key: &'static str) -> TestWorld {
    init_vanilla_registry();
    init_behaviors();
    init_entities();
    let fixture = fresh_test_world(key);
    let world = &fixture.world;
    insert_ready_full_chunk(world, ChunkPos::new(0, 0));
    for x in 0..16 {
        for z in 0..16 {
            set(world, BlockPos::new(x, FLOOR_Y, z), &vanilla_blocks::STONE);
            if x < 8 {
                for y in FLOOR_Y + 1..=WATER_TOP_Y {
                    set(world, BlockPos::new(x, y, z), &vanilla_blocks::WATER);
                }
            }
        }
    }
    fixture
}

fn set(world: &Arc<World>, pos: BlockPos, block: BlockRef) {
    assert!(world.set_block(pos, block.default_state(), UpdateFlags::UPDATE_ALL));
}

fn spawn_tadpole(world: &Arc<World>, position: DVec3) -> Arc<TadpoleEntity> {
    let tadpole = Arc::new(TadpoleEntity::new(
        &vanilla_entities::TADPOLE,
        next_entity_id(),
        position,
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<TadpoleEntity>::clone(&tadpole))
        .expect("the tadpole attaches to the loaded chunk");
    tadpole
}

fn tick(world: &World, tadpole: &Arc<TadpoleEntity>) {
    advance_test_game_time_to(world, world.game_time() + 1);
    Arc::<TadpoleEntity>::clone(tadpole).tick();
}

fn spawn_player(world: &Arc<World>, position: DVec3) -> Arc<Player> {
    let player = TestPlayerBuilder::new(Arc::clone(world), "Keeper", next_entity_id()).build();
    player.set_client_loaded(true);
    assert!(player.try_set_position(position).is_ok());
    assert!(world.add_player(Arc::clone(&player), ResetReason::InitialJoin));
    player
}

fn hold(player: &Player, item: ItemStack) {
    player
        .inventory
        .lock()
        .set_item_in_hand(InteractionHand::MainHand, item);
}

fn held(player: &Player) -> ItemStack {
    player
        .inventory
        .lock()
        .get_item_in_hand(InteractionHand::MainHand)
        .clone()
}

fn frogs(world: &World) -> Vec<Arc<dyn Entity>> {
    world.get_entities_of_class_matching(
        &WorldAabb::new(0.0, 0.0, 0.0, 16.0, 128.0, 16.0),
        |entity| entity.entity_type() == &vanilla_entities::FROG,
    )
}

fn tadpoles(world: &World) -> Vec<Arc<dyn Entity>> {
    world.get_entities_of_class_matching(
        &WorldAabb::new(0.0, 0.0, 0.0, 16.0, 128.0, 16.0),
        |entity| entity.entity_type() == &vanilla_entities::TADPOLE,
    )
}

#[test]
fn a_tadpole_grows_into_a_frog_that_keeps_its_name() {
    let fixture = pond("tadpole_grows_up");
    let world = &fixture.world;
    let tadpole = spawn_tadpole(world, IN_WATER);
    let name = TextComponent::plain("Polly");
    tadpole.set_custom_name(Some(name.clone()));
    tadpole.set_age(TICKS_TO_BE_FROG - 2);

    tick(world, &tadpole);
    assert!(!tadpole.is_removed(), "one tick short of growing up");
    tick(world, &tadpole);

    assert!(tadpole.is_removed());
    let frogs = frogs(world);
    let [frog] = frogs.as_slice() else {
        panic!(
            "exactly one frog replaces the tadpole, found {}",
            frogs.len()
        );
    };
    assert_eq!(frog.custom_name(), Some(name));
    assert!(
        frog.as_mob().is_some_and(Mob::is_persistence_required),
        "grown frogs never despawn"
    );
}

#[test]
fn an_age_locked_tadpole_stops_growing() {
    let fixture = pond("tadpole_age_locked");
    let world = &fixture.world;
    let tadpole = spawn_tadpole(world, IN_WATER);
    let player = spawn_player(world, IN_WATER + DVec3::X);
    hold(&player, ItemStack::new(&vanilla_items::GOLDEN_DANDELION));
    assert_eq!(
        tadpole.mob_interact(&player, InteractionHand::MainHand),
        InteractionResult::Success
    );
    assert!(tadpole.is_age_locked());

    tick(world, &tadpole);

    assert_eq!(tadpole.age(), 0);
}

#[test]
fn slime_balls_speed_up_a_tadpoles_growth() {
    /// A tenth of the 1200 seconds left, in ticks.
    const FED_GROWTH: i32 = 2400;
    let fixture = pond("tadpole_fed");
    let world = &fixture.world;
    let tadpole = spawn_tadpole(world, IN_WATER);
    let player = spawn_player(world, IN_WATER + DVec3::X);
    hold(
        &player,
        ItemStack::with_count(&vanilla_items::SLIME_BALL, 2),
    );

    assert_eq!(
        tadpole.mob_interact(&player, InteractionHand::MainHand),
        InteractionResult::Success
    );

    assert_eq!(tadpole.age(), FED_GROWTH);
    assert_eq!(held(&player).count(), 1, "feeding uses one slime ball");
}

#[test]
fn a_tadpole_can_be_bucketed_and_released_with_its_age() {
    const AGE: i32 = 1234;
    let fixture = pond("tadpole_bucket");
    let world = &fixture.world;
    let tadpole = spawn_tadpole(world, IN_WATER);
    tadpole.set_age(AGE);
    let player = spawn_player(world, ON_LAND);
    hold(&player, ItemStack::new(&vanilla_items::WATER_BUCKET));

    assert_eq!(
        tadpole.mob_interact(&player, InteractionHand::MainHand),
        InteractionResult::Success
    );

    assert!(tadpole.is_removed());
    let bucket = held(&player);
    assert!(bucket.is(&vanilla_items::TADPOLE_BUCKET));
    assert_eq!(
        bucket
            .get(BUCKET_ENTITY_DATA)
            .and_then(|data| data.as_compound().int("Age")),
        Some(AGE)
    );

    player.set_rotation((0.0, 90.0));
    assert!(use_item(&player, world, InteractionHand::MainHand).consumes_action());

    let release_pos = BlockPos::new(12, FLOOR_Y + 1, 8);
    assert!(
        world
            .get_block_state(release_pos)
            .get_fluid_state()
            .is_water(),
        "the bucket pours its water"
    );
    assert!(held(&player).is(&vanilla_items::BUCKET));
    let released = tadpoles(world);
    let [released] = released.as_slice() else {
        panic!("one tadpole is released, found {}", released.len());
    };
    let released = released
        .as_ref()
        .downcast_ref::<TadpoleEntity>()
        .expect("the released entity is a tadpole");
    assert_eq!(released.age(), AGE);
    assert_eq!(released.block_position(), release_pos);
}

#[test]
fn only_water_buckets_scoop_up_tadpoles() {
    let fixture = pond("tadpole_bucket_needs_water");
    let world = &fixture.world;
    let tadpole = spawn_tadpole(world, IN_WATER);
    let player = spawn_player(world, ON_LAND);
    hold(&player, ItemStack::new(&vanilla_items::BUCKET));

    assert_eq!(
        tadpole.mob_interact(&player, InteractionHand::MainHand),
        InteractionResult::Pass
    );
    assert!(!tadpole.is_removed());
}

#[test]
fn a_tadpole_out_of_water_suffocates() {
    /// Air left one tick before drowning damage starts.
    const LAST_BREATH: i32 = -19;
    let fixture = pond("tadpole_drowns");
    let world = &fixture.world;
    let tadpole = spawn_tadpole(world, ON_LAND);
    tadpole.set_health(1.0);
    tadpole.set_air_supply(LAST_BREATH);

    tick(world, &tadpole);

    assert!(tadpole.is_dead_or_dying(), "it ran out of air on land");
}

#[test]
fn a_tadpole_in_water_keeps_its_air() {
    let fixture = pond("tadpole_breathes");
    let world = &fixture.world;
    let tadpole = spawn_tadpole(world, IN_WATER);
    tadpole.set_air_supply(0);

    tick(world, &tadpole);

    assert_eq!(tadpole.air_supply(), tadpole.max_air_supply());
    assert!(!tadpole.is_dead_or_dying());
}

#[test]
fn tadpoles_save_and_load_their_age() {
    const AGE: i32 = 777;
    let fixture = pond("tadpole_persistence");
    let world = &fixture.world;
    let tadpole = spawn_tadpole(world, IN_WATER);
    tadpole.set_age(AGE);
    let mut nbt = NbtCompound::new();
    tadpole.save_additional(&mut nbt);

    let loaded = TadpoleEntity::new(
        &vanilla_entities::TADPOLE,
        next_entity_id(),
        IN_WATER,
        Arc::downgrade(world),
    );
    let mut bytes = Vec::new();
    nbt.write(&mut bytes);
    let borrowed = read_compound(&mut Cursor::new(&bytes))
        .unwrap_or_else(|error| panic!("saved NBT reborrows: {error}"));
    loaded.load_additional((&borrowed).into());

    assert_eq!(loaded.age(), AGE);
}
