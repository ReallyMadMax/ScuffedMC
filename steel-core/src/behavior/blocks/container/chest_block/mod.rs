use std::sync::{Arc, Weak};

use glam::DVec3;
use smallvec::{SmallVec, smallvec};
use steel_macros::block_behavior;
use steel_protocol::packets::game::SoundSource;
use steel_registry::{
    block_entity_type::BlockEntityTypeRef,
    blocks::{
        BlockRef,
        block_state_ext::BlockStateExt as _,
        properties::{BlockStateProperties, BoolProperty, ChestType, EnumProperty},
    },
    sound_event::SoundEventRef,
    sound_events,
    stat::custom::CustomStatRef,
    vanilla_block_entity_types,
    vanilla_block_tags::BlockTag,
    vanilla_custom_stats,
};
use steel_utils::{BlockPos, BlockStateId, Direction, Downcast as _, translations};
use text_components::TextComponent;

use crate::entity::entities::PiglinAi;
use crate::{
    behavior::{
        BLOCK_BEHAVIORS, BlockBehavior, BlockHitResult, BlockPlaceContext, InteractionResult,
        InventoryAccess,
        block::{BlockEntityCreation, schedule_water_tick_if_waterlogged},
    },
    block_entity::{BLOCK_ENTITIES, SharedBlockEntity, entities::ChestBlockEntity},
    entity::{ContainerUser, Entity as _, SharedEntity, ai::path::PathComputationType},
    inventory::{
        container::calculate_redstone_signal_from_containers,
        lock::{ContainerLockGuard, ContainerRef},
        menu::kinds::block_chest,
    },
    nameable::Nameable,
    player::Player,
    world::{LevelReader, ScheduledTickAccess, World, is_redstone_conductor},
};

/// Single/double chest behavior. Sitting-cat blocking and piglin anger
/// are explicitly deferred until their entity foundations exist.
///
/// Vanilla `ChestBlock` subclasses (trapped chests) wrap this with their own
/// block entity type and open stat.
#[block_behavior]
pub struct ChestBlock {
    block: BlockRef,
    #[json_arg(sound_events)]
    pub(crate) open_sound: SoundEventRef,
    #[json_arg(sound_events)]
    pub(crate) close_sound: SoundEventRef,
    block_entity_type: BlockEntityTypeRef,
    open_chest_stat: CustomStatRef,
    connection: ChestConnection,
}

/// Which neighbors a chest pairs with (vanilla `ChestBlock.chestCanConnectTo`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ChestConnection {
    /// Only chests of the same block (vanilla `ChestBlock`).
    SameBlock,
    /// Any copper chest (vanilla `CopperChestBlock`).
    CopperChests,
}

/// A chest's inventories in vanilla slot order, retaining their real owners.
pub struct ChestContainer {
    pub(crate) owners: SmallVec<[SharedBlockEntity; 2]>,
    /// Right half first for doubles; each half remains independently lockable.
    pub containers: SmallVec<[ContainerRef; 2]>,
}

const FACING: &EnumProperty<Direction> = &BlockStateProperties::HORIZONTAL_FACING;
const TYPE: &EnumProperty<ChestType> = &BlockStateProperties::CHEST_TYPE;
const WATERLOGGED: &BoolProperty = &BlockStateProperties::WATERLOGGED;

impl ChestContainer {
    /// Opens every half for `user` (vanilla `Container.startOpen`).
    pub fn start_open(&self, user: &dyn ContainerUser) {
        for owner in &self.owners {
            owner.start_open(user);
        }
    }

    /// Closes every half for `user` (vanilla `Container.stopOpen`).
    pub fn stop_open(&self, user: &dyn ContainerUser) {
        for owner in &self.owners {
            owner.stop_open(user);
        }
    }

    /// The users with this container open (vanilla `getEntitiesWithContainerOpen`).
    ///
    /// Like vanilla's `CompoundContainer`, a double chest reports nobody.
    #[must_use]
    pub fn get_entities_with_container_open(&self) -> Vec<SharedEntity> {
        match self.owners.as_slice() {
            [single] => single
                .downcast_ref::<ChestBlockEntity>()
                .map_or_else(Vec::new, ChestBlockEntity::get_entities_with_container_open),
            _ => Vec::new(),
        }
    }
}

