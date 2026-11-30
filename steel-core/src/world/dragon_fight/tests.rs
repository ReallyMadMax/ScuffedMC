use std::sync::Arc;

use glam::DVec3;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::{
    vanilla_blocks, vanilla_damage_types, vanilla_dimension_types, vanilla_entities,
};
use steel_utils::types::UpdateFlags;
use steel_utils::{BlockPos, ChunkPos, Direction, Downcast as _};

use super::{DragonRespawnStage, EnderDragonFight, GATEWAY_COUNT};
use crate::bootstrap::init_globals;
use crate::entity::damage::DamageSource;
use crate::entity::entities::{EndCrystalEntity, EnderDragonEntity};
use crate::entity::{Entity as _, LivingEntity, SharedEntity, next_entity_id, reserve_entity_ids};
use crate::test_support::{
    TestWorld, fresh_test_world, fresh_test_world_with_dimension_type, insert_ready_full_chunk,
};
use crate::world::World;

/// The podium column sits at the origin; these chunks cover it and its rim.
const ARENA_CHUNKS: [(i32, i32); 4] = [(-1, -1), (-1, 0), (0, -1), (0, 0)];

fn end_world(key: &'static str) -> TestWorld {
    init_globals();
    let fixture =
        fresh_test_world_with_dimension_type("minecraft", key, &vanilla_dimension_types::THE_END);
    for (x, z) in ARENA_CHUNKS {
        insert_ready_full_chunk(&fixture.world, ChunkPos::new(x, z));
    }
    fixture
}

fn fight(world: &World) -> &EnderDragonFight {
    world.dragon_fight().expect("the End has a dragon fight")
}

fn dragon_for(world: &Arc<World>, fight: &EnderDragonFight) -> Arc<EnderDragonEntity> {
    let ids = reserve_entity_ids(9);
    let dragon = Arc::new(EnderDragonEntity::new(
        &vanilla_entities::ENDER_DRAGON,
        ids.first(),
        DVec3::new(0.5, 100.0, 0.5),
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<EnderDragonEntity>::clone(&dragon))
        .expect("dragon should attach");
    dragon.set_in_fight(true);
    fight.state.lock().dragon_uuid = Some(dragon.uuid());
    dragon
}

fn crystal_at(world: &Arc<World>, pos: BlockPos) -> SharedEntity {
    let crystal: SharedEntity = Arc::new(EndCrystalEntity::new(
        &vanilla_entities::END_CRYSTAL,
        next_entity_id(),
        pos.get_bottom_center(),
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::clone(&crystal))
        .expect("crystal should attach");
    crystal
}

#[test]
fn only_dimensions_with_a_dragon_fight_get_one() {
    init_globals();
    let overworld = fresh_test_world("dragon_fight_overworld");
    assert!(overworld.world.dragon_fight().is_none());
    let end = end_world("dragon_fight_end");
    assert!(end.world.dragon_fight().is_some());
}

#[test]
fn the_gateway_order_is_a_seeded_shuffle() {
    let first = EnderDragonFight::new_default(12_345).remaining_gateways();
    let again = EnderDragonFight::new_default(12_345).remaining_gateways();
    let mut sorted = first.clone();
    sorted.sort_unstable();

    assert_eq!(first, again);
    assert_eq!(sorted, (0..GATEWAY_COUNT).collect::<Vec<_>>());
    assert_ne!(first, sorted);
}

#[test]
fn the_boss_bar_follows_the_dragons_health() {
    let fixture = end_world("dragon_fight_boss_bar");
    let world = &fixture.world;
    let fight = fight(world);
    let dragon = dragon_for(world, fight);
    LivingEntity::set_health(dragon.as_ref(), 50.0);

    fight.update_dragon(&dragon);

    assert!((fight.boss_bar_progress() - 0.25).abs() < f32::EPSILON);
}

#[test]
fn killing_the_dragon_opens_the_portal_and_leaves_the_egg() {
    let fixture = end_world("dragon_fight_killed");
    let world = &fixture.world;
    let fight = fight(world);
    let dragon = dragon_for(world, fight);

    fight.set_dragon_killed(world, &dragon);

    assert!(fight.is_dragon_killed());
    assert!(fight.has_previously_killed_dragon());
    assert_eq!(fight.remaining_gateways().len(), GATEWAY_COUNT as usize - 1);
    let portal = fight
        .exit_portal_location()
        .expect("the exit portal is placed");
    assert_eq!(
        world.get_block_state(portal).get_block(),
        &vanilla_blocks::BEDROCK
    );
    assert_eq!(
        world
            .get_block_state(BlockPos::new(portal.x() + 1, portal.y(), portal.z()))
            .get_block(),
        &vanilla_blocks::END_PORTAL
    );
    let egg = (portal.y()..portal.y() + 8)
        .map(|y| BlockPos::new(portal.x(), y, portal.z()))
        .find(|pos| world.get_block_state(*pos).get_block() == &vanilla_blocks::DRAGON_EGG);
    assert!(egg.is_some(), "the first dragon leaves an egg");
}

#[test]
fn four_crystals_around_the_portal_start_the_respawn() {
    let fixture = end_world("dragon_fight_respawn");
    let world = &fixture.world;
    let fight = fight(world);
    let dragon = dragon_for(world, fight);
    fight.set_dragon_killed(world, &dragon);
    let centre = fight
        .exit_portal_location()
        .expect("the exit portal is placed")
        .above();
    let mut crystals = Vec::new();
    for direction in [
        Direction::North,
        Direction::East,
        Direction::South,
        Direction::West,
    ] {
        assert!(fight.respawn_stage().is_none());
        crystals.push(crystal_at(world, centre.relative_n(direction, 3)));
        fight.try_respawn(world);
    }

    assert_eq!(fight.respawn_stage(), Some(DragonRespawnStage::Start));

    assert!(fight.tick_respawn(world));
    assert_eq!(
        fight.respawn_stage(),
        Some(DragonRespawnStage::PreparingToSummonPillars)
    );
    let beam = crystals[0]
        .downcast_ref::<EndCrystalEntity>()
        .and_then(EndCrystalEntity::beam_target);
    assert_eq!(beam, Some(BlockPos::new(0, 128, 0)));

    let source = DamageSource::environment(&vanilla_damage_types::GENERIC);
    fight.on_crystal_destroyed(world, &crystals[0], &source);
    assert!(fight.respawn_stage().is_none());
}

#[test]
fn crystals_in_a_dragon_fight_keep_a_fire_lit() {
    let fixture = end_world("dragon_fight_crystal_fire");
    let world = &fixture.world;
    let pos = BlockPos::new(2, 70, 2);
    assert!(world.set_block(
        pos.below(),
        vanilla_blocks::BEDROCK.default_state(),
        UpdateFlags::UPDATE_ALL,
    ));
    let crystal = crystal_at(world, pos);

    Arc::clone(&crystal).tick();

    assert_eq!(
        world.get_block_state(pos).get_block(),
        &vanilla_blocks::FIRE
    );
}
