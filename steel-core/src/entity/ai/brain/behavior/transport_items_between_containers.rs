//! Vanilla `TransportItemsBetweenContainers`: walks items from source containers to
//! destination containers, one stack at a time.

use std::sync::Arc;

use glam::DVec3;
use rustc_hash::FxHashMap;
use smallvec::smallvec;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::{BlockStateProperties, ChestType};
use steel_registry::item_stack::ItemStack;
use steel_utils::{
    BlockPos, BlockStateId, ChunkPos, Direction, Downcast as _, GlobalPos, WorldAabb,
};

use super::{Behavior, BehaviorContext, BehaviorHooks, BehaviorUtils, BlockPosTracker};
use crate::behavior::BLOCK_BEHAVIORS;
use crate::behavior::blocks::{ChestBlock, ChestContainer};
use crate::block_entity::SharedBlockEntity;
use crate::block_entity::entities::ChestBlockEntity;
use crate::entity::ai::brain::memory::{self, GlobalPosSet, MemoryStatus};
use crate::entity::ai::navigation::NavigationType;
use crate::entity::ai::node::Node;
use crate::entity::ai::path::Path;
use crate::entity::{LivingTravelInput, PathfinderMob};
use crate::inventory::container::Container;
use crate::inventory::equipment::EquipmentSlot;
use crate::inventory::lock::ContainerLockGuard;
use crate::world::{ClipBlockShape, ClipFluid, World};

/// Vanilla `TARGET_INTERACTION_TIME`: ticks spent at a container before using it.
pub const TARGET_INTERACTION_TIME: i32 = 60;
/// Brain ticks visited and unreachable containers are remembered.
const VISITED_POSITIONS_MEMORY_TIME: i64 = 6000;
/// The most items carried at once.
const TRANSPORTED_ITEM_MAX_STACK_SIZE: i32 = 16;
/// Visiting more containers than this without a match starts the idle cooldown.
const MAX_VISITED_POSITIONS: usize = 10;
/// Marking more containers unreachable than this starts the idle cooldown.
const MAX_UNREACHABLE_POSITIONS: usize = 50;
/// A riding mob only looks this far for containers.
const PASSENGER_MOB_TARGET_SEARCH_DISTANCE: i32 = 1;
/// Ticks to wait after finding no container to visit.
const IDLE_COOLDOWN: i32 = 140;
const CLOSE_ENOUGH_TO_START_QUEUING_DISTANCE: f64 = 3.0;
const CLOSE_ENOUGH_TO_START_INTERACTING_WITH_TARGET_DISTANCE: f64 = 0.5;
const CLOSE_ENOUGH_TO_START_INTERACTING_WITH_TARGET_PATH_END_DISTANCE: f64 = 1.0;
const CLOSE_ENOUGH_TO_CONTINUE_INTERACTING_WITH_TARGET: f64 = 2.0;
/// Vertical reach added around the target's shape in every distance check.
const TARGET_VERTICAL_REACH: f64 = 0.5;
/// How far from a block's center its faces are.
const HALF_BLOCK: f64 = 0.5;
const SECTION_SIZE: i32 = 16;
const WALK_TARGET_CLOSE_ENOUGH_DIST: i32 = 0;

/// What the body does at the container it reached (vanilla `ContainerInteractionState`).
#[expect(clippy::enum_variant_names, reason = "vanilla's variant names")]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ContainerInteractionState {
    PickupItem,
    PickupNoItem,
    PlaceItem,
    PlaceNoItem,
}

/// Where the body is with its current target (vanilla `TransportItemState`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransportItemState {
    Travelling,
    Queuing,
    Interacting,
}

/// A container the body walks to (vanilla `TransportItemTarget`).
pub struct TransportItemTarget {
    pub pos: BlockPos,
    /// The container's inventories, both halves of a double chest.
    pub container: ChestContainer,
    pub block_entity: SharedBlockEntity,
    /// The block state the block entity had when the target was chosen.
    pub state: BlockStateId,
}

