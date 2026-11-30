use std::sync::Arc;

use glam::DVec3;
use steel_registry::blocks::BlockRef;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::item_stack::ItemStack;
use steel_registry::{vanilla_blocks, vanilla_entities, vanilla_items};
use steel_utils::types::{Difficulty, UpdateFlags};
use steel_utils::{BlockPos, ChunkPos, Downcast as _, WorldAabb};

use super::WitherSkullBlock;
use crate::bootstrap::init_globals;
use crate::entity::entities::WitherBossEntity;
use crate::entity::{Entity as _, LivingEntity as _, SharedEntity};
use crate::test_support::{TestWorld, fresh_test_world, insert_ready_full_chunk};
use crate::world::World;

/// The bottom of the soul sand T.
const LEG: BlockPos = BlockPos::new(8, 64, 8);

fn world(key: &'static str) -> TestWorld {
    init_globals();
    let fixture = fresh_test_world(key);
    insert_ready_full_chunk(&fixture.world, ChunkPos::new(0, 0));
    fixture
}

fn place(world: &Arc<World>, pos: BlockPos, block: BlockRef) {
    assert!(world.set_block(pos, block.default_state(), UpdateFlags::UPDATE_ALL));
}

/// The soul sand T along the x axis, with skulls on all but the last arm.
fn build_body(world: &Arc<World>) -> BlockPos {
    let arms = LEG.above();
    place(world, LEG, &vanilla_blocks::SOUL_SAND);
    for x in -1..=1 {
        place(world, arms.offset(x, 0, 0), &vanilla_blocks::SOUL_SOIL);
    }
    for x in -1..=0 {
        place(
            world,
            arms.offset(x, 1, 0),
            &vanilla_blocks::WITHER_SKELETON_SKULL,
        );
    }
    arms.offset(1, 1, 0)
}

fn withers(world: &World) -> Vec<SharedEntity> {
    world.get_entities_in_aabb_matching(
        &WorldAabb::of_size(LEG.get_center(), 8.0, 8.0, 8.0),
        |entity| entity.entity_type() == &vanilla_entities::WITHER,
    )
}

#[test]
fn the_last_skull_on_a_soul_sand_t_builds_a_charging_wither() {
    let fixture = world("wither_summon");
    let world = &fixture.world;
    let last_skull = build_body(world);
    place(
        world,
        last_skull,
        &vanilla_blocks::WITHER_SKELETON_WALL_SKULL,
    );

    WitherSkullBlock::check_spawn(world, last_skull);

    let built = withers(world);
    assert_eq!(built.len(), 1);
    let wither = built
        .first()
        .and_then(|wither| wither.downcast_ref::<WitherBossEntity>())
        .expect("a wither was built");
    assert_eq!(
        wither.position(),
        LEG.get_bottom_center() + DVec3::new(0.0, 0.55, 0.0)
    );
    // The T runs along x, so it faces along z.
    assert!((wither.rotation().0 - 90.0).abs() < f32::EPSILON);
    assert_eq!(wither.invulnerable_ticks(), 220);
    assert!((wither.get_health() - 100.0).abs() < f32::EPSILON);
    for pos in [LEG, LEG.above(), last_skull] {
        assert!(world.get_block_state(pos).is_air(), "{pos:?} was cleared");
    }
}

#[test]
fn peaceful_worlds_build_no_wither() {
    let fixture = world("wither_summon_peaceful");
    let world = &fixture.world;
    world.set_difficulty(Difficulty::Peaceful);
    let last_skull = build_body(world);
    place(world, last_skull, &vanilla_blocks::WITHER_SKELETON_SKULL);

    WitherSkullBlock::check_spawn(world, last_skull);

    assert!(withers(world).is_empty());
    assert!(!world.get_block_state(LEG).is_air());
}

#[test]
fn a_waiting_body_takes_only_a_wither_skull() {
    let fixture = world("wither_can_spawn");
    let world = &fixture.world;
    let last_skull = build_body(world);

    assert!(WitherSkullBlock::can_spawn_mob(
        world,
        last_skull,
        &ItemStack::new(&vanilla_items::WITHER_SKELETON_SKULL)
    ));
    assert!(!WitherSkullBlock::can_spawn_mob(
        world,
        last_skull,
        &ItemStack::new(&vanilla_items::SKELETON_SKULL)
    ));
}
