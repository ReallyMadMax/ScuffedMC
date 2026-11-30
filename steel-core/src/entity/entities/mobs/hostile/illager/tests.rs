use std::io::Cursor;
use std::sync::Arc;

use glam::DVec3;
use simdnbt::borrow::read_compound;
use simdnbt::owned::NbtCompound;
use steel_registry::data_components::vanilla_components::CHARGED_PROJECTILES;
use steel_registry::item_stack::ItemStack;
use steel_registry::{
    DyeColor, init_vanilla_registry, vanilla_blocks, vanilla_entities, vanilla_items,
};
use steel_utils::types::{Difficulty, InteractionHand, UpdateFlags};
use steel_utils::{BlockPos, ChunkPos, DowncastType, DowncastTypeKey};
use text_components::TextComponent;

use super::PillagerEntity;
use crate::behavior::init_behaviors;
use crate::behavior::items::CrossbowItem;
use crate::entity::entities::{EvokerFangsEntity, SheepEntity, VillagerEntity, ZombieEntity};
use crate::entity::{
    Entity, EntitySpawnReason, LivingEntity, Mob, PathfinderMob, Raid, Raider, RangedAttackMob,
    SharedEntity, init_entities, mob_item_use, next_entity_id,
};
use crate::inventory::equipment::EquipmentSlot;
use crate::test_support::{TestWorld, fresh_test_world, insert_ready_full_chunk};
use crate::world::World;

const PILLAGER_POS: DVec3 = DVec3::new(8.5, 64.0, 8.5);
/// Vanilla `getChargeDuration` without quick charge: `floor(1.25 * 20)`.
const CHARGE_TICKS: i32 = 25;

fn world(key: &'static str) -> TestWorld {
    init_vanilla_registry();
    init_behaviors();
    init_entities();
    let fixture = fresh_test_world(key);
    insert_ready_full_chunk(&fixture.world, ChunkPos::new(0, 0));
    fixture.world.set_difficulty(Difficulty::Normal);
    fixture
}