impl TransportItemTarget {
    /// The target `block_entity` offers, if it has a usable container.
    #[must_use]
    pub fn try_create_possible_target(
        block_entity: &SharedBlockEntity,
        world: &World,
    ) -> Option<Self> {
        let pos = block_entity.get_block_pos();
        let state = block_entity.get_block_state();
        let container = Self::get_block_entity_container(block_entity, state, world, pos)?;
        Some(Self {
            pos,
            container,
            block_entity: Arc::clone(block_entity),
            state,
        })
    }

    /// The target the block entity at `pos` offers.
    #[must_use]
    pub fn try_create_possible_target_at(pos: BlockPos, world: &World) -> Option<Self> {
        let block_entity = world.get_block_entity(pos)?;
        Self::try_create_possible_target(&block_entity, world)
    }

    fn get_block_entity_container(
        block_entity: &SharedBlockEntity,
        state: BlockStateId,
        world: &World,
        pos: BlockPos,
    ) -> Option<ChestContainer> {
        if BLOCK_BEHAVIORS
            .get_behavior(state.get_block())
            .as_chest_block()
            .is_some()
        {
            return ChestBlock::get_container(state, world, pos, false);
        }
        let container = block_entity.container_ref()?;
        Some(ChestContainer {
            owners: smallvec![Arc::clone(block_entity)],
            containers: smallvec![container],
        })
    }
}

/// Runs when the body has spent `ticks` at `target` (vanilla `OnTargetReachedInteraction`).
pub type OnTargetReachedInteraction<E> = Box<dyn Fn(&E, &TransportItemTarget, i32) + Send + Sync>;

/// The hooks of [`TransportItemsBetweenContainers`] vanilla's constructor receives.
pub struct TransportItemsConfig<E> {
    pub speed_modifier: f32,
    /// Blocks the body takes items out of while its hand is empty.
    pub source_block_type: fn(BlockStateId) -> bool,
    /// Blocks the body puts its held items into.
    pub destination_block_type: fn(BlockStateId) -> bool,
    pub horizontal_search_distance: i32,
    pub vertical_search_distance: i32,
    pub on_target_interaction_actions:
        FxHashMap<ContainerInteractionState, OnTargetReachedInteraction<E>>,
    /// Runs whenever the body sets off towards a target.
    pub on_start_travelling: fn(&E),
    /// Whether to wait while something else uses a target.
    pub should_queue_for_target: fn(&TransportItemTarget) -> bool,
}

/// Vanilla `TransportItemsBetweenContainers`.
pub struct TransportItemsBetweenContainers<E> {
    config: TransportItemsConfig<E>,
    target: Option<TransportItemTarget>,
    state: TransportItemState,
    interaction_state: Option<ContainerInteractionState>,
    ticks_since_reaching_target: i32,
}

impl<E: PathfinderMob> TransportItemsBetweenContainers<E> {
    /// Carries items while no transport cooldown runs and the body does not panic.
    #[must_use]
    pub fn new(config: TransportItemsConfig<E>) -> Behavior<Self> {
        Behavior::new(
            vec![
                (
                    memory::VISITED_BLOCK_POSITIONS.key(),
                    MemoryStatus::Registered,
                ),
                (
                    memory::UNREACHABLE_TRANSPORT_BLOCK_POSITIONS.key(),
                    MemoryStatus::Registered,
                ),
                (
                    memory::TRANSPORT_ITEMS_COOLDOWN_TICKS.key(),
                    MemoryStatus::ValueAbsent,
                ),
                (memory::IS_PANICKING.key(), MemoryStatus::ValueAbsent),
            ],
            Self {
                config,
                target: None,
                state: TransportItemState::Travelling,
                interaction_state: None,
                ticks_since_reaching_target: 0,
            },
        )
    }

    /// The container the body is heading for or using.
    #[must_use]
    pub const fn target(&self) -> Option<&TransportItemTarget> {
        self.target.as_ref()
    }

    /// Where the body is with its target.
    #[must_use]
    pub const fn transport_state(&self) -> TransportItemState {
        self.state
    }

