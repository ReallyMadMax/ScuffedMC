//! Vanilla `SnifferEggBlock`: an egg that cracks on a schedule and hatches a
//! baby sniffer.

use std::sync::Arc;

use steel_macros::block_behavior;
use steel_protocol::packets::game::SoundSource;
use steel_registry::blocks::BlockRef;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::{BlockStateProperties, IntProperty};
use steel_registry::vanilla_block_tags::BlockTag;
use steel_registry::{level_events, sound_events, vanilla_entities, vanilla_game_events};
use steel_utils::types::UpdateFlags;
use steel_utils::{BlockPos, BlockStateId};

use crate::behavior::block::BlockBehavior;
use crate::behavior::context::BlockPlaceContext;
use crate::entity::ai::path::PathComputationType;
use crate::entity::{add_spawned_entity, create_entity_instance};
use crate::world::game_event::GameEventContext;
use crate::world::{LevelReader, World};

/// Vanilla `SnifferEggBlock.MAX_HATCH_LEVEL`: the egg hatches on its next tick.
const MAX_HATCH_LEVEL: u8 = 2;
const HATCH: &IntProperty = &BlockStateProperties::HATCH;
const REGULAR_HATCH_TIME_TICKS: i32 = 24_000;
const BOOSTED_HATCH_TIME_TICKS: i32 = 12_000;
/// The hatch time is split evenly over the egg's stages.
const HATCH_STAGES: i32 = 3;
/// Vanilla `SnifferEggBlock.RANDOM_HATCH_OFFSET_TICKS`, exclusive.
const RANDOM_HATCH_OFFSET_TICKS: i32 = 300;
const SOUND_VOLUME: f32 = 0.7;
const SOUND_MIN_PITCH: f32 = 0.9;
const SOUND_PITCH_SPREAD: f32 = 0.2;
/// Hatchlings face a random yaw below this, in degrees.
const MAX_HATCHLING_Y_ROT: f32 = 360.0;
const EGG_CRACK_EVENT_DATA: i32 = 0;

/// Behavior for the sniffer egg.
#[block_behavior]
pub struct SnifferEggBlock {
    block: BlockRef,
}

impl SnifferEggBlock {
    /// Creates the sniffer egg behavior.
    #[must_use]
    pub const fn new(block: BlockRef) -> Self {
        Self { block }
    }

    /// The egg's cracking stage, from 0 up to [`MAX_HATCH_LEVEL`].
    fn hatch_level(state: BlockStateId) -> u8 {
        state.get_value(HATCH)
    }

    fn is_ready_to_hatch(state: BlockStateId) -> bool {
        Self::hatch_level(state) == MAX_HATCH_LEVEL
    }

    /// Whether the block below `pos` speeds up hatching.
    fn hatch_boost(world: &dyn LevelReader, pos: BlockPos) -> bool {
        world
            .get_block_state(pos.below())
            .get_block()
            .has_tag(&BlockTag::SNIFFER_EGG_HATCH_BOOST)
    }

    fn sound_pitch() -> f32 {
        SOUND_MIN_PITCH + rand::random::<f32>() * SOUND_PITCH_SPREAD
    }

    fn hatch(world: &Arc<World>, pos: BlockPos) {
        let spawn_at = pos.get_center();
        let sniffer = match create_entity_instance(world, &vanilla_entities::SNIFFER, spawn_at) {
            Ok(sniffer) => sniffer,
            Err(error) => {
                log::warn!("Failed to hatch a sniffer at {pos:?}: {error:?}");
                return;
            }
        };
        if let Some(mob) = sniffer.as_mob() {
            mob.set_baby(true);
        }
        let y_rot = steel_math::wrap_degrees(rand::random::<f32>() * MAX_HATCHLING_Y_ROT);
        sniffer.snap_to(spawn_at, y_rot, 0.0);
        let _ = add_spawned_entity(world, sniffer);
    }
}

impl BlockBehavior for SnifferEggBlock {
    fn get_state_for_placement(&self, _context: &BlockPlaceContext<'_>) -> Option<BlockStateId> {
        Some(self.block.default_state())
    }

    fn tick(&self, state: BlockStateId, world: &Arc<World>, pos: BlockPos) {
        if !Self::is_ready_to_hatch(state) {
            world.play_sound(
                &sound_events::BLOCK_SNIFFER_EGG_CRACK,
                SoundSource::Blocks,
                pos,
                SOUND_VOLUME,
                Self::sound_pitch(),
                None,
            );
            world.set_block(
                pos,
                state.set_value(HATCH, Self::hatch_level(state) + 1),
                UpdateFlags::UPDATE_CLIENTS,
            );
            return;
        }

        world.play_sound(
            &sound_events::BLOCK_SNIFFER_EGG_HATCH,
            SoundSource::Blocks,
            pos,
            SOUND_VOLUME,
            Self::sound_pitch(),
            None,
        );
        world.destroy_block(pos, false);
        Self::hatch(world, pos);
    }

    /// Schedules the next stage, sooner on a boost block. Cracking replaces the
    /// state, which runs this again for the following stage.
    fn on_place(
        &self,
        state: BlockStateId,
        world: &Arc<World>,
        pos: BlockPos,
        _old_state: BlockStateId,
        _moved_by_piston: bool,
    ) {
        let boosted = Self::hatch_boost(world.as_ref(), pos);
        if boosted {
            world.level_event(
                level_events::PARTICLES_EGG_CRACK,
                pos,
                EGG_CRACK_EVENT_DATA,
                None,
            );
        }

        let hatch_time = if boosted {
            BOOSTED_HATCH_TIME_TICKS
        } else {
            REGULAR_HATCH_TIME_TICKS
        };
        let progression_tick_delay = hatch_time / HATCH_STAGES;
        world.game_event(
            &vanilla_game_events::BLOCK_PLACE,
            pos,
            &GameEventContext::new(None, Some(state)),
        );
        world.schedule_block_tick_default(
            pos,
            self.block,
            progression_tick_delay + rand::random_range(0..RANDOM_HATCH_OFFSET_TICKS),
        );
    }

