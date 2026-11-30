use steel_protocol::packets::game::SoundSource;
use steel_registry::blocks::BlockRef;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::shapes::is_face_shape_empty;
use steel_registry::vanilla_block_tags::BlockTag;
use steel_registry::vanilla_fluid_tags::FluidTag;
use steel_registry::{sound_events, vanilla_game_events};
use steel_utils::types::UpdateFlags;
use steel_utils::{BlockPos, Direction};

use super::{BehaviorBuilder, BehaviorContext, BehaviorControl, absent, present};
use crate::behavior::{BLOCK_BEHAVIORS, BlockCollisionContext};
use crate::entity::LivingEntity;
use crate::entity::ai::brain::memory;
use crate::world::World;
use crate::world::game_event::GameEventContext;

const LAY_SPAWN_VOLUME: f32 = 1.0;
const LAY_SPAWN_PITCH: f32 = 1.0;
const HORIZONTAL_DIRECTIONS: [Direction; 4] = [
    Direction::North,
    Direction::East,
    Direction::South,
    Direction::West,
];

/// While pregnant and walking on land, lays spawn on an adjacent fluid surface
/// (vanilla `TryLaySpawnOnFluidNearLand`).
pub struct TryLaySpawnOnFluidNearLand;

impl TryLaySpawnOnFluidNearLand {
    /// Places `spawn_block` above the first neighboring frogspawn-supporting surface.
    pub fn create<E: LivingEntity>(spawn_block: BlockRef) -> impl BehaviorControl<E> {
        BehaviorBuilder::create(
            (
                absent(&memory::ATTACK_TARGET),
                present(&memory::WALK_TARGET),
                present(&memory::IS_PREGNANT),
            ),
            move |ctx: &BehaviorContext<'_, E>, (_attack_target, _walk_target, pregnant)| {
                if ctx.body.is_in_water() || !ctx.body.on_ground() {
                    return false;
                }

                let below = ctx.body.block_position().below();
                for direction in HORIZONTAL_DIRECTIONS {
                    let relative = below.relative(direction);
                    if !Self::supports_spawn(ctx.world, relative) {
                        continue;
                    }
                    let spawn_pos = relative.above();
                    if !ctx.world.get_block_state(spawn_pos).is_air() {
                        continue;
                    }

                    let new_state = spawn_block.default_state();
                    ctx.world
                        .set_block(spawn_pos, new_state, UpdateFlags::UPDATE_ALL);
                    ctx.world.game_event(
                        &vanilla_game_events::BLOCK_PLACE,
                        spawn_pos,
                        &GameEventContext::new(Some(ctx.entity.as_ref()), Some(new_state)),
                    );
                    ctx.world.play_sound_at(
                        &sound_events::ENTITY_FROG_LAY_SPAWN,
                        SoundSource::Blocks,
                        ctx.body.position(),
                        LAY_SPAWN_VOLUME,
                        LAY_SPAWN_PITCH,
                        None,
                    );
                    pregnant.erase(ctx.brain());
                    return true;
                }
                true
            },
        )
    }

    /// Whether `pos` has an open top and holds a frogspawn-supporting fluid or block.
    fn supports_spawn(world: &World, pos: BlockPos) -> bool {
        let state = world.get_block_state(pos);
        let shape = BLOCK_BEHAVIORS
            .get_behavior(state.get_block())
            .get_collision_shape(state, world, pos, BlockCollisionContext::empty());
        is_face_shape_empty(shape, Direction::Up)
            && (state
                .get_fluid_state()
                .fluid_id
                .has_tag(&FluidTag::SUPPORTS_FROGSPAWN)
                || state.get_block().has_tag(&BlockTag::SUPPORTS_FROGSPAWN))
    }
}