    fn set_can_path_to_targets_below_surface(body: &E, can: bool) {
        let mut navigation = body.mob_base().navigation().lock();
        if navigation.navigation_type() == NavigationType::Ground {
            navigation.set_can_path_to_targets_below_surface(can);
        }
    }

    /// Picks a new target once the current one is no longer valid, returning whether
    /// it had to.
    fn update_invalid_target(&mut self, world: &World, body: &E) -> bool {
        if self.has_valid_target(world, body) {
            return false;
        }
        self.stop_targeting_current_target(body);
        match self.get_transport_target(world, body) {
            Some(target) => {
                let pos = target.pos;
                self.target = Some(target);
                self.on_start_travelling(body);
                Self::set_visited_block_pos(body, world, pos);
            }
            None => Self::enter_cooldown_after_no_matching_target_found(body),
        }
        true
    }

    fn on_queuing_for_target(&mut self, world: &World, body: &E) {
        let Some(target) = &self.target else {
            return;
        };
        if !self.is_another_mob_interacting_with_target(target, world) {
            self.resume_travelling(body);
        }
    }

    fn on_travel_to_target(&mut self, world: &World, body: &E) {
        let Some(target) = &self.target else {
            return;
        };
        let center = Self::get_center_pos(body);
        if Self::is_within_target_distance(
            CLOSE_ENOUGH_TO_START_QUEUING_DISTANCE,
            target,
            body,
            center,
        ) && self.is_another_mob_interacting_with_target(target, world)
        {
            self.start_queuing(body);
        } else if Self::is_within_target_distance(
            Self::get_interaction_range(body),
            target,
            body,
            center,
        ) {
            self.start_on_reached_target_interaction(body);
        } else {
            self.walk_towards_target(body);
        }
    }

    fn get_center_pos(body: &E) -> DVec3 {
        Self::set_middle_y_position(body, body.position())
    }

    fn on_reached_target(&mut self, body: &E) {
        let Some(target) = &self.target else {
            return;
        };
        if !Self::is_within_target_distance(
            CLOSE_ENOUGH_TO_CONTINUE_INTERACTING_WITH_TARGET,
            target,
            body,
            Self::get_center_pos(body),
        ) {
            self.on_start_travelling(body);
            return;
        }

        self.ticks_since_reaching_target += 1;
        self.on_target_interaction(body);
        if self.ticks_since_reaching_target < TARGET_INTERACTION_TIME {
            return;
        }
        let picking_up = Self::is_picking_up_items(body);
        let succeeded = self.target.as_ref().is_some_and(|target| {
            if picking_up {
                Self::matches_getting_items_requirement(&target.container)
            } else {
                Self::matches_leaving_items_requirement(body, &target.container)
            }
        });
        match (succeeded, picking_up) {
            (true, true) => self.pick_up_items(body),
            (true, false) => self.put_down_item(body),
            (false, _) => self.stop_targeting_current_target(body),
        }
        self.on_start_travelling(body);
    }

    fn start_queuing(&mut self, body: &E) {
        Self::stop_in_place(body);
        self.state = TransportItemState::Queuing;
    }

    fn resume_travelling(&mut self, body: &E) {
        self.state = TransportItemState::Travelling;
        self.walk_towards_target(body);
    }

    fn walk_towards_target(&self, body: &E) {
        if let Some(target) = &self.target {
            BehaviorUtils::set_walk_and_look_target_memories(
                body,
                BlockPosTracker::new(target.pos).into(),
                self.config.speed_modifier,
                WALK_TARGET_CLOSE_ENOUGH_DIST,
            );
        }
    }

    fn start_on_reached_target_interaction(&mut self, body: &E) {
        let Some(target) = &self.target else {
            return;
        };
        let picking_up = Self::is_picking_up_items(body);
        self.interaction_state = Some(if picking_up {
            if Self::matches_getting_items_requirement(&target.container) {
                ContainerInteractionState::PickupItem
            } else {
                ContainerInteractionState::PickupNoItem
            }
        } else if Self::matches_leaving_items_requirement(body, &target.container) {
            ContainerInteractionState::PlaceItem
        } else {
            ContainerInteractionState::PlaceNoItem
        });
        self.state = TransportItemState::Interacting;
    }

