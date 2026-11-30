use std::io::Cursor;
use std::sync::Arc;

use glam::DVec3;
use simdnbt::borrow::read_compound;
use simdnbt::owned::NbtCompound;
use steel_registry::data_components::PotionContents;
use steel_registry::data_components::vanilla_components::POTION_CONTENTS;
use steel_registry::entity_type::EntityTypeRef;
use steel_registry::item_stack::ItemStack;
use steel_registry::{vanilla_entities, vanilla_items, vanilla_potions};
use steel_utils::{ChunkPos, Downcast as _, WorldAabb};

use super::OminousItemSpawnerEntity;
use crate::bootstrap::init_globals;
use crate::entity::entities::ItemEntity;
use crate::entity::{Entity, SharedEntity};
use crate::test_support::{TestWorld, fresh_test_world, insert_ready_full_chunk};
use crate::world::World;

const POSITION: DVec3 = DVec3::new(8.5, 70.0, 8.5);
/// Vanilla's longest spawn delay plus one tick.
const MAX_LIFETIME_TICKS: i32 = 121;
const SEARCH_SIZE: f64 = 8.0;
const SAVED_DELAY: i64 = 77;

fn fixture(name: &'static str) -> TestWorld {
    init_globals();
    let fixture = fresh_test_world(name);
    insert_ready_full_chunk(&fixture.world, ChunkPos::from_block_pos(POSITION.into()));
    fixture
}

fn spawn(world: &Arc<World>, item: ItemStack) -> Arc<OminousItemSpawnerEntity> {
    let spawner = OminousItemSpawnerEntity::create(world, item);
    let (yaw, pitch) = spawner.rotation();
    spawner.snap_to(POSITION, yaw, pitch);
    let spawner = Arc::new(spawner);
    assert!(
        world
            .try_add_entity(Arc::<OminousItemSpawnerEntity>::clone(&spawner))
            .is_ok()
    );
    spawner
}

fn tick_until_released(spawner: &Arc<OminousItemSpawnerEntity>) -> i32 {
    let mut ticks = 0;
    while !spawner.is_removed() {
        assert!(
            ticks < MAX_LIFETIME_TICKS,
            "item spawners release within 120 ticks"
        );
        spawner.advance_tick_count();
        Arc::clone(spawner).tick();
        ticks += 1;
    }
    ticks
}

fn nearby(world: &World, entity_type: EntityTypeRef) -> Vec<SharedEntity> {
    world.get_entities_in_aabb_matching(
        &WorldAabb::of_size(POSITION, SEARCH_SIZE, SEARCH_SIZE, SEARCH_SIZE),
        |entity| entity.entity_type() == entity_type,
    )
}

#[test]
fn plain_items_drop_once_the_delay_runs_out() {
    let fixture = fixture("ominous_item_spawner_drop");
    let world = &fixture.world;
    let spawner = spawn(world, ItemStack::new(&vanilla_items::DIAMOND));
    let delay = spawner.spawn_item_after_ticks();
    assert!((60..=120).contains(&delay));

    assert_eq!(i64::from(tick_until_released(&spawner)), delay);
    let items = nearby(world, &vanilla_entities::ITEM);
    assert_eq!(items.len(), 1);
    let Some(item) = items[0].downcast_ref::<ItemEntity>() else {
        panic!("dropped items are item entities");
    };
    assert!(item.get_item().is(&vanilla_items::DIAMOND));
    assert!(spawner.item().is_empty());
}

#[test]
fn projectile_items_are_shot_straight_down_by_the_spawner() {
    let fixture = fixture("ominous_item_spawner_shoot");
    let world = &fixture.world;
    let mut potion = ItemStack::new(&vanilla_items::LINGERING_POTION);
    potion.set(
        POTION_CONTENTS,
        PotionContents::of(&vanilla_potions::WEAVING),
    );
    let spawner = spawn(world, potion);

    tick_until_released(&spawner);
    assert!(nearby(world, &vanilla_entities::ITEM).is_empty());
    let potions = nearby(world, &vanilla_entities::LINGERING_POTION);
    assert_eq!(potions.len(), 1);
    assert!(potions[0].velocity().y < 0.0, "shot downward");
    let Some(projectile) = potions[0].as_projectile() else {
        panic!("lingering potions are projectiles");
    };
    assert_eq!(projectile.owner_uuid(), Some(spawner.uuid()));
}

#[test]
fn nbt_keeps_the_item_and_delay_and_omits_an_empty_item() {
    let fixture = fixture("ominous_item_spawner_nbt");
    let world = &fixture.world;
    let mut nbt = NbtCompound::new();
    spawn(world, ItemStack::new(&vanilla_items::WIND_CHARGE)).save_additional(&mut nbt);
    while nbt.remove("spawn_item_after_ticks").is_some() {}
    nbt.insert("spawn_item_after_ticks", SAVED_DELAY);

    let mut bytes = Vec::new();
    nbt.write(&mut bytes);
    let borrowed = read_compound(&mut Cursor::new(bytes.as_slice())).expect("readable NBT");
    let loaded = OminousItemSpawnerEntity::create(world, ItemStack::empty());
    loaded.load_additional((&borrowed).into());
    assert!(loaded.item().is(&vanilla_items::WIND_CHARGE));
    assert_eq!(loaded.spawn_item_after_ticks(), SAVED_DELAY);

    let mut empty = NbtCompound::new();
    OminousItemSpawnerEntity::create(world, ItemStack::empty()).save_additional(&mut empty);
    assert!(!empty.contains("item"));
    assert!(empty.contains("spawn_item_after_ticks"));
}