fn pillager(world: &Arc<World>) -> Arc<PillagerEntity> {
    let pillager = Arc::new(PillagerEntity::new(
        &vanilla_entities::PILLAGER,
        next_entity_id(),
        PILLAGER_POS,
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<PillagerEntity>::clone(&pillager))
        .expect("the pillager attaches to the loaded chunk");
    pillager
}

fn arrows_near(world: &World, pillager: &PillagerEntity) -> usize {
    world
        .get_entities_in_aabb_matching(&pillager.bounding_box().inflate(8.0), |entity| {
            entity.entity_type() == &vanilla_entities::ARROW
        })
        .len()
}

#[test]
fn a_pillager_spawns_with_a_crossbow() {
    let fixture = world("pillager_crossbow");
    let world = &fixture.world;
    let pillager = pillager(world);
    let difficulty = world.get_current_difficulty_at(pillager.block_position());
    let _ = pillager.finalize_spawn(world, difficulty, EntitySpawnReason::Natural, None);
    assert!(
        pillager
            .equipment_in_slot(EquipmentSlot::MainHand)
            .is(&vanilla_items::CROSSBOW)
    );
}

#[test]
fn a_crossbow_takes_a_second_and_a_quarter_to_load() {
    let fixture = world("crossbow_charge_time");
    let world = &fixture.world;
    let pillager = pillager(world);
    let crossbow = ItemStack::new(&vanilla_items::CROSSBOW);
    assert_eq!(
        CrossbowItem::charge_duration(&crossbow, pillager.as_ref()),
        CHARGE_TICKS
    );
}

#[test]
fn holding_a_crossbow_in_use_loads_it_and_firing_unloads_it() {
    let fixture = world("crossbow_load_fire");
    let world = &fixture.world;
    let pillager = pillager(world);
    let entity: SharedEntity = Arc::<PillagerEntity>::clone(&pillager);
    pillager.living_base().equipment().lock().set(
        EquipmentSlot::MainHand,
        ItemStack::new(&vanilla_items::CROSSBOW),
    );

    mob_item_use::start_using_item(pillager.as_ref(), InteractionHand::MainHand);
    for _ in 0..CHARGE_TICKS {
        mob_item_use::tick_using_item(pillager.as_ref(), &entity);
    }
    mob_item_use::release_using_item(pillager.as_ref(), &entity);
    let crossbow = pillager.equipment_in_slot(EquipmentSlot::MainHand);
    assert!(
        CrossbowItem::is_charged(&crossbow),
        "a full draw loads an arrow"
    );
    assert!(!pillager.living_base().is_using_item());

    let target: SharedEntity = pillager_target(world);
    RangedAttackMob::perform_ranged_attack(pillager.as_ref(), &entity, &target, 1.0);

    let crossbow = pillager.equipment_in_slot(EquipmentSlot::MainHand);
    assert!(!CrossbowItem::is_charged(&crossbow));
    assert!(
        crossbow
            .get(CHARGED_PROJECTILES)
            .is_none_or(|projectiles| projectiles.items().is_empty())
    );
    assert_eq!(arrows_near(world, &pillager), 1);
    assert!(
        crossbow.get_damage_value() > 0,
        "the shot wears the crossbow"
    );
}

#[test]
fn releasing_early_leaves_the_crossbow_empty() {
    let fixture = world("crossbow_early_release");
    let world = &fixture.world;
    let pillager = pillager(world);
    let entity: SharedEntity = Arc::<PillagerEntity>::clone(&pillager);
    pillager.living_base().equipment().lock().set(
        EquipmentSlot::MainHand,
        ItemStack::new(&vanilla_items::CROSSBOW),
    );
    mob_item_use::start_using_item(pillager.as_ref(), InteractionHand::MainHand);
    for _ in 0..CHARGE_TICKS / 2 {
        mob_item_use::tick_using_item(pillager.as_ref(), &entity);
    }
    mob_item_use::release_using_item(pillager.as_ref(), &entity);
    assert!(!CrossbowItem::is_charged(
        &pillager.equipment_in_slot(EquipmentSlot::MainHand)
    ));
}

fn pillager_target(world: &Arc<World>) -> Arc<ZombieEntity> {
    let zombie = Arc::new(ZombieEntity::new(
        &vanilla_entities::ZOMBIE,
        next_entity_id(),
        PILLAGER_POS + DVec3::new(6.0, 0.0, 0.0),
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<ZombieEntity>::clone(&zombie))
        .expect("the target attaches to the loaded chunk");
    zombie
}

#[test]
fn illagers_ally_with_illagers_only() {
    let fixture = world("pillager_allies");
    let world = &fixture.world;
    let pillager = pillager(world);
    let other = self::pillager(world);
    let zombie = pillager_target(world);
    assert!(pillager.is_allied_to(other.as_ref()));
    assert!(!pillager.is_allied_to(zombie.as_ref()));
}

#[test]
fn illagers_spare_baby_villagers() {
    let fixture = world("pillager_baby_villager");
    let world = &fixture.world;
    let pillager = pillager(world);
    let villager = Arc::new(VillagerEntity::new(
        &vanilla_entities::VILLAGER,
        next_entity_id(),
        PILLAGER_POS + DVec3::new(2.0, 0.0, 0.0),
        Arc::downgrade(world),
    ));
    assert!(Mob::can_attack(pillager.as_ref(), villager.as_ref()));
    villager.set_baby(true);
    assert!(!Mob::can_attack(pillager.as_ref(), villager.as_ref()));
}

#[test]
fn pillagers_have_no_favourite_ground() {
    let fixture = world("pillager_walk_target");
    let world = &fixture.world;
    let pillager = pillager(world);
    let value = PathfinderMob::get_walk_target_value_in(
        pillager.as_ref(),
        pillager.block_position(),
        world.as_ref(),
    );
    assert!(value.abs() < f32::EPSILON);
}

fn vindicator(world: &Arc<World>) -> Arc<super::VindicatorEntity> {
    let vindicator = Arc::new(super::VindicatorEntity::new(
        &vanilla_entities::VINDICATOR,
        next_entity_id(),
        PILLAGER_POS,
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<super::VindicatorEntity>::clone(&vindicator))
        .expect("the vindicator attaches to the loaded chunk");
    vindicator
}

#[test]
fn a_vindicator_outside_a_raid_spawns_with_an_iron_axe() {
    let fixture = world("vindicator_axe");
    let world = &fixture.world;
    let vindicator = vindicator(world);
    let difficulty = world.get_current_difficulty_at(vindicator.block_position());
    let _ = vindicator.finalize_spawn(world, difficulty, EntitySpawnReason::Natural, None);
    assert!(
        vindicator
            .equipment_in_slot(EquipmentSlot::MainHand)
            .is(&vanilla_items::IRON_AXE)
    );
}

#[test]
fn a_vindicator_joining_a_raid_gets_its_axe_from_the_raid() {
    let fixture = world("vindicator_raid_axe");
    let world = &fixture.world;
    let vindicator = vindicator(world);
    let raid = Arc::new(Raid::new(vindicator.block_position(), Difficulty::Normal));
    let entity: SharedEntity = Arc::<super::VindicatorEntity>::clone(&vindicator);
    raid.join_raid(world, 1, &entity, None, true);
    let difficulty = world.get_current_difficulty_at(vindicator.block_position());
    let _ = vindicator.finalize_spawn(world, difficulty, EntitySpawnReason::Event, None);
    assert!(
        vindicator
            .equipment_in_slot(EquipmentSlot::MainHand)
            .is_empty(),
        "raiders get their gear from the raid"
    );
    Raider::apply_raid_buffs(vindicator.as_ref(), world, 1, false);
    assert!(
        vindicator
            .equipment_in_slot(EquipmentSlot::MainHand)
            .is(&vanilla_items::IRON_AXE)
    );
}

#[test]
fn a_vindicator_named_johnny_stays_johnny() {
    let fixture = world("vindicator_johnny");
    let world = &fixture.world;
    let vindicator = vindicator(world);
    assert!(!vindicator.is_johnny());
    vindicator.set_custom_name(Some(TextComponent::plain("Johnny")));
    assert!(vindicator.is_johnny());
    vindicator.set_custom_name(Some(TextComponent::plain("Bob")));
    assert!(vindicator.is_johnny(), "renaming does not undo it");

    let mut nbt = NbtCompound::new();
    vindicator.save_additional(&mut nbt);
    let mut bytes = Vec::new();
    nbt.write(&mut bytes);
    let borrowed =
        read_compound(&mut Cursor::new(bytes.as_slice())).expect("the saved vindicator reads back");
    let loaded = self::vindicator(world);
    loaded.load_additional((&borrowed).into());
    assert!(loaded.is_johnny());
}

fn evoker(world: &Arc<World>) -> Arc<super::EvokerEntity> {
    let evoker = Arc::new(super::EvokerEntity::new(
        &vanilla_entities::EVOKER,
        next_entity_id(),
        PILLAGER_POS,
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<super::EvokerEntity>::clone(&evoker))
        .expect("the evoker attaches to the loaded chunk");
    evoker
}

/// A stone floor two chunks wide under the spawn spot, for fangs to rise from.
fn stone_floor(world: &Arc<World>) {
    insert_ready_full_chunk(world, ChunkPos::new(1, 0));
    for x in 0..32 {
        for z in 0..16 {
            let _ = world.set_block(
                BlockPos::new(x, 63, z),
                vanilla_blocks::STONE.default_state(),
                UpdateFlags::UPDATE_NONE,
            );
        }
    }
}

fn count_of(world: &World, around: &dyn Entity, key: DowncastTypeKey) -> usize {
    world
        .get_entities_in_aabb_matching(&around.bounding_box().inflate(24.0), |entity| {
            entity.downcast_type_key() == key
        })
        .len()
}

#[test]
fn far_targets_get_a_line_of_sixteen_fangs() {
    let fixture = world("evoker_fang_line");
    let world = &fixture.world;
    stone_floor(world);
    let evoker = self::evoker(world);
    let entity: SharedEntity = Arc::<super::EvokerEntity>::clone(&evoker);
    let target: SharedEntity = pillager_target(world);
    let _ = evoker.set_target(Some(&target));

    evoker.cast_fangs(&entity);

    assert_eq!(
        count_of(
            world,
            evoker.as_ref(),
            <EvokerFangsEntity as DowncastType>::TYPE_KEY
        ),
        16
    );
}

#[test]
fn a_summon_brings_three_vexes_bound_to_the_evoker() {
    let fixture = world("evoker_summon");
    let world = &fixture.world;
    let evoker = self::evoker(world);
    let entity: SharedEntity = Arc::<super::EvokerEntity>::clone(&evoker);

    evoker.summon_vexes(&entity);

    let vexes = world
        .get_entities_in_aabb_matching(&evoker.bounding_box().inflate(8.0), |entity| {
            entity.entity_type() == &vanilla_entities::VEX
        });
    assert_eq!(vexes.len(), 3);
    for vex in &vexes {
        let vex = vex.as_ownable_entity().expect("a vex is ownable");
        assert_eq!(vex.owner().map(|owner| owner.id()), Some(evoker.id()));
        assert!(evoker.is_allied_to(vex));
    }
}

#[test]
fn wololo_turns_a_blue_sheep_red() {
    let fixture = world("evoker_wololo");
    let world = &fixture.world;
    let evoker = self::evoker(world);
    let sheep = Arc::new(SheepEntity::new(
        &vanilla_entities::SHEEP,
        next_entity_id(),
        PILLAGER_POS + DVec3::new(3.0, 0.0, 0.0),
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<SheepEntity>::clone(&sheep))
        .expect("the sheep attaches");
    sheep.set_color(DyeColor::Blue);
    let sheep_entity: SharedEntity = Arc::<SheepEntity>::clone(&sheep);
    evoker.set_wololo_target(Some(sheep_entity));

    evoker.perform_wololo();

    assert_eq!(sheep.color(), DyeColor::Red);
}

#[test]
fn the_illusioner_spawns_with_a_bow() {
    let fixture = world("illusioner_bow");
    let world = &fixture.world;
    let illusioner = Arc::new(super::IllusionerEntity::new(
        &vanilla_entities::ILLUSIONER,
        next_entity_id(),
        PILLAGER_POS,
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<super::IllusionerEntity>::clone(&illusioner))
        .expect("the illusioner attaches");
    let difficulty = world.get_current_difficulty_at(illusioner.block_position());
    let _ = illusioner.finalize_spawn(world, difficulty, EntitySpawnReason::Natural, None);
    assert!(
        illusioner
            .equipment_in_slot(EquipmentSlot::MainHand)
            .is(&vanilla_items::BOW)
    );
}
