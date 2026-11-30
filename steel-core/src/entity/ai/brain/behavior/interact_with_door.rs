//! Vanilla `InteractWithDoor`: opens doors on the body's path and closes them behind it.

use std::sync::Arc;

use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::BlockStateProperties;
use steel_registry::vanilla_block_tags::BlockTag;
use steel_utils::{BlockPos, BlockStateId, GlobalPos};

use super::{BehaviorBuilder, BehaviorContext, BehaviorControl, present, registered};
use crate::behavior::BLOCK_BEHAVIORS;
use crate::entity::ai::brain::Brain;
use crate::entity::ai::brain::memory::{self, GlobalPosSet, LivingEntityHandle};
use crate::entity::ai::node::Node;
use crate::entity::ai::path::Path;
use crate::entity::{Entity, LivingEntity, Mob};
use crate::world::World;

/// Ticks between door checks once the body has moved on to a new path node.
const COOLDOWN_BEFORE_RERUNNING_IN_SAME_NODE: i32 = 20;
/// Doors farther than this from the body are forgotten rather than closed.
const SKIP_CLOSING_DOOR_IF_FURTHER_AWAY_THAN: f64 = 3.0;
/// Mobs of the body's type within this distance of a door may be walking through it.
const MAX_DISTANCE_TO_HOLD_DOOR_OPEN_FOR_OTHER_MOBS: f64 = 2.0;

/// Opens doors on the path and closes those passed (vanilla `InteractWithDoor`).
///
/// Vanilla's `PATH` memory is the navigation's own path object, so it reads how far
/// the body has walked along it. Steel's `PATH` memory holds a snapshot taken when
/// navigation adopted the path, so while it is set this reads the progress from the
/// body's live navigation path, falling back to the snapshot once navigation dropped
/// its path.
pub struct InteractWithDoor;