    fn on_start_travelling(&mut self, body: &E) {
        (self.config.on_start_travelling)(body);
        self.state = TransportItemState::Travelling;
        self.interaction_state = None;
        self.ticks_since_reaching_target = 0;
    }

    fn on_target_interaction(&self, body: &E) {
        let Some(target) = &self.target else {
            return;
        };
        body.living_base().brain().set_memory(
            &memory::LOOK_TARGET,
            BlockPosTracker::new(target.pos).into(),
        );
        Self::stop_in_place(body);
        if let Some(action) = self
            .interaction_state
            .and_then(|state| self.config.on_target_interaction_actions.get(&state))
        {
            action(body, target, self.ticks_since_reaching_target);
        }
    }

    fn get_transport_target(&self, world: &World, body: &E) -> Option<TransportItemTarget> {
        let search_area = self.get_target_search_area(body);
        let visited_positions = Self::get_visited_positions(body);
        let unreachable_positions = Self::get_unreachable_positions(body);
        let center = ChunkPos::from_block_pos(body.block_position());
        let radius = self
            .get_horizontal_search_distance(body)
            .div_euclid(SECTION_SIZE)
            + 1;
        let position = body.position();
        let mut target = None;
        let mut closest_distance = f64::from(f32::MAX);

        for chunk_z in center.0.y - radius..=center.0.y + radius {
            for chunk_x in center.0.x - radius..=center.0.x + radius {
                let Some(block_entities) =
                    world.block_entities_in_chunk(ChunkPos::new(chunk_x, chunk_z))
                else {
                    continue;
                };
                for block_entity in &block_entities {
                    if block_entity.downcast_ref::<ChestBlockEntity>().is_none() {
                        continue;
                    }
                    let distance = block_entity
                        .get_block_pos()
                        .get_center()
                        .distance_squared(position);
                    if distance >= closest_distance {
                        continue;
                    }
                    if let Some(valid) = self.is_target_valid_to_pick(
                        body,
                        world,
                        block_entity,
                        &visited_positions,
                        &unreachable_positions,
                        &search_area,
                    ) {
                        target = Some(valid);
                        closest_distance = distance;
                    }
                }
            }
        }
        target
    }

    fn is_target_valid_to_pick(
        &self,
        body: &E,
        world: &World,
        block_entity: &SharedBlockEntity,
        visited_positions: &GlobalPosSet,
        unreachable_positions: &GlobalPosSet,
        search_area: &WorldAabb,
    ) -> Option<TransportItemTarget> {
        let pos = block_entity.get_block_pos();
        if !search_area.contains_xyz(f64::from(pos.x()), f64::from(pos.y()), f64::from(pos.z())) {
            return None;
        }
        let target = TransportItemTarget::try_create_possible_target(block_entity, world)?;
        let valid = self.is_wanted_block(body, target.state)
            && !Self::is_position_already_visited(
                visited_positions,
                unreachable_positions,
                &target,
                world,
            )
            && !Self::is_container_locked(&target);
        valid.then_some(target)
    }

    fn is_container_locked(target: &TransportItemTarget) -> bool {
        target
            .block_entity
            .downcast_ref::<ChestBlockEntity>()
            .is_some_and(ChestBlockEntity::is_locked)
    }

    fn has_valid_target(&self, world: &World, body: &E) -> bool {
        let Some(target) = &self.target else {
            return false;
        };
        let valid_type =
            self.is_wanted_block(body, target.state) && Self::target_has_not_changed(world, target);
        if !valid_type || ChestBlock::is_chest_blocked_at(world, target.pos) {
            return false;
        }
        if self.state != TransportItemState::Travelling
            || Self::has_valid_travelling_path(world, target, body)
        {
            return true;
        }
        Self::mark_visited_block_pos_as_unreachable(body, world, target.pos);
        false
    }

