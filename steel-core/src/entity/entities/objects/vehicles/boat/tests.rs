use std::io::Cursor;
use std::sync::Arc;

use glam::DVec3;
use simdnbt::borrow::read_compound;
use simdnbt::owned::NbtCompound;
use steel_registry::blocks::BlockRef;
use steel_registry::item_stack::ItemStack;
use steel_registry::{vanilla_blocks, vanilla_damage_types, vanilla_entities, vanilla_items};
use steel_utils::types::{InteractionHand, UpdateFlags};
use steel_utils::{BlockPos, ChunkPos, Downcast as _};

use super::{AbstractBoat, BoatEntity, BoatStatus, ChestBoatEntity};
use crate::behavior::InteractionResult;
use crate::entity::entities::objects::vehicles::test_support::test_world;
use crate::entity::entities::{ItemEntity, PigEntity};
use crate::entity::{DamageSource, Entity, SharedEntity, create_entity_instance, next_entity_id};
use crate::inventory::container::Container as _;
use crate::player::ResetReason;
use crate::test_support::{TestPlayerBuilder, dropped_items};
use crate::world::World;
use steel_protocol::packets::game::SPaddleBoat;

const FLOOR_Y: i32 = 63;
const AREA_MIN: i32 = 4;
const AREA_MAX: i32 = 12;
const CENTER: f64 = 8.5;
const SETTLE_TICKS: usize = 60;
/// A water source block is `8 / 9` of a block deep.
const SOURCE_WATER_HEIGHT: f32 = 8.0 / 9.0;
/// Vanilla `floatBoat` balances gravity `0.04` against buoyancy `b * 0.04 / 0.65`.
const FLOATING_BUOYANCY: f64 = 0.65;
const RESTING_TOLERANCE: f64 = 0.05;
/// Enough damage at once to break a boat (vanilla breaks past 40 accumulated).
const BREAKING_DAMAGE: f32 = 100.0;

fn fill_layer(world: &Arc<World>, y: i32, block: BlockRef) {
    for x in AREA_MIN..AREA_MAX {
        for z in AREA_MIN..AREA_MAX {
            assert!(world.set_block(
                BlockPos::new(x, y, z),
                block.default_state(),
                UpdateFlags::UPDATE_NONE,
            ));
        }
    }
}

fn oak_boat(world: &Arc<World>, y: f64) -> Arc<BoatEntity> {
    let boat = Arc::new(BoatEntity::new(
        &vanilla_entities::OAK_BOAT,
        next_entity_id(),
        DVec3::new(CENTER, y, CENTER),
        Arc::downgrade(world),
        &vanilla_items::OAK_BOAT,
    ));
    let entity: SharedEntity = Arc::<BoatEntity>::clone(&boat);
    assert!(world.try_add_entity(entity).is_ok());
    boat
}

fn pig_at(world: &Arc<World>, position: DVec3) -> Arc<PigEntity> {
    let pig = Arc::new(PigEntity::new(
        &vanilla_entities::PIG,
        next_entity_id(),
        position,
        Arc::downgrade(world),
    ));
    let entity: SharedEntity = Arc::<PigEntity>::clone(&pig);
    assert!(world.try_add_entity(entity).is_ok());
    pig
}

fn tick(boat: &Arc<BoatEntity>, ticks: usize) {
    for _ in 0..ticks {
        Arc::clone(boat).tick();
    }
}

#[test]
fn a_boat_in_water_settles_where_buoyancy_holds_it() {
    let fixture = test_world("boat_floats", ChunkPos::new(0, 0));
    let world = &fixture.world;
    fill_layer(world, FLOOR_Y - 1, &vanilla_blocks::STONE);
    fill_layer(world, FLOOR_Y, &vanilla_blocks::WATER);
    let boat = oak_boat(world, f64::from(FLOOR_Y) + 0.4);

    tick(&boat, SETTLE_TICKS);

    assert_eq!(boat.boat_status(), Some(BoatStatus::InWater));
    // Vanilla floats a boat where buoyancy `(surface - y) / height` reaches 0.65.
    let surface = f64::from(FLOOR_Y) + f64::from(SOURCE_WATER_HEIGHT);
    let height = f64::from(boat.base().dimensions().height);
    let resting_y = surface - FLOATING_BUOYANCY * height;
    let y = boat.position().y;
    assert!(
        (y - resting_y).abs() < RESTING_TOLERANCE,
        "expected the boat to rest near y = {resting_y}, got {y}"
    );
}

