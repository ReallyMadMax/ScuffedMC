//! Glow squid darkening, saving, spawn rule and spawn-egg offspring.

use std::io::Cursor;
use std::sync::Arc;

use glam::DVec3;
use simdnbt::borrow::read_compound;
use simdnbt::owned::NbtCompound;
use steel_registry::blocks::BlockRef;
use steel_registry::item_stack::ItemStack;
use steel_registry::{
    init_vanilla_registry, vanilla_blocks, vanilla_damage_types, vanilla_entities, vanilla_items,
};
use steel_utils::types::UpdateFlags;
use steel_utils::{BlockPos, ChunkPos};

use super::super::GlowSquidEntity;
use crate::behavior::items::SpawnEggItem;
use crate::behavior::{InteractionResult, init_behaviors};
use crate::chunk::chunk_holder::ChunkHolder;
use crate::chunk::light::{LightSection, LightSectionData};
use crate::chunk::status::ChunkStatus;
use crate::entity::damage::DamageSource;
use crate::entity::entities::PigEntity;
use crate::entity::{
    Entity, EntitySpawnReason, LivingEntity, Mob, SharedEntity, SpawnPlacements, init_entities,
    next_entity_id,
};
use crate::test_support::{
    TestPlayerBuilder, TestWorld, fresh_test_world, insert_ready_full_chunk, legacy_random,
};
use crate::world::{LevelReader as _, World};

/// Vanilla `GlowSquid.hurtServer`: ticks a hurt glow squid stays dark.
const DARK_TICKS: i32 = 100;
/// Vanilla `checkGlowSquidSpawnRules`: glow squids spawn this far below sea level or deeper.
const SPAWN_DEPTH: i32 = 33;
const FLOOR_Y: i32 = 10;
/// Water reaches past the deepest spawn height, so only depth tells them apart.
const WATER_TOP_Y: i32 = 31;

fn init() {
    init_vanilla_registry();
    init_behaviors();
    init_entities();
}

fn set(world: &Arc<World>, pos: BlockPos, block: BlockRef) {
    assert!(world.set_block(pos, block.default_state(), UpdateFlags::UPDATE_ALL));
}

/// A water-filled pit in chunk (0, 0), from [`FLOOR_Y`] up to [`WATER_TOP_Y`].
fn pit(key: &'static str) -> (TestWorld, Arc<ChunkHolder>) {
    init();
    let fixture = fresh_test_world(key);
    let holder = insert_ready_full_chunk(&fixture.world, ChunkPos::new(0, 0));
    for x in 0..16 {
        for z in 0..16 {
            set(
                &fixture.world,
                BlockPos::new(x, FLOOR_Y, z),
                &vanilla_blocks::STONE,
            );
            for y in FLOOR_Y + 1..=WATER_TOP_Y {
                set(
                    &fixture.world,
                    BlockPos::new(x, y, z),
                    &vanilla_blocks::WATER,
                );
            }
        }
    }
    (fixture, holder)
}