    fn has_valid_travelling_path(world: &World, target: &TransportItemTarget, body: &E) -> bool {
        let current = body.mob_base().navigation().lock().path().cloned();
        let path = current.or_else(|| body.create_path_to(target.pos, 0));
        let end_pos = path
            .as_ref()
            .and_then(Path::end_node)
            .map(Node::as_block_pos);
        let pos_from_which_to_reach_target = Self::set_middle_y_position(
            body,
            end_pos.map_or_else(|| body.position(), |pos| pos.get_bottom_center()),
        );
        let can_reach_target = Self::is_within_target_distance(
            Self::get_interaction_range(body),
            target,
            body,
            pos_from_which_to_reach_target,
        );
        let has_not_yet_created_path_to_target = path.is_none() && !can_reach_target;
        has_not_yet_created_path_to_target
            || (can_reach_target
                && Self::can_see_any_target_side(target, world, pos_from_which_to_reach_target))
    }

    fn set_middle_y_position(body: &E, pos: DVec3) -> DVec3 {
        pos + DVec3::new(0.0, body.bounding_box().height() / 2.0, 0.0)
    }

    fn target_has_not_changed(world: &World, target: &TransportItemTarget) -> bool {
        world
            .get_block_entity(target.pos)
            .is_some_and(|current| Arc::ptr_eq(&current, &target.block_entity))
    }

    /// The target and, for a double chest, its other half.
    fn get_connected_targets(
        target: &TransportItemTarget,
        world: &World,
    ) -> Vec<Option<TransportItemTarget>> {
        let chest_type = target
            .state
            .try_get_value(&BlockStateProperties::CHEST_TYPE)
            .unwrap_or(ChestType::Single);
        if chest_type == ChestType::Single {
            return Vec::new();
        }
        vec![TransportItemTarget::try_create_possible_target_at(
            ChestBlock::get_connected_block_pos(target.pos, target.state),
            world,
        )]
    }

    fn get_target_search_area(&self, body: &E) -> WorldAabb {
        let horizontal = f64::from(self.get_horizontal_search_distance(body));
        let vertical = f64::from(self.get_vertical_search_distance(body));
        let pos = body.block_position();
        let min = DVec3::new(f64::from(pos.x()), f64::from(pos.y()), f64::from(pos.z()));
        WorldAabb::new(min.x, min.y, min.z, min.x + 1.0, min.y + 1.0, min.z + 1.0)
            .inflate_xyz(horizontal, vertical, horizontal)
    }

    fn get_horizontal_search_distance(&self, body: &E) -> i32 {
        if body.is_passenger() {
            PASSENGER_MOB_TARGET_SEARCH_DISTANCE
        } else {
            self.config.horizontal_search_distance
        }
    }

    fn get_vertical_search_distance(&self, body: &E) -> i32 {
        if body.is_passenger() {
            PASSENGER_MOB_TARGET_SEARCH_DISTANCE
        } else {
            self.config.vertical_search_distance
        }
    }

    fn get_visited_positions(body: &E) -> GlobalPosSet {
        body.living_base()
            .brain()
            .get_memory(&memory::VISITED_BLOCK_POSITIONS)
            .unwrap_or_default()
    }

    fn get_unreachable_positions(body: &E) -> GlobalPosSet {
        body.living_base()
            .brain()
            .get_memory(&memory::UNREACHABLE_TRANSPORT_BLOCK_POSITIONS)
            .unwrap_or_default()
    }

    fn is_position_already_visited(
        visited_positions: &GlobalPosSet,
        unreachable_positions: &GlobalPosSet,
        target: &TransportItemTarget,
        world: &World,
    ) -> bool {
        let seen = |pos: BlockPos| {
            let pos = GlobalPos::new(world.key.clone(), pos);
            visited_positions.contains(&pos) || unreachable_positions.contains(&pos)
        };
        seen(target.pos)
            || Self::get_connected_targets(target, world)
                .into_iter()
                .flatten()
                .any(|connected| seen(connected.pos))
    }

