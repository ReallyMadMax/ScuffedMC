//! Vanilla `FrogspawnBlock`: frog eggs floating on water that hatch into tadpoles.

use std::sync::Arc;

use glam::DVec3;
use steel_macros::block_behavior;
use steel_protocol::packets::game::SoundSource;
use steel_registry::blocks::BlockRef;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::vanilla_block_tags::BlockTag;
use steel_registry::vanilla_fluid_tags::FluidTag;
use steel_registry::{sound_events, vanilla_entities};
use steel_utils::{BlockPos, BlockStateId, Direction};

use crate::behavior::block::BlockBehavior;
use crate::behavior::blocks::vegetation::vegetation_block::survival_update_shape;
use crate::behavior::context::BlockPlaceContext;
use crate::entity::Entity;
use crate::entity::{
    EntitySpawnError, InsideBlockEffectCollector, add_spawned_entity, create_entity_instance,
};
use crate::fluid::get_fluid_state_from_block;
use crate::world::{LevelReader, ScheduledTickAccess, World};

const MIN_TADPOLES_SPAWN: i32 = 2;
const MAX_TADPOLES_SPAWN: i32 = 5;
/// Vanilla `FrogspawnBlock.DEFAULT_MIN_HATCH_TICK_DELAY`, inclusive.
const MIN_HATCH_TICK_DELAY: i32 = 3600;
/// Vanilla `FrogspawnBlock.DEFAULT_MAX_HATCH_TICK_DELAY`, exclusive.
const MAX_HATCH_TICK_DELAY: i32 = 12_000;
/// Tadpoles hatch this far below the frogspawn, in the water.
const TADPOLE_SPAWN_DEPTH: f64 = 0.5;
/// Tadpoles hatch at least this far inside the block's sides.
const TADPOLE_POSITION_MIN_OFFSET: f64 = 0.2_f32 as f64;
const TADPOLE_POSITION_MAX_OFFSET: f64 = 0.799_999_997_019_767_8;
/// Hatched tadpoles face a random whole-degree yaw in this range.
const MIN_TADPOLE_Y_ROT: i32 = 1;
const MAX_TADPOLE_Y_ROT: i32 = 360;
const HATCH_VOLUME: f32 = 1.0;
const HATCH_PITCH: f32 = 1.0;

/// Frog eggs that only survive on top of water and hatch after a while.
#[block_behavior]
pub struct FrogspawnBlock {
    block: BlockRef,
}

impl FrogspawnBlock {
    /// Creates the frogspawn behavior.
    #[must_use]
    pub const fn new(block: BlockRef) -> Self {
        Self { block }
    }

    /// Whether frogspawn may rest on `pos`: a supporting fluid or block with nothing
    /// fluid above it.
    fn may_place_on(world: &dyn LevelReader, pos: BlockPos) -> bool {
        let state = world.get_block_state(pos);
        let fluid = get_fluid_state_from_block(state);
        let fluid_above = get_fluid_state_from_block(world.get_block_state(pos.above()));
        (fluid.fluid_id.has_tag(&FluidTag::SUPPORTS_FROGSPAWN)
            || state.get_block().has_tag(&BlockTag::SUPPORTS_FROGSPAWN))
            && fluid_above.is_empty()
    }

    fn hatch_delay() -> i32 {
        rand::random_range(MIN_HATCH_TICK_DELAY..MAX_HATCH_TICK_DELAY)
    }

    fn destroy_block(world: &Arc<World>, pos: BlockPos) {
        world.destroy_block(pos, false);
    }

    fn hatch_frogspawn(world: &Arc<World>, pos: BlockPos) {
        Self::destroy_block(world, pos);
        world.play_sound(
            &sound_events::BLOCK_FROGSPAWN_HATCH,
            SoundSource::Blocks,
            pos,
            HATCH_VOLUME,
            HATCH_PITCH,
            None,
        );
        Self::spawn_tadpoles(world, pos);
    }

    fn spawn_tadpoles(world: &Arc<World>, pos: BlockPos) {
        let tadpole_amount = rand::random_range(MIN_TADPOLES_SPAWN..=MAX_TADPOLES_SPAWN);
        for _ in 0..tadpole_amount {
            let position = DVec3::new(
                f64::from(pos.x()) + Self::random_tadpole_position_offset(),
                f64::from(pos.y()) - TADPOLE_SPAWN_DEPTH,
                f64::from(pos.z()) + Self::random_tadpole_position_offset(),
            );
            let tadpole = match create_entity_instance(world, &vanilla_entities::TADPOLE, position)
            {
                Ok(tadpole) => tadpole,
                Err(EntitySpawnError::Peaceful) => continue,
                Err(error) => {
                    log::warn!("Failed to hatch a tadpole at {pos:?}: {error:?}");
                    continue;
                }
            };
            let y_rot = rand::random_range(MIN_TADPOLE_Y_ROT..=MAX_TADPOLE_Y_ROT);
            tadpole.snap_to(position, y_rot as f32, 0.0);
            if let Some(mob) = tadpole.as_mob() {
                mob.set_persistence_required();
            }
            let _ = add_spawned_entity(world, tadpole);
        }
    }