impl InteractWithDoor {
    /// The behavior, with its own record of the node it last checked.
    pub fn create<E: Mob>() -> impl BehaviorControl<E> {
        let mut last_checked_node: Option<BlockPos> = None;
        let mut remaining_cooldown = 0;
        BehaviorBuilder::create(
            (
                present(&memory::PATH),
                registered(&memory::DOORS_TO_CLOSE),
                registered(&memory::NEAREST_LIVING_ENTITIES),
            ),
            move |ctx: &BehaviorContext<'_, E>, (path_memory, doors_memory, nearest_entities)| {
                let path = Self::live_path(ctx.body).unwrap_or_else(|| path_memory.get().clone());
                if path.not_started() || path.is_done() {
                    return false;
                }
                let (Some(from_node), Some(to_node)) = (
                    path.previous_node().map(Node::as_block_pos),
                    path.next_node().map(Node::as_block_pos),
                ) else {
                    return false;
                };
                if last_checked_node == Some(to_node) {
                    remaining_cooldown = COOLDOWN_BEFORE_RERUNNING_IN_SAME_NODE;
                } else {
                    remaining_cooldown -= 1;
                    if remaining_cooldown > 0 {
                        return false;
                    }
                }
                last_checked_node = Some(to_node);

                let world = ctx.world;
                let body = ctx.body;
                let mut doors = doors_memory.try_get().cloned();
                let from_state = world.get_block_state(from_node);
                if Self::is_mob_interactable_door(from_state) {
                    Self::set_open(world, body, from_state, from_node, true);
                    Self::remember_door_to_close(&mut doors, world, from_node);
                }
                let to_state = world.get_block_state(to_node);
                if Self::is_mob_interactable_door(to_state)
                    && Self::set_open(world, body, to_state, to_node, true)
                {
                    Self::remember_door_to_close(&mut doors, world, to_node);
                }
                if let Some(mut doors) = doors {
                    Self::close_doors_that_i_have_opened_or_passed_through(
                        world,
                        body,
                        Some(from_node),
                        Some(to_node),
                        &mut doors,
                        nearest_entities.try_get().map(|entities| &**entities),
                    );
                    doors_memory.set(ctx.brain(), doors);
                }
                true
            },
        )
    }

    /// The body's navigation path, which `PATH` stands for while set.
    fn live_path(body: &(impl Mob + ?Sized)) -> Option<Path> {
        body.mob_base().navigation().lock().path().cloned()
    }

    /// Vanilla `state.is(MOB_INTERACTABLE_DOORS, s -> s.getBlock() instanceof DoorBlock)`.
    fn is_mob_interactable_door(state: BlockStateId) -> bool {
        let block = state.get_block();
        block.has_tag(&BlockTag::MOB_INTERACTABLE_DOORS)
            && BLOCK_BEHAVIORS.get_behavior(block).is_door_block()
    }

    /// Opens or closes the door unless it already is (vanilla `DoorBlock.setOpen`),
    /// returning whether it was in the other state.
    fn set_open(
        world: &Arc<World>,
        body: &dyn Entity,
        state: BlockStateId,
        pos: BlockPos,
        open: bool,
    ) -> bool {
        if state.get_value(&BlockStateProperties::OPEN) == open {
            return false;
        }
        BLOCK_BEHAVIORS
            .get_behavior(state.get_block())
            .set_door_open(state, world, pos, Some(body), open);
        true
    }

    fn remember_door_to_close(doors: &mut Option<GlobalPosSet>, world: &World, pos: BlockPos) {
        doors
            .get_or_insert_default()
            .insert(GlobalPos::new(world.key.clone(), pos));
    }

    /// Closes the remembered doors the body is neither in nor about to enter, unless
    /// another mob of its type is walking through; every door handled is forgotten.
    pub fn close_doors_that_i_have_opened_or_passed_through(
        world: &Arc<World>,
        body: &dyn LivingEntity,
        moving_from: Option<BlockPos>,
        moving_to: Option<BlockPos>,
        doors: &mut GlobalPosSet,
        nearest_entities: Option<&[LivingEntityHandle]>,
    ) {
        doors.retain(|door| {
            let door_pos = door.pos;
            if moving_from == Some(door_pos) || moving_to == Some(door_pos) {
                return true;
            }
            if Self::is_door_too_far_away(world, body, door) {
                return false;
            }
            let state = world.get_block_state(door_pos);
            if !Self::is_mob_interactable_door(state)
                || !state.get_value(&BlockStateProperties::OPEN)
                || Self::are_other_mobs_coming_through_door(body, door_pos, nearest_entities)
            {
                return false;
            }
            Self::set_open(world, body.as_entity_event_source(), state, door_pos, false);
            false
        });
    }

    fn are_other_mobs_coming_through_door(
        body: &dyn LivingEntity,
        door_pos: BlockPos,
        nearest_entities: Option<&[LivingEntityHandle]>,
    ) -> bool {
        nearest_entities.is_some_and(|entities| {
            entities
                .iter()
                .filter(|other| other.entity_type() == body.entity_type())
                .filter(|other| {
                    door_pos.closer_to_center_than(
                        other.position(),
                        MAX_DISTANCE_TO_HOLD_DOOR_OPEN_FOR_OTHER_MOBS,
                    )
                })
                .any(|other| {
                    other
                        .living()
                        .is_some_and(|living| Self::is_mob_coming_through_door(living, door_pos))
                })
        })
    }

    fn is_mob_coming_through_door(other: &dyn LivingEntity, door_pos: BlockPos) -> bool {
        let brain: &Brain = other.living_base().brain();
        let Some(remembered) = brain.get_memory(&memory::PATH) else {
            return false;
        };
        let path = other
            .as_mob()
            .and_then(Self::live_path)
            .unwrap_or(remembered);
        if path.is_done() {
            return false;
        }
        let Some(moving_from) = path.previous_node() else {
            return false;
        };
        door_pos == moving_from.as_block_pos()
            || path
                .next_node()
                .is_some_and(|moving_to| door_pos == moving_to.as_block_pos())
    }

    fn is_door_too_far_away(world: &World, body: &dyn LivingEntity, door: &GlobalPos) -> bool {
        door.dimension != world.key
            || !door
                .pos
                .closer_to_center_than(body.position(), SKIP_CLOSING_DOOR_IF_FURTHER_AWAY_THAN)
    }
}