#[test]
fn a_boat_in_the_air_falls() {
    let fixture = test_world("boat_falls", ChunkPos::new(0, 0));
    let world = &fixture.world;
    let boat = oak_boat(world, f64::from(FLOOR_Y) + 10.0);

    tick(&boat, 1);

    assert_eq!(boat.boat_status(), Some(BoatStatus::InAir));
    assert!(boat.velocity().y < 0.0);
}

#[test]
fn a_mob_bumping_an_empty_boat_climbs_in() {
    let fixture = test_world("boat_picks_up", ChunkPos::new(0, 0));
    let world = &fixture.world;
    fill_layer(world, FLOOR_Y, &vanilla_blocks::STONE);
    let boat = oak_boat(world, f64::from(FLOOR_Y + 1));
    let pig = pig_at(
        world,
        DVec3::new(CENTER + 0.5, f64::from(FLOOR_Y + 1), CENTER),
    );

    tick(&boat, 1);

    assert!(boat.has_passenger(pig.as_ref()), "the pig is picked up");
}

#[test]
fn a_mob_leaving_a_boat_on_land_steps_out_beside_it() {
    let fixture = test_world("boat_dismount", ChunkPos::new(0, 0));
    let world = &fixture.world;
    fill_layer(world, FLOOR_Y, &vanilla_blocks::STONE);
    let boat = oak_boat(world, f64::from(FLOOR_Y + 1));
    let boat_entity: SharedEntity = Arc::<BoatEntity>::clone(&boat);
    let pig = pig_at(world, DVec3::new(CENTER, f64::from(FLOOR_Y + 1), CENTER));
    assert!(pig.start_riding(&boat_entity));

    pig.stop_riding();

    let offset = pig.position() - boat.position();
    let horizontal = offset.x.hypot(offset.z);
    assert!(
        horizontal > f64::from(boat.base().dimensions().width) / 2.0,
        "the pig lands beside the boat, {horizontal} blocks out"
    );
    assert!((pig.position().y - f64::from(FLOOR_Y + 1)).abs() < 1.0e-6);
}

#[test]
fn only_a_seated_player_paddles() {
    let fixture = test_world("boat_paddles", ChunkPos::new(0, 0));
    let world = &fixture.world;
    let boat = oak_boat(world, f64::from(FLOOR_Y + 1));

    boat.set_paddle_state(true, false);

    assert!(
        !boat.paddle_state(false),
        "an empty boat has no one to paddle it"
    );
}

#[test]
fn a_broken_boat_drops_the_boat_it_was_placed_from() {
    let fixture = test_world("boat_drops", ChunkPos::new(0, 0));
    let world = &fixture.world;
    let Ok(boat) = create_entity_instance(
        world,
        &vanilla_entities::BIRCH_BOAT,
        DVec3::new(CENTER, f64::from(FLOOR_Y + 1), CENTER),
    ) else {
        panic!("birch boats have a factory");
    };
    assert!(world.try_add_entity(Arc::clone(&boat)).is_ok());

    assert!(boat.hurt(
        world,
        &DamageSource::environment(&vanilla_damage_types::GENERIC),
        BREAKING_DAMAGE,
    ));

    assert!(boat.is_removed());
    let drops = dropped_items(world, boat.position());
    assert_eq!(drops.len(), 1);
    let Some(item) = drops[0].downcast_ref::<ItemEntity>() else {
        panic!("a dropped item");
    };
    assert!(item.get_item().is(&vanilla_items::BIRCH_BOAT));
}

#[test]
fn the_paddle_packet_rows_the_boat_its_sender_steers() {
    let fixture = test_world("boat_paddle_packet", ChunkPos::new(0, 0));
    let world = &fixture.world;
    let boat = oak_boat(world, f64::from(FLOOR_Y + 1));
    let boat_entity: SharedEntity = Arc::<BoatEntity>::clone(&boat);
    let player = TestPlayerBuilder::new(Arc::clone(world), "Rower", next_entity_id()).build();
    assert!(world.add_player(Arc::clone(&player), ResetReason::InitialJoin));
    assert!(player.start_riding(&boat_entity));

    player.handle_paddle_boat(SPaddleBoat {
        left: true,
        right: false,
    });

    assert!(boat.paddle_state(false));
    assert!(!boat.paddle_state(true));
}