    fn random_tadpole_position_offset() -> f64 {
        rand::random::<f64>().clamp(TADPOLE_POSITION_MIN_OFFSET, TADPOLE_POSITION_MAX_OFFSET)
    }
}

impl BlockBehavior for FrogspawnBlock {
    fn get_state_for_placement(&self, _context: &BlockPlaceContext<'_>) -> Option<BlockStateId> {
        Some(self.block.default_state())
    }

    fn can_survive(&self, _state: BlockStateId, world: &dyn LevelReader, pos: BlockPos) -> bool {
        Self::may_place_on(world, pos.below())
    }

    fn on_place(
        &self,
        _state: BlockStateId,
        world: &Arc<World>,
        pos: BlockPos,
        _old_state: BlockStateId,
        _moved_by_piston: bool,
    ) {
        let _ = world.schedule_block_tick_default(pos, self.block, Self::hatch_delay());
    }

    fn update_shape(
        &self,
        state: BlockStateId,
        world: &dyn ScheduledTickAccess,
        pos: BlockPos,
        _direction: Direction,
        _neighbor_pos: BlockPos,
        _neighbor_state: BlockStateId,
    ) -> BlockStateId {
        survival_update_shape(self, state, world, pos)
    }

    fn tick(&self, state: BlockStateId, world: &Arc<World>, pos: BlockPos) {
        if self.can_survive(state, world.as_ref(), pos) {
            Self::hatch_frogspawn(world, pos);
        } else {
            Self::destroy_block(world, pos);
        }
    }