    fn has_finished_path(body: &E) -> bool {
        body.mob_base()
            .navigation()
            .lock()
            .path()
            .is_some_and(Path::is_done)
    }

    fn set_visited_block_pos(body: &E, world: &World, target: BlockPos) {
        let mut visited_positions = Self::get_visited_positions(body);
        visited_positions.insert(GlobalPos::new(world.key.clone(), target));
        if visited_positions.len() > MAX_VISITED_POSITIONS {
            Self::enter_cooldown_after_no_matching_target_found(body);
        } else {
            body.living_base().brain().set_memory_with_expiry(
                &memory::VISITED_BLOCK_POSITIONS,
                visited_positions,
                VISITED_POSITIONS_MEMORY_TIME,
            );
        }
    }

    fn mark_visited_block_pos_as_unreachable(body: &E, world: &World, target: BlockPos) {
        let pos = GlobalPos::new(world.key.clone(), target);
        let mut visited_positions = Self::get_visited_positions(body);
        visited_positions.remove(&pos);
        let mut unreachable_positions = Self::get_unreachable_positions(body);
        unreachable_positions.insert(pos);
        if unreachable_positions.len() > MAX_UNREACHABLE_POSITIONS {
            Self::enter_cooldown_after_no_matching_target_found(body);
            return;
        }
        let brain = body.living_base().brain();
        brain.set_memory_with_expiry(
            &memory::VISITED_BLOCK_POSITIONS,
            visited_positions,
            VISITED_POSITIONS_MEMORY_TIME,
        );
        brain.set_memory_with_expiry(
            &memory::UNREACHABLE_TRANSPORT_BLOCK_POSITIONS,
            unreachable_positions,
            VISITED_POSITIONS_MEMORY_TIME,
        );
    }

    fn is_wanted_block(&self, body: &E, state: BlockStateId) -> bool {
        if Self::is_picking_up_items(body) {
            (self.config.source_block_type)(state)
        } else {
            (self.config.destination_block_type)(state)
        }
    }

    fn get_interaction_range(body: &E) -> f64 {
        if Self::has_finished_path(body) {
            CLOSE_ENOUGH_TO_START_INTERACTING_WITH_TARGET_PATH_END_DISTANCE
        } else {
            CLOSE_ENOUGH_TO_START_INTERACTING_WITH_TARGET_DISTANCE
        }
    }

    /// Whether a body box centered at `from_pos` touches the target's shape grown by
    /// `distance` horizontally.
    fn is_within_target_distance(
        distance: f64,
        target: &TransportItemTarget,
        body: &E,
        from_pos: DVec3,
    ) -> bool {
        let bounding_box = body.bounding_box();
        let moved_box = WorldAabb::of_size(
            from_pos,
            bounding_box.width(),
            bounding_box.height(),
            bounding_box.depth(),
        );
        target
            .state
            .get_static_collision_shape()
            .bounds()
            .is_some_and(|bounds| {
                bounds
                    .inflate_xyz(distance, TARGET_VERTICAL_REACH, distance)
                    .at_block(target.pos)
                    .intersects(moved_box)
            })
    }

    fn can_see_any_target_side(target: &TransportItemTarget, world: &World, eye: DVec3) -> bool {
        let center = target.pos.get_center();
        Direction::ALL.into_iter().any(|direction| {
            let hit_target = center + direction.offset_vec().as_dvec3() * HALF_BLOCK;
            let hit = world.clip(eye, hit_target, ClipBlockShape::Collider, ClipFluid::None);
            !hit.miss && hit.block_pos == target.pos
        })
    }

    fn is_another_mob_interacting_with_target(
        &self,
        target: &TransportItemTarget,
        world: &World,
    ) -> bool {
        (self.config.should_queue_for_target)(target)
            || Self::get_connected_targets(target, world)
                .into_iter()
                .flatten()
                .any(|connected| (self.config.should_queue_for_target)(&connected))
    }

    fn is_picking_up_items(body: &E) -> bool {
        Self::main_hand_item(body).is_empty()
    }