const CHEST_SLOTS_WITH_INVENTORY: usize = 27 + 36;
const STONE_COUNT: i32 = 5;

fn oak_chest_boat(world: &Arc<World>) -> Arc<ChestBoatEntity> {
    let boat = Arc::new(ChestBoatEntity::new(
        &vanilla_entities::OAK_CHEST_BOAT,
        next_entity_id(),
        DVec3::new(CENTER, f64::from(FLOOR_Y + 1), CENTER),
        Arc::downgrade(world),
        &vanilla_items::OAK_CHEST_BOAT,
    ));
    let entity: SharedEntity = Arc::<ChestBoatEntity>::clone(&boat);
    assert!(world.try_add_entity(entity).is_ok());
    boat
}

fn stash_stone(boat: &ChestBoatEntity) {
    boat.chest()
        .items()
        .lock()
        .set_item(3, ItemStack::with_count(&vanilla_items::STONE, STONE_COUNT));
}

#[test]
fn a_chest_boat_keeps_its_chest_through_save_and_load() {
    let fixture = test_world("chest_boat_save", ChunkPos::new(0, 0));
    let world = &fixture.world;
    let boat = oak_chest_boat(world);
    stash_stone(&boat);

    let mut nbt = NbtCompound::new();
    boat.save_additional(&mut nbt);
    let mut bytes = Vec::new();
    nbt.write(&mut bytes);
    let Ok(view) = read_compound(&mut Cursor::new(bytes.as_slice())) else {
        panic!("saved NBT reads back");
    };
    let loaded = oak_chest_boat(world);
    loaded.load_additional((&view).into());

    let items = loaded.chest().items().lock();
    assert!(items.get_item(3).is(&vanilla_items::STONE));
    assert_eq!(items.get_item(3).count(), STONE_COUNT);
}

#[test]
fn a_broken_chest_boat_drops_itself_and_its_chest() {
    let fixture = test_world("chest_boat_drops", ChunkPos::new(0, 0));
    let world = &fixture.world;
    let boat = oak_chest_boat(world);
    stash_stone(&boat);

    assert!(boat.hurt(
        world,
        &DamageSource::environment(&vanilla_damage_types::GENERIC),
        BREAKING_DAMAGE,
    ));

    let drops: Vec<ItemStack> = dropped_items(world, boat.position())
        .iter()
        .filter_map(|entity| {
            entity
                .downcast_ref::<ItemEntity>()
                .map(ItemEntity::get_item)
        })
        .collect();
    assert!(
        drops
            .iter()
            .any(|item| item.is(&vanilla_items::OAK_CHEST_BOAT))
    );
    let stone: i32 = drops
        .iter()
        .filter(|item| item.is(&vanilla_items::STONE))
        .map(ItemStack::count)
        .sum();
    assert_eq!(stone, STONE_COUNT, "the chest spills exactly once");
}

#[test]
fn a_sneaking_player_opens_the_chest_instead_of_boarding() {
    let fixture = test_world("chest_boat_open", ChunkPos::new(0, 0));
    let world = &fixture.world;
    let boat = oak_chest_boat(world);
    let player = TestPlayerBuilder::new(Arc::clone(world), "Looter", next_entity_id()).build();
    assert!(world.add_player(Arc::clone(&player), ResetReason::InitialJoin));
    player.snap_to(
        DVec3::new(CENTER + 1.0, f64::from(FLOOR_Y + 1), CENTER),
        0.0,
        0.0,
    );
    player.set_crouching(true);

    let result = boat.interact(&player, InteractionHand::MainHand, boat.position());

    assert_eq!(result, InteractionResult::Success);
    assert!(!boat.is_vehicle());
    assert_eq!(
        player.with_open_menu(|menu| menu.behavior().slot_count()),
        Some(CHEST_SLOTS_WITH_INVENTORY)
    );
}

#[test]
fn a_chest_boat_seats_one() {
    let fixture = test_world("chest_boat_one_seat", ChunkPos::new(0, 0));
    let world = &fixture.world;
    fill_layer(world, FLOOR_Y, &vanilla_blocks::STONE);
    let boat = oak_chest_boat(world);
    let boat_entity: SharedEntity = Arc::<ChestBoatEntity>::clone(&boat);
    let first = pig_at(world, boat.position());
    let second = pig_at(world, boat.position());

    assert!(first.start_riding(&boat_entity));
    assert!(!second.start_riding(&boat_entity));
}
