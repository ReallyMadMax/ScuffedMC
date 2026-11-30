//! Vanilla `CreakingHeartBlock`: the heart of a pale oak, waking at night between its logs.
//!
//! `animateTick` only plays a client-local idle sound, so it has no server-side port.

use std::sync::{Arc, Weak};

use steel_macros::block_behavior;
use steel_registry::block_entity_type::BlockEntityTypeRef;
use steel_registry::blocks::BlockRef;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::{
    BlockStateProperties, BoolProperty, CreakingHeartState, EnumProperty,
};
use steel_registry::item_stack::ItemStack;
use steel_registry::vanilla_block_tags::BlockTag;
use steel_registry::{vanilla_block_entity_types, vanilla_damage_types};
use steel_utils::axis::Axis;
use steel_utils::types::UpdateFlags;
use steel_utils::{BlockPos, BlockStateId, Direction, Downcast as _};

use crate::behavior::{BlockBehavior, BlockEntityCreation, BlockPlaceContext};
use crate::block_entity::entities::CreakingHeartBlockEntity;
use crate::block_entity::{BLOCK_ENTITIES, BlockEntityTicker};
use crate::entity::Entity as _;
use crate::entity::damage::DamageSource;
use crate::player::Player;
use crate::world::explosion::Explosion;
use crate::world::{LevelReader, ScheduledTickAccess, World};

/// Experience a natural heart drops when a player destroys it.
const MIN_EXPERIENCE: i32 = 20;
const MAX_EXPERIENCE: i32 = 24;
/// Ticks until a neighbor change re-checks the heart's state.
const UPDATE_DELAY_TICKS: i32 = 1;

/// Vanilla `CreakingHeartBlock`.
#[block_behavior]
pub struct CreakingHeartBlock {
    block: BlockRef,
}

impl CreakingHeartBlock {
    /// The axis the heart's logs must run along.
    pub const AXIS: &EnumProperty<Axis> = &BlockStateProperties::AXIS;
    /// Whether the heart is uprooted, dormant by day, or awake at night.
    pub const STATE: &EnumProperty<CreakingHeartState> =
        &BlockStateProperties::CREAKING_HEART_STATE;
    /// Whether worldgen grew the heart; only natural hearts drop experience.
    pub const NATURAL: &BoolProperty = &BlockStateProperties::NATURAL;

    /// Creates creaking heart behavior.
    #[must_use]
    pub const fn new(block: BlockRef) -> Self {
        Self { block }
    }

    /// An uprooted heart between its logs takes root, awake at night.
    fn update_state(state: BlockStateId, world: &World, pos: BlockPos) -> BlockStateId {
        let has_logs = Self::has_required_logs(state, world, pos);
        let disabled = state.get_value(Self::STATE) == CreakingHeartState::Uprooted;
        if !has_logs || !disabled {
            return state;
        }
        let heart_state = if world.creaking_active() {
            CreakingHeartState::Awake
        } else {
            CreakingHeartState::Dormant
        };
        state.set_value(Self::STATE, heart_state)
    }

    /// Whether pale oak logs along the heart's axis sit on both of its ends.
    #[must_use]
    pub fn has_required_logs(state: BlockStateId, world: &dyn LevelReader, pos: BlockPos) -> bool {
        let axis = state.get_value(Self::AXIS);
        let positive = Direction::positive_for_axis(axis);
        [positive, positive.opposite()]
            .into_iter()
            .all(|direction| {
                let neighbor = world.get_block_state(pos.relative(direction));
                neighbor.get_block().has_tag(&BlockTag::PALE_OAK_LOGS)
                    && neighbor.try_get_value(Self::AXIS) == Some(axis)
            })
    }

    /// A player destroying a natural heart earns experience.
    fn try_award_experience(
        player: &Player,
        state: BlockStateId,
        world: &Arc<World>,
        pos: BlockPos,
    ) {
        if !player.prevents_block_drops()
            && !player.is_spectator()
            && state.get_value(Self::NATURAL)
        {
            world.pop_experience(pos, rand::random_range(MIN_EXPERIENCE..=MAX_EXPERIENCE));
        }
    }