    fn main_hand_item(body: &E) -> ItemStack {
        body.living_base()
            .equipment()
            .lock()
            .get_ref(EquipmentSlot::MainHand)
            .clone()
    }

    fn matches_getting_items_requirement(container: &ChestContainer) -> bool {
        let Ok(guard) = ContainerLockGuard::lock_all(&container.containers) else {
            return false;
        };
        !Self::container_items(&guard, container)
            .iter()
            .all(ItemStack::is_empty)
    }

    fn matches_leaving_items_requirement(body: &E, container: &ChestContainer) -> bool {
        let Ok(guard) = ContainerLockGuard::lock_all(&container.containers) else {
            return false;
        };
        let items = Self::container_items(&guard, container);
        let main_hand = Self::main_hand_item(body);
        items.iter().all(ItemStack::is_empty)
            || items
                .iter()
                .any(|item| ItemStack::is_same_item(item, &main_hand))
    }

    /// The container's items in vanilla slot order, first half first.
    fn container_items(guard: &ContainerLockGuard, container: &ChestContainer) -> Vec<ItemStack> {
        container
            .containers
            .iter()
            .filter_map(|half| guard.get(half.container_id()))
            .flat_map(|half| half.items().to_vec())
            .collect()
    }

    /// Takes up to [`TRANSPORTED_ITEM_MAX_STACK_SIZE`] items of the first filled slot.
    fn pick_up_items(&mut self, body: &E) {
        let Some(target) = &self.target else {
            return;
        };
        let picked = Self::pickup_item_from_container(&target.container);
        body.living_base()
            .equipment()
            .lock()
            .set(EquipmentSlot::MainHand, picked);
        body.set_guaranteed_drop(EquipmentSlot::MainHand);
        Self::set_container_changed(&target.container);
        self.clear_memories_after_matching_target_found(body);
    }

    fn put_down_item(&mut self, body: &E) {
        let Some(target) = &self.target else {
            return;
        };
        let held = Self::main_hand_item(body);
        let left = Self::add_items_to_container(held, &target.container);
        Self::set_container_changed(&target.container);
        let emptied = left.is_empty();
        body.living_base()
            .equipment()
            .lock()
            .set(EquipmentSlot::MainHand, left);
        if emptied {
            self.clear_memories_after_matching_target_found(body);
        } else {
            self.stop_targeting_current_target(body);
        }
    }

    fn set_container_changed(container: &ChestContainer) {
        let Ok(mut guard) = ContainerLockGuard::lock_all(&container.containers) else {
            return;
        };
        for half in &container.containers {
            guard.set_changed(half.container_id());
        }
    }

    fn pickup_item_from_container(container: &ChestContainer) -> ItemStack {
        let Ok(mut guard) = ContainerLockGuard::lock_all(&container.containers) else {
            return ItemStack::empty();
        };
        for half in &container.containers {
            let id = half.container_id();
            let Some(slot) = guard.get(id).and_then(|items| {
                items
                    .items()
                    .iter()
                    .position(|item| !item.is_empty())
                    .map(|slot| (slot, items.get_item(slot).count()))
            }) else {
                continue;
            };
            let (slot, count) = slot;
            return guard
                .remove_item(id, slot, count.min(TRANSPORTED_ITEM_MAX_STACK_SIZE))
                .unwrap_or_else(ItemStack::empty);
        }
        ItemStack::empty()
    }