fn spawn_glow_squid(world: &Arc<World>) -> Arc<GlowSquidEntity> {
    let squid = Arc::new(GlowSquidEntity::new(
        &vanilla_entities::GLOW_SQUID,
        next_entity_id(),
        DVec3::new(8.5, f64::from(FLOOR_Y + 5), 8.5),
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<GlowSquidEntity>::clone(&squid))
        .expect("the glow squid attaches to the loaded chunk");
    squid
}

fn attacker(world: &Arc<World>) -> SharedEntity {
    let pig: SharedEntity = Arc::new(PigEntity::new(
        &vanilla_entities::PIG,
        next_entity_id(),
        DVec3::new(9.5, f64::from(FLOOR_Y + 5), 8.5),
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::clone(&pig))
        .expect("the pig attaches to the loaded chunk");
    pig
}

#[test]
fn a_glow_squid_hurt_by_a_mob_goes_dark_and_brightens_tick_by_tick() {
    let (fixture, _holder) = pit("glow_squid_darkens");
    let world = &fixture.world;
    let squid = spawn_glow_squid(world);
    assert_eq!(squid.dark_ticks_remaining(), 0);

    let source = DamageSource::direct(&vanilla_damage_types::MOB_ATTACK, attacker(world));
    assert!(squid.hurt(world, &source, 1.0));
    assert_eq!(squid.dark_ticks_remaining(), DARK_TICKS);

    Arc::<GlowSquidEntity>::clone(&squid).tick();
    assert_eq!(squid.dark_ticks_remaining(), DARK_TICKS - 1);
}

#[test]
fn damage_without_an_attacking_mob_leaves_a_glow_squid_lit() {
    let (fixture, _holder) = pit("glow_squid_environment_damage");
    let world = &fixture.world;
    let squid = spawn_glow_squid(world);

    // Vanilla `Squid.hurtServer` reports no hurt without a mob to flee from, so
    // `GlowSquid.hurtServer` does not darken.
    let source = DamageSource::environment(&vanilla_damage_types::GENERIC);
    assert!(!squid.hurt(world, &source, 1.0));
    assert!(
        squid.get_health() < squid.get_max_health(),
        "the damage still lands"
    );
    assert_eq!(squid.dark_ticks_remaining(), 0);
}

#[test]
fn dark_ticks_save_and_load() {
    let (fixture, _holder) = pit("glow_squid_saving");
    let world = &fixture.world;
    let squid = spawn_glow_squid(world);
    let source = DamageSource::direct(&vanilla_damage_types::MOB_ATTACK, attacker(world));
    assert!(squid.hurt(world, &source, 1.0));

    let mut nbt = NbtCompound::new();
    squid.save_additional(&mut nbt);
    assert_eq!(nbt.int("DarkTicksRemaining"), Some(DARK_TICKS));
    assert!(
        nbt.int("Age").is_some(),
        "glow squids keep the ageable data"
    );

    let loaded = spawn_glow_squid(world);
    let mut bytes = Vec::new();
    nbt.write(&mut bytes);
    let borrowed = read_compound(&mut Cursor::new(bytes.as_slice()))
        .unwrap_or_else(|error| panic!("saved nbt reads back: {error}"));
    loaded.load_additional((&borrowed).into());
    assert_eq!(loaded.dark_ticks_remaining(), DARK_TICKS);
}

/// Turns off the sky light of the section holding `pos`.
fn darken(holder: &ChunkHolder, pos: BlockPos) {
    let Some(chunk) = holder.try_chunk(ChunkStatus::Empty) else {
        panic!("test chunk should be available");
    };
    let mut light = chunk.light_mut();
    let Some(section) = light.sky.section_mut(pos.y() >> 4) else {
        panic!("test section should be inside light range");
    };
    *section = LightSection::visible(LightSectionData::homogeneous(0));
}

#[test]
fn glow_squids_spawn_only_in_dark_water_deep_below_sea_level() {
    let (fixture, holder) = pit("glow_squid_spawn_rule");
    let world = &fixture.world;
    let deepest = world.sea_level() - SPAWN_DEPTH;
    let deep = BlockPos::new(8, deepest, 8);
    let check = |pos: BlockPos| {
        SpawnPlacements::check_spawn_rules(
            &vanilla_entities::GLOW_SQUID,
            world,
            EntitySpawnReason::Natural,
            pos,
            &mut legacy_random(0),
        )
    };

    assert!(!check(deep), "sky light still reaches the water");
    darken(&holder, deep);
    assert!(check(deep));
    assert!(!check(deep.above()), "too shallow");
    set(world, deep, &vanilla_blocks::STONE);
    assert!(!check(deep), "the spawn block itself must be water");
}

#[test]
fn a_glow_squid_spawn_egg_hatches_a_baby_glow_squid() {
    let (fixture, _holder) = pit("glow_squid_spawn_egg");
    let world = &fixture.world;
    let squid = spawn_glow_squid(world);
    let player = TestPlayerBuilder::new(Arc::clone(world), "Keeper", next_entity_id()).build();
    let mut egg = ItemStack::new(&vanilla_items::GLOW_SQUID_SPAWN_EGG);

    assert_eq!(
        SpawnEggItem::interact_with_mob(&mut egg, &player, squid.as_ref()),
        InteractionResult::SuccessServer
    );
    let babies =
        world.get_entities_of_class_matching(&squid.bounding_box().inflate(1.0), |entity| {
            entity.entity_type() == &vanilla_entities::GLOW_SQUID
                && entity.id() != squid.id()
                && entity.as_mob().is_some_and(<dyn Mob>::is_baby)
        });
    assert_eq!(babies.len(), 1, "a baby glow squid, not a squid, hatches");
}