    /// Only falling blocks break frogspawn by moving through it.
    fn entity_inside(
        &self,
        _state: BlockStateId,
        world: &Arc<World>,
        pos: BlockPos,
        entity: &dyn Entity,
        _effect_collector: &mut InsideBlockEffectCollector,
        _is_precise: bool,
    ) {
        if entity.entity_type() == &vanilla_entities::FALLING_BLOCK {
            Self::destroy_block(world, pos);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use glam::DVec3;
    use steel_registry::blocks::BlockRef;
    use steel_registry::blocks::block_state_ext::BlockStateExt as _;
    use steel_registry::{init_vanilla_registry, vanilla_blocks, vanilla_entities};
    use steel_utils::types::UpdateFlags;
    use steel_utils::{BlockPos, ChunkPos, WorldAabb};

    use crate::behavior::{BLOCK_BEHAVIORS, init_behaviors};
    use crate::entity::entities::{FallingBlockEntity, FrogEntity, TadpoleEntity};
    use crate::entity::{Entity, InsideBlockEffectCollector, init_entities, next_entity_id};
    use crate::test_support::{TestWorld, fresh_test_world, insert_ready_full_chunk};
    use crate::world::World;

    const WATER_Y: i32 = 63;
    const SPAWN_POS: BlockPos = BlockPos::new(8, WATER_Y + 1, 8);

    /// A chunk with a water layer at [`WATER_Y`] over a stone bed.
    fn pond(key: &'static str) -> TestWorld {
        init_vanilla_registry();
        init_behaviors();
        init_entities();
        let fixture = fresh_test_world(key);
        insert_ready_full_chunk(&fixture.world, ChunkPos::new(0, 0));
        for x in 0..16 {
            for z in 0..16 {
                set(
                    &fixture.world,
                    BlockPos::new(x, WATER_Y - 1, z),
                    &vanilla_blocks::STONE,
                );
                set(
                    &fixture.world,
                    BlockPos::new(x, WATER_Y, z),
                    &vanilla_blocks::WATER,
                );
            }
        }
        fixture
    }

    fn set(world: &Arc<World>, pos: BlockPos, block: BlockRef) {
        assert!(world.set_block(pos, block.default_state(), UpdateFlags::UPDATE_ALL));
    }

    fn can_survive(world: &Arc<World>, pos: BlockPos) -> bool {
        BLOCK_BEHAVIORS
            .get_behavior(&vanilla_blocks::FROGSPAWN)
            .can_survive(
                vanilla_blocks::FROGSPAWN.default_state(),
                world.as_ref(),
                pos,
            )
    }

    fn tadpoles(world: &World) -> Vec<Arc<dyn Entity>> {
        world.get_entities_of_class_matching(
            &WorldAabb::new(0.0, 0.0, 0.0, 16.0, 128.0, 16.0),
            |entity| entity.entity_type() == &vanilla_entities::TADPOLE,
        )
    }

    #[test]
    fn frogspawn_survives_only_on_top_of_open_water() {
        let fixture = pond("frogspawn_survival");
        let world = &fixture.world;

        assert!(can_survive(world, SPAWN_POS), "on the water surface");
        assert!(
            !can_survive(world, SPAWN_POS.below()),
            "not inside the water, on the stone bed"
        );

        set(world, SPAWN_POS, &vanilla_blocks::WATER);
        assert!(
            !can_survive(world, SPAWN_POS),
            "not under water, where fluid covers it"
        );
    }

    #[test]
    fn frogspawn_breaks_once_its_water_is_gone() {
        let fixture = pond("frogspawn_update_shape");
        let world = &fixture.world;
        set(world, SPAWN_POS, &vanilla_blocks::FROGSPAWN);

        set(world, SPAWN_POS.below(), &vanilla_blocks::STONE);

        assert!(world.get_block_state(SPAWN_POS).is_air());
    }

    #[test]
    fn placed_frogspawn_waits_for_its_scheduled_hatch() {
        let fixture = pond("frogspawn_schedule");
        let world = &fixture.world;

        set(world, SPAWN_POS, &vanilla_blocks::FROGSPAWN);

        assert!(world.has_scheduled_block_tick(SPAWN_POS, &vanilla_blocks::FROGSPAWN));
        assert!(tadpoles(world).is_empty(), "nothing hatches right away");
    }

    #[test]
    fn hatching_releases_two_to_five_persistent_tadpoles_into_the_water() {
        const MAX_TADPOLES: usize = 5;
        let fixture = pond("frogspawn_hatch");
        let world = &fixture.world;
        set(world, SPAWN_POS, &vanilla_blocks::FROGSPAWN);

        BLOCK_BEHAVIORS
            .get_behavior(&vanilla_blocks::FROGSPAWN)
            .tick(vanilla_blocks::FROGSPAWN.default_state(), world, SPAWN_POS);

        assert!(world.get_block_state(SPAWN_POS).is_air());
        let tadpoles = tadpoles(world);
        assert!(
            (2..=MAX_TADPOLES).contains(&tadpoles.len()),
            "{} tadpoles",
            tadpoles.len()
        );
        for tadpole in tadpoles {
            let position = tadpole.position();
            assert!((f64::from(SPAWN_POS.y()) - 0.5 - position.y).abs() < 1.0e-9);
            for (coordinate, block) in [(position.x, SPAWN_POS.x()), (position.z, SPAWN_POS.z())] {
                let offset = coordinate - f64::from(block);
                assert!((0.2..=0.8).contains(&offset), "offset {offset}");
            }
            let tadpole = tadpole.as_mob().expect("tadpoles are mobs");
            assert!(tadpole.is_persistence_required());
        }
    }

    #[test]
    fn frogspawn_that_lost_its_water_breaks_instead_of_hatching() {
        let fixture = pond("frogspawn_tick_unsupported");
        let world = &fixture.world;
        assert!(world.set_block(
            SPAWN_POS,
            vanilla_blocks::FROGSPAWN.default_state(),
            UpdateFlags::UPDATE_CLIENTS,
        ));
        assert!(world.set_block(
            SPAWN_POS.below(),
            vanilla_blocks::STONE.default_state(),
            UpdateFlags::UPDATE_CLIENTS,
        ));

        BLOCK_BEHAVIORS
            .get_behavior(&vanilla_blocks::FROGSPAWN)
            .tick(vanilla_blocks::FROGSPAWN.default_state(), world, SPAWN_POS);

        assert!(world.get_block_state(SPAWN_POS).is_air());
        assert!(tadpoles(world).is_empty());
    }

    fn entity_inside(world: &Arc<World>, entity: &dyn Entity) {
        BLOCK_BEHAVIORS
            .get_behavior(&vanilla_blocks::FROGSPAWN)
            .entity_inside(
                vanilla_blocks::FROGSPAWN.default_state(),
                world,
                SPAWN_POS,
                entity,
                &mut InsideBlockEffectCollector::default(),
                true,
            );
    }

    #[test]
    fn falling_blocks_break_frogspawn_but_frogs_and_tadpoles_do_not() {
        let fixture = pond("frogspawn_entity_inside");
        let world = &fixture.world;
        set(world, SPAWN_POS, &vanilla_blocks::FROGSPAWN);
        let position = SPAWN_POS.get_bottom_center();
        let frog = FrogEntity::new(
            &vanilla_entities::FROG,
            next_entity_id(),
            position,
            Arc::downgrade(world),
        );
        let tadpole = TadpoleEntity::new(
            &vanilla_entities::TADPOLE,
            next_entity_id(),
            position,
            Arc::downgrade(world),
        );

        entity_inside(world, &frog);
        entity_inside(world, &tadpole);
        assert_eq!(
            world.get_block_state(SPAWN_POS).get_block(),
            &vanilla_blocks::FROGSPAWN
        );

        let falling = FallingBlockEntity::new(
            &vanilla_entities::FALLING_BLOCK,
            next_entity_id(),
            position + DVec3::Y,
            Arc::downgrade(world),
        );
        entity_inside(world, &falling);
        assert!(world.get_block_state(SPAWN_POS).is_air());
        assert!(tadpoles(world).is_empty(), "broken frogspawn never hatches");
    }
}