    /// Vanilla `addItemsToContainer`, including its quirk of taking the free room, not
    /// the items actually moved, off the held stack when topping up a slot.
    fn add_items_to_container(mut item_stack: ItemStack, container: &ChestContainer) -> ItemStack {
        let Ok(mut guard) = ContainerLockGuard::lock_all(&container.containers) else {
            return item_stack;
        };
        for half in &container.containers {
            let id = half.container_id();
            let size = guard.get(id).map_or(0, Container::get_container_size);
            for slot in 0..size {
                let Some(mut container_stack) =
                    guard.get(id).map(|items| items.get_item(slot).clone())
                else {
                    continue;
                };
                if container_stack.is_empty() {
                    guard.set_item(id, slot, item_stack);
                    return ItemStack::empty();
                }
                let max_stack_size = container_stack.max_stack_size();
                if ItemStack::is_same_item_same_components(&container_stack, &item_stack)
                    && container_stack.count() < max_stack_size
                {
                    let count_that_can_be_added = max_stack_size - container_stack.count();
                    let count_to_add = count_that_can_be_added.min(item_stack.count());
                    container_stack.set_count(container_stack.count() + count_to_add);
                    item_stack.set_count(item_stack.count() - count_that_can_be_added);
                    guard.set_item(id, slot, container_stack);
                    if item_stack.is_empty() {
                        return ItemStack::empty();
                    }
                }
            }
        }
        item_stack
    }

    fn stop_targeting_current_target(&mut self, body: &E) {
        self.ticks_since_reaching_target = 0;
        self.target = None;
        body.mob_base().navigation().lock().stop();
        body.living_base()
            .brain()
            .erase_memory(&memory::WALK_TARGET);
    }

    fn clear_memories_after_matching_target_found(&mut self, body: &E) {
        self.stop_targeting_current_target(body);
        let brain = body.living_base().brain();
        brain.erase_memory(&memory::VISITED_BLOCK_POSITIONS);
        brain.erase_memory(&memory::UNREACHABLE_TRANSPORT_BLOCK_POSITIONS);
    }

    fn enter_cooldown_after_no_matching_target_found(body: &E) {
        body.mob_base().navigation().lock().stop();
        let brain = body.living_base().brain();
        brain.erase_memory(&memory::WALK_TARGET);
        brain.set_memory(&memory::TRANSPORT_ITEMS_COOLDOWN_TICKS, IDLE_COOLDOWN);
        brain.erase_memory(&memory::VISITED_BLOCK_POSITIONS);
        brain.erase_memory(&memory::UNREACHABLE_TRANSPORT_BLOCK_POSITIONS);
    }

    /// Stops walking but keeps falling (vanilla's own `stopInPlace`).
    fn stop_in_place(body: &E) {
        body.mob_base().navigation().lock().stop();
        body.set_travel_input(LivingTravelInput::ZERO);
        body.set_mob_speed(0.0);
        let velocity = body.velocity();
        body.set_velocity(DVec3::new(0.0, velocity.y, 0.0));
    }
}

impl<E: PathfinderMob> BehaviorHooks<E> for TransportItemsBetweenContainers<E> {
    fn check_extra_start_conditions(&mut self, ctx: &BehaviorContext<'_, E>) -> bool {
        !ctx.body.is_leashed()
    }

    fn start(&mut self, ctx: &BehaviorContext<'_, E>) {
        Self::set_can_path_to_targets_below_surface(ctx.body, true);
    }

    fn can_still_use(&mut self, ctx: &BehaviorContext<'_, E>) -> bool {
        !ctx.brain()
            .has_memory_value(&memory::TRANSPORT_ITEMS_COOLDOWN_TICKS)
            && !ctx.body.is_panicking()
            && !ctx.body.is_leashed()
    }

    fn timed_out(&self, _end_timestamp: i64, _timestamp: i64) -> bool {
        false
    }

    fn tick(&mut self, ctx: &BehaviorContext<'_, E>) {
        let world: &World = ctx.world;
        let body = ctx.body;
        let updated_invalid_target = self.update_invalid_target(world, body);
        if self.target.is_none() {
            BehaviorHooks::stop(self, ctx);
            return;
        }
        if updated_invalid_target {
            return;
        }
        if self.state == TransportItemState::Queuing {
            self.on_queuing_for_target(world, body);
        }
        if self.state == TransportItemState::Travelling {
            self.on_travel_to_target(world, body);
        }
        if self.state == TransportItemState::Interacting {
            self.on_reached_target(body);
        }
    }

    fn stop(&mut self, ctx: &BehaviorContext<'_, E>) {
        self.on_start_travelling(ctx.body);
        Self::set_can_path_to_targets_below_surface(ctx.body, false);
    }
}