impl ChestBlock {
    /// Creates behavior using extracted chest sounds.
    #[must_use]
    pub const fn new(
        block: BlockRef,
        open_sound: SoundEventRef,
        close_sound: SoundEventRef,
    ) -> Self {
        Self::with_block_entity_type(
            block,
            open_sound,
            close_sound,
            &vanilla_block_entity_types::CHEST,
            &vanilla_custom_stats::OPEN_CHEST,
        )
    }

    /// Creates the chest half of a vanilla `CopperChestBlock`, which pairs with any
    /// copper chest.
    #[must_use]
    pub(crate) const fn copper(
        block: BlockRef,
        open_sound: SoundEventRef,
        close_sound: SoundEventRef,
    ) -> Self {
        let mut chest = Self::new(block, open_sound, close_sound);
        chest.connection = ChestConnection::CopperChests;
        chest
    }

    /// Creates behavior for a vanilla `ChestBlock` subclass with its own block
    /// entity type and `getOpenChestStat`.
    #[must_use]
    pub(crate) const fn with_block_entity_type(
        block: BlockRef,
        open_sound: SoundEventRef,
        close_sound: SoundEventRef,
        block_entity_type: BlockEntityTypeRef,
        open_chest_stat: CustomStatRef,
    ) -> Self {
        Self {
            block,
            open_sound,
            close_sound,
            block_entity_type,
            open_chest_stat,
            connection: ChestConnection::SameBlock,
        }
    }

    /// Whether this chest pairs with a chest in `state` (vanilla `chestCanConnectTo`).
    #[must_use]
    pub fn chest_can_connect_to(&self, state: BlockStateId) -> bool {
        match self.connection {
            ChestConnection::SameBlock => state.get_block() == self.block,
            ChestConnection::CopperChests => {
                state.get_block().has_tag(&BlockTag::COPPER_CHESTS)
                    && state.try_get_value(TYPE).is_some()
            }
        }
    }

    /// Direction from a chest half to its partner.
    #[must_use]
    pub fn connected_direction(state: BlockStateId) -> Direction {
        let facing = state.get_value(FACING);
        if state.get_value(TYPE) == ChestType::Left {
            facing.rotate_y_clockwise()
        } else {
            facing.rotate_y_counter_clockwise()
        }
    }

    /// The position of a chest half's partner.
    #[must_use]
    pub fn get_connected_block_pos(pos: BlockPos, state: BlockStateId) -> BlockPos {
        pos.relative(Self::connected_direction(state))
    }

    fn candidate_partner_facing(
        &self,
        world: &dyn LevelReader,
        pos: BlockPos,
        direction: Direction,
    ) -> Option<Direction> {
        let state = world.get_block_state(pos.relative(direction));
        (self.chest_can_connect_to(state) && state.get_value(TYPE) == ChestType::Single)
            .then(|| state.get_value(FACING))
    }

    /// The half a chest facing `facing` at `pos` becomes next to single partners.
    #[must_use]
    pub fn get_chest_type(
        &self,
        world: &dyn LevelReader,
        pos: BlockPos,
        facing: Direction,
    ) -> ChestType {
        if self.candidate_partner_facing(world, pos, facing.rotate_y_clockwise()) == Some(facing) {
            ChestType::Left
        } else if self.candidate_partner_facing(world, pos, facing.rotate_y_counter_clockwise())
            == Some(facing)
        {
            ChestType::Right
        } else {
            ChestType::Single
        }
    }

    /// Whether the chest at `pos` cannot open (vanilla `isChestBlockedAt`).
    ///
    /// Vanilla also checks for a cat sitting on the chest; Steel has no cats yet.
    #[must_use]
    pub fn is_chest_blocked_at(world: &dyn LevelReader, pos: BlockPos) -> bool {
        let above = pos.above();
        is_redstone_conductor(world, world.get_block_state(above), above)
    }