    fn with_heart(world: &World, pos: BlockPos, f: impl FnOnce(&CreakingHeartBlockEntity)) {
        if let Some(block_entity) = world.get_block_entity(pos)
            && let Some(heart) = block_entity.downcast_ref::<CreakingHeartBlockEntity>()
        {
            f(heart);
        }
    }
}

impl BlockBehavior for CreakingHeartBlock {
    fn get_state_for_placement(&self, context: &BlockPlaceContext<'_>) -> Option<BlockStateId> {
        let state = self
            .block
            .default_state()
            .set_value(Self::AXIS, context.clicked_face().get_axis());
        Some(Self::update_state(
            state,
            context.world,
            context.place_pos(),
        ))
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
        world.schedule_block_tick_default(pos, self.block, UPDATE_DELAY_TICKS);
        state
    }

    fn tick(&self, state: BlockStateId, world: &Arc<World>, pos: BlockPos) {
        let new_state = Self::update_state(state, world, pos);
        if new_state != state {
            world.set_block(pos, new_state, UpdateFlags::UPDATE_ALL);
        }
    }

    fn affect_neighbors_after_removal(
        &self,
        _state: BlockStateId,
        world: &Arc<World>,
        pos: BlockPos,
        _moved_by_piston: bool,
    ) {
        world.update_neighbor_for_output_signal(pos, self.block);
    }

    fn on_explosion_hit(
        &self,
        state: BlockStateId,
        world: &Arc<World>,
        pos: BlockPos,
        explosion: &dyn Explosion,
        on_hit: &mut dyn FnMut(ItemStack, BlockPos),
    ) {
        // Every Steel explosion is a vanilla `ServerExplosion`.
        if explosion
            .block_interaction()
            .should_affect_blocklike_entities()
        {
            Self::with_heart(world, pos, |heart| {
                heart.remove_protector(Some(explosion.damage_source()));
                if let Some(player) = explosion
                    .indirect_source_entity()
                    .and_then(|entity| entity.as_player())
                {
                    Self::try_award_experience(player, state, world, pos);
                }
            });
        }
        self.default_on_explosion_hit(state, world, pos, explosion, on_hit);
    }

    fn player_will_destroy(
        &self,
        state: BlockStateId,
        world: &Arc<World>,
        pos: BlockPos,
        player: &Player,
    ) -> BlockStateId {
        Self::with_heart(world, pos, |heart| {
            let attacker = world.players.get_by_uuid(&player.uuid());
            let source = attacker.map_or_else(
                || DamageSource::environment(&vanilla_damage_types::PLAYER_ATTACK),
                |attacker| DamageSource::direct(&vanilla_damage_types::PLAYER_ATTACK, attacker),
            );
            heart.remove_protector(Some(&source));
            Self::try_award_experience(player, state, world, pos);
        });
        state
    }

    fn has_analog_output_signal(&self, _state: BlockStateId) -> bool {
        true
    }

    fn get_analog_output_signal(
        &self,
        state: BlockStateId,
        world: &World,
        pos: BlockPos,
        _direction: Direction,
    ) -> i32 {
        if state.get_value(Self::STATE) == CreakingHeartState::Uprooted {
            return 0;
        }
        let mut signal = 0;
        Self::with_heart(world, pos, |heart| signal = heart.analog_output_signal());
        signal
    }

    fn new_block_entity(
        &self,
        level: Weak<World>,
        pos: BlockPos,
        state: BlockStateId,
    ) -> BlockEntityCreation {
        BlockEntityCreation::from_registered_factory(BLOCK_ENTITIES.create(
            &vanilla_block_entity_types::CREAKING_HEART,
            level,
            pos,
            state,
        ))
    }

    fn get_block_entity_ticker(
        &self,
        _world: &Arc<World>,
        state: BlockStateId,
        block_entity_type: BlockEntityTypeRef,
    ) -> Option<BlockEntityTicker> {
        if state.get_value(Self::STATE) == CreakingHeartState::Uprooted {
            return None;
        }
        BlockEntityTicker::for_matching_entity_tick(
            block_entity_type,
            &vanilla_block_entity_types::CREAKING_HEART,
        )
    }
}