    fn is_pathfindable(
        &self,
        _state: BlockStateId,
        _computation_type: PathComputationType,
    ) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use steel_registry::blocks::BlockRef;
    use steel_registry::blocks::block_state_ext::BlockStateExt as _;
    use steel_registry::blocks::properties::BlockStateProperties;
    use steel_registry::{init_vanilla_registry, vanilla_blocks, vanilla_entities};
    use steel_utils::types::UpdateFlags;
    use steel_utils::{BlockPos, ChunkPos, WorldAabb};

    use crate::behavior::init_behaviors;
    use crate::entity::{SharedEntity, init_entities};
    use crate::test_support::{
        TestWorld, advance_test_game_time_to, fresh_test_world, insert_ready_full_chunk,
    };
    use crate::world::World;

    const EGG_POS: BlockPos = BlockPos::new(8, 64, 8);
    /// Vanilla `SnifferEggBlock.RANDOM_HATCH_OFFSET_TICKS`, exclusive.
    const RANDOM_HATCH_OFFSET_TICKS: i32 = 300;
    /// A third of vanilla's regular and boosted hatch times.
    const REGULAR_STAGE_TICKS: i32 = 8000;
    const BOOSTED_STAGE_TICKS: i32 = 4000;
    const BABY_START_AGE: i32 = -48_000;

    fn nest(key: &'static str, below: BlockRef) -> TestWorld {
        init_vanilla_registry();
        init_behaviors();
        init_entities();
        let fixture = fresh_test_world(key);
        insert_ready_full_chunk(&fixture.world, ChunkPos::from_block_pos(EGG_POS));
        set(&fixture.world, EGG_POS.below(), below);
        fixture
    }

    fn set(world: &Arc<World>, pos: BlockPos, block: BlockRef) {
        assert!(world.set_block(pos, block.default_state(), UpdateFlags::UPDATE_ALL));
    }

    /// Ticks until the egg's scheduled tick runs, or `None` without one.
    fn scheduled_delay(world: &Arc<World>) -> Option<i32> {
        world
            .chunk_map
            .with_full_chunk(ChunkPos::from_block_pos(EGG_POS), |chunk| {
                chunk.scheduled_tick_snapshot()
            })
            .and_then(|snapshot| {
                snapshot
                    .block
                    .iter()
                    .find(|tick| {
                        tick.pos == EGG_POS && tick.tick_type == &vanilla_blocks::SNIFFER_EGG
                    })
                    .map(|tick| tick.delay)
            })
    }

    fn hatch_level(world: &World) -> u8 {
        world
            .get_block_state(EGG_POS)
            .get_value(&BlockStateProperties::HATCH)
    }

    /// Waits out the egg's scheduled tick and runs it as the chunk tick does.
    fn run_scheduled_tick(world: &Arc<World>) {
        let delay = scheduled_delay(world).expect("the egg has a tick scheduled");
        let due = world.game_time() + i64::from(delay);
        advance_test_game_time_to(world, due);
        world
            .chunk_map
            .tick_game(world, due.cast_unsigned(), 0, true);
    }

    fn sniffers(world: &World) -> Vec<SharedEntity> {
        world.get_entities_of_class_matching(
            &WorldAabb::new(0.0, 0.0, 0.0, 16.0, 128.0, 16.0),
            |entity| entity.entity_type() == &vanilla_entities::SNIFFER,
        )
    }

    #[test]
    fn placed_eggs_schedule_their_next_stage_after_a_third_of_the_hatch_time() {
        for (below, stage_ticks) in [
            (&vanilla_blocks::STONE, REGULAR_STAGE_TICKS),
            (&vanilla_blocks::MOSS_BLOCK, BOOSTED_STAGE_TICKS),
        ] {
            let fixture = nest("sniffer_egg_schedule", below);
            set(&fixture.world, EGG_POS, &vanilla_blocks::SNIFFER_EGG);

            let delay = scheduled_delay(&fixture.world);
            assert!(
                delay.is_some_and(|delay| {
                    (stage_ticks..stage_ticks + RANDOM_HATCH_OFFSET_TICKS).contains(&delay)
                }),
                "{delay:?} on {}",
                below.key
            );
        }
    }

    #[test]
    fn each_scheduled_tick_cracks_the_egg_until_it_hatches_a_baby_sniffer() {
        let fixture = nest("sniffer_egg_hatch", &vanilla_blocks::STONE);
        let world = &fixture.world;
        set(world, EGG_POS, &vanilla_blocks::SNIFFER_EGG);

        for level in 1..=2 {
            run_scheduled_tick(world);
            assert_eq!(hatch_level(world), level);
            assert!(sniffers(world).is_empty());
        }

        run_scheduled_tick(world);
        assert!(world.get_block_state(EGG_POS).is_air());
        let sniffers = sniffers(world);
        assert_eq!(sniffers.len(), 1, "one baby hatches");
        let baby = sniffers[0].as_ageable_mob().expect("sniffers age");
        assert_eq!(baby.get_age(), BABY_START_AGE);
        assert_eq!(sniffers[0].position(), EGG_POS.get_center());
        let mob = sniffers[0].as_mob().expect("sniffers are mobs");
        assert!(
            !mob.is_persistence_required(),
            "vanilla leaves hatchlings despawnable"
        );
    }
}