    /// Combines compatible halves; automation can request ignoring lid obstruction.
    ///
    /// Returns `None` when `state` is not a chest block, matching vanilla's
    /// `ChestBlock` receiver for `getContainer`.
    #[must_use]
    pub fn get_container(
        state: BlockStateId,
        world: &dyn LevelReader,
        pos: BlockPos,
        ignore_blocked: bool,
    ) -> Option<ChestContainer> {
        let chest = BLOCK_BEHAVIORS
            .get_behavior(state.get_block())
            .as_chest_block()?;
        let first = world.get_block_entity(pos)?;
        if first.get_type() != chest.block_entity_type
            || (!ignore_blocked && Self::is_chest_blocked_at(world, pos))
        {
            return None;
        }
        let chest_type = state.get_value(TYPE);
        let mut owners: SmallVec<[SharedBlockEntity; 2]> = smallvec![first];
        if chest_type != ChestType::Single {
            let neighbor_pos = pos.relative(Self::connected_direction(state));
            let neighbor = world.get_block_state(neighbor_pos);
            if neighbor.get_block() == state.get_block()
                && neighbor.get_value(TYPE) != ChestType::Single
                && neighbor.get_value(TYPE) != chest_type
                && neighbor.get_value(FACING) == state.get_value(FACING)
            {
                if !ignore_blocked && Self::is_chest_blocked_at(world, neighbor_pos) {
                    return None;
                }
                if let Some(other) = world.get_block_entity(neighbor_pos)
                    && other.get_type() == chest.block_entity_type
                {
                    if chest_type == ChestType::Right {
                        owners.push(other);
                    } else {
                        owners.insert(0, other);
                    }
                }
            }
        }
        let containers = owners
            .iter()
            .map(|owner| owner.container_ref())
            .collect::<Option<_>>()?;
        Some(ChestContainer { owners, containers })
    }

    fn display_name(chest: &ChestContainer) -> TextComponent {
        for owner in &chest.owners {
            if let Some(name) = owner.as_nameable().and_then(Nameable::custom_name) {
                return name;
            }
        }
        if chest.owners.len() == 2 {
            translations::CONTAINER_CHEST_DOUBLE.msg().component()
        } else {
            translations::CONTAINER_CHEST.msg().component()
        }
    }
}

impl BlockBehavior for ChestBlock {
    fn as_chest_block(&self) -> Option<&ChestBlock> {
        Some(self)
    }

    fn get_state_for_placement(&self, context: &BlockPlaceContext<'_>) -> Option<BlockStateId> {
        let pos = context.place_pos();
        let world = context.world.as_ref();
        let mut facing = context.horizontal_direction().opposite();
        let mut chest_type = ChestType::Single;
        let clicked = context.clicked_face();
        let secondary = context.is_secondary_use_active();
        if clicked.get_axis().is_horizontal()
            && secondary
            && let Some(neighbor_facing) =
                self.candidate_partner_facing(world, pos, clicked.opposite())
            && neighbor_facing.get_axis() != clicked.get_axis()
        {
            facing = neighbor_facing;
            chest_type = if facing.rotate_y_counter_clockwise() == clicked.opposite() {
                ChestType::Right
            } else {
                ChestType::Left
            };
        }
        if chest_type == ChestType::Single && !secondary {
            chest_type = self.get_chest_type(world, pos, facing);
        }
        Some(
            self.block
                .default_state()
                .set_value(FACING, facing)
                .set_value(TYPE, chest_type)
                .set_value(WATERLOGGED, context.is_water_source()),
        )
    }

    fn update_shape(
        &self,
        state: BlockStateId,
        world: &dyn ScheduledTickAccess,
        pos: BlockPos,
        direction: Direction,
        _neighbor_pos: BlockPos,
        neighbor: BlockStateId,
    ) -> BlockStateId {
        schedule_water_tick_if_waterlogged(state, world, pos);
        if self.chest_can_connect_to(neighbor) && direction.get_axis().is_horizontal() {
            let neighbor_type = neighbor.get_value(TYPE);
            if state.get_value(TYPE) == ChestType::Single
                && neighbor_type != ChestType::Single
                && state.get_value(FACING) == neighbor.get_value(FACING)
                && Self::connected_direction(neighbor) == direction.opposite()
            {
                return state.set_value(
                    TYPE,
                    if neighbor_type == ChestType::Left {
                        ChestType::Right
                    } else {
                        ChestType::Left
                    },
                );
            }
        } else if Self::connected_direction(state) == direction {
            return state.set_value(TYPE, ChestType::Single);
        }
        state
    }

    fn use_without_item(
        &self,
        state: BlockStateId,
        world: &Arc<World>,
        pos: BlockPos,
        player: &Player,
        _hit: &BlockHitResult,
        _inv: &mut InventoryAccess,
    ) -> InteractionResult {
        let Some(chest) = Self::get_container(state, world.as_ref(), pos, false) else {
            return InteractionResult::Success;
        };
        let title = Self::display_name(&chest);
        player.award_custom_stat(self.open_chest_stat);
        PiglinAi::anger_nearby_piglins(world, player, true);
        if !chest.owners.iter().all(|owner| {
            owner
                .downcast_ref::<ChestBlockEntity>()
                .is_some_and(|chest| chest.can_open(player))
        }) {
            if !player.is_spectator() {
                player.send_overlay_message(
                    &translations::CONTAINER_IS_LOCKED
                        .message([title])
                        .component(),
                );
                let mut center = pos.get_center();
                if chest.owners.len() == 2 {
                    center += DVec3::from(Self::connected_direction(state).offset_vec()) * 0.5;
                }
                world.play_sound_at(
                    &sound_events::BLOCK_CHEST_LOCKED,
                    SoundSource::Blocks,
                    center,
                    1.0,
                    1.0,
                    None,
                );
            }
            return InteractionResult::Success;
        }
        for owner in &chest.owners {
            if let Some(randomizable) = owner.as_randomizable_container()
                && let Err(error) = randomizable.unpack_loot_table(Some(player))
            {
                log::error!(
                    "Could not unpack chest loot at {:?}: {error}",
                    owner.get_block_pos()
                );
                return InteractionResult::Success;
            }
        }
        let inventory = Arc::clone(&player.inventory);
        player.open_menu(title, move |context| {
            block_chest(
                inventory,
                context.container_id,
                chest.owners,
                chest.containers,
            )
        });
        InteractionResult::Success
    }

    fn new_block_entity(
        &self,
        level: Weak<World>,
        pos: BlockPos,
        state: BlockStateId,
    ) -> BlockEntityCreation {
        BlockEntityCreation::from_registered_factory(BLOCK_ENTITIES.create(
            self.block_entity_type,
            level,
            pos,
            state,
        ))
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
        let Some(chest) = Self::get_container(state, world, pos, false) else {
            return 0;
        };
        let Ok(guard) = ContainerLockGuard::lock_all(&chest.containers) else {
            // TODO: Preserve vanilla access ordering so loot-generation contention
            // cannot become a false zero comparator signal. Returning zero here
            // also hides generation failures; distinguish them from empty contents.
            return 0;
        };
        calculate_redstone_signal_from_containers(
            chest
                .containers
                .iter()
                .filter_map(|container| guard.get(container.container_id())),
        )
    }

    fn affect_neighbors_after_removal(
        &self,
        state: BlockStateId,
        world: &Arc<World>,
        pos: BlockPos,
        _moved: bool,
    ) {
        world.update_neighbor_for_output_signal(pos, state.get_block());
    }

    fn tick(&self, _state: BlockStateId, world: &Arc<World>, pos: BlockPos) {
        if let Some(entity) = world.get_block_entity(pos)
            && let Some(chest) = entity.downcast_ref::<ChestBlockEntity>()
        {
            chest.recheck_open();
        }
    }

    fn trigger_event(
        &self,
        _state: BlockStateId,
        world: &Arc<World>,
        pos: BlockPos,
        a: i32,
        b: i32,
    ) -> bool {
        world
            .get_block_entity(pos)
            .is_some_and(|entity| entity.trigger_event(a, b))
    }

    fn is_pathfindable(&self, _state: BlockStateId, _kind: PathComputationType) -> bool {
        false
    }
}

#[cfg(test)]
mod tests;
