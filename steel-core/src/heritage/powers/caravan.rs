//! Two-phase campsite transport. A llama carries the layout and weak references.
//! Inventory data stays authoritative at the original blocks until a safe landing.
use super::{Arc, Entity, Player, Weak, World, WorldAabb};
use crate::{
    behavior::blocks::ChestBlock,
    block_entity::{
        BlockEntity, SharedBlockEntity,
        entities::{BarrelBlockEntity, BrewingStandBlockEntity, ChestBlockEntity},
    },
};
use steel_registry::{
    blocks::{
        block_state_ext::BlockStateExt,
        properties::{BedPart, BlockStateProperties as Props, ChestType},
    },
    vanilla_block_tags::BlockTag,
    vanilla_blocks as b,
};
use steel_utils::{BlockPos, BlockStateId, Downcast, types::UpdateFlags};

const RADIUS: i32 = 3;
const HEIGHT: i32 = 4;
// As for vanilla strict clone, defer physics until every paired block is in place.
const MOVE: UpdateFlags = UpdateFlags::UPDATE_CLIENTS
    .union(UpdateFlags::UPDATE_KNOWN_SHAPE)
    .union(UpdateFlags::UPDATE_SUPPRESS_DROPS)
    .union(UpdateFlags::UPDATE_SKIP_BLOCK_ENTITY_SIDEEFFECTS)
    .union(UpdateFlags::UPDATE_SKIP_ON_PLACE);
const BUSY: &str = "Caravan · close containers, unlock chests and empty occupied beds";
const CHANGED: &str = "Caravan · camp changed or unloaded. Leave it in place and recast nearby";
const BLOCKED: &str = "Caravan · find clear, level ground and crouch again";
const DENIED: &str = "Caravan · cannot build here";

struct Piece {
    source: BlockPos,
    state: BlockStateId,
    entity: Option<Weak<dyn BlockEntity>>,
}

pub(super) struct Cargo {
    pub(super) origin: BlockPos,
    pieces: Vec<Piece>,
}

fn portable(state: BlockStateId) -> bool {
    let block = state.get_block();
    [
        BlockTag::BEDS,
        BlockTag::CAMPFIRES,
        BlockTag::WOOL,
        BlockTag::WOOL_CARPETS,
        BlockTag::PLANKS,
        BlockTag::FENCES,
        BlockTag::ANVIL,
    ]
    .iter()
    .any(|tag| block.has_tag(tag))
        || [
            &b::CHEST,
            &b::TRAPPED_CHEST,
            &b::BARREL,
            &b::CRAFTING_TABLE,
            &b::FURNACE,
            &b::BLAST_FURNACE,
            &b::SMOKER,
            &b::SMITHING_TABLE,
            &b::CARTOGRAPHY_TABLE,
            &b::GRINDSTONE,
            &b::STONECUTTER,
            &b::LOOM,
            &b::FLETCHING_TABLE,
            &b::BREWING_STAND,
            &b::ENCHANTING_TABLE,
            &b::BOOKSHELF,
            &b::ENDER_CHEST,
            &b::CAULDRON,
            &b::WATER_CAULDRON,
            &b::LANTERN,
            &b::SOUL_LANTERN,
            &b::TORCH,
            &b::SOUL_TORCH,
            &b::HAY_BLOCK,
        ]
        .contains(&block)
}

fn partner(pos: BlockPos, state: BlockStateId) -> Option<BlockPos> {
    if state
        .try_get_value(&Props::CHEST_TYPE)
        .is_some_and(|t| t != ChestType::Single)
    {
        return Some(ChestBlock::get_connected_block_pos(pos, state));
    }
    let part = state.try_get_value(&Props::BED_PART)?;
    let facing = state.get_value(&Props::HORIZONTAL_FACING);
    Some(pos.relative(if part == BedPart::Head {
        facing.opposite()
    } else {
        facing
    }))
}

fn allowed(p: &Player, w: &World, pos: BlockPos) -> bool {
    w.is_in_world_bounds(pos)
        && w.is_block_ticking_chunk_loaded(pos)
        && w.world_border_snapshot()
            .is_within_bounds(WorldAabb::of_size(pos.get_center(), 1., 1., 1.))
        && p.get_abilities().may_build
        && p.may_interact(w, pos)
        && !p.block_action_restricted(w, pos)
}

fn check(
    p: &Player,
    w: &World,
    pos: BlockPos,
    state: BlockStateId,
) -> Result<Option<SharedBlockEntity>, &'static str> {
    if !allowed(p, w, pos) {
        return Err(DENIED);
    }
    if state.has_fluid()
        || state.try_get_value(&Props::OCCUPIED) == Some(true)
        || state.try_get_value(&Props::OPEN) == Some(true)
    {
        return Err(BUSY);
    }
    if !state.has_block_entity() {
        return Ok(None);
    }
    let be = w.get_block_entity(pos).ok_or(CHANGED)?;
    if be
        .as_randomizable_container()
        .is_some_and(|r| r.loot_table().is_some())
        || be
            .downcast_ref::<ChestBlockEntity>()
            .is_some_and(|c| !c.can_open(p) || ChestBlockEntity::get_open_count(w, pos) > 0)
        || be
            .downcast_ref::<BrewingStandBlockEntity>()
            .is_some_and(|c| !c.can_open(p))
        || be
            .downcast_ref::<BarrelBlockEntity>()
            .is_some_and(|c| !c.can_open(p))
    {
        return Err(BUSY);
    }
    Ok(Some(be))
}

fn transfer_data(w: &World, to: BlockPos, entity: Option<&SharedBlockEntity>) -> bool {
    let Some(be) = entity else { return true };
    let Some(new) = w.get_block_entity(to) else {
        return false;
    };
    if let Err(error) = new.load_with_owned_components(&be.save_custom_only()) {
        log::warn!("Caravan could not load block at {to:?}: {error}");
        return false;
    }
    new.base().set_components(be.base().stored_components());
    new.set_changed();
    true
}

impl Cargo {
    pub(super) fn pack(p: &Player, w: &World, origin: BlockPos) -> Result<Self, &'static str> {
        Self::collect(p, w, origin, false)
    }
    pub(super) fn building(p: &Player, w: &World, origin: BlockPos) -> Result<Self, &'static str> {
        Self::collect(p, w, origin, true)
    }
    pub(super) fn layout(&self) -> impl Iterator<Item = (glam::DVec3, BlockStateId)> + '_ {
        self.pieces
            .iter()
            .map(|part| ((part.source.0 - self.origin.0).as_dvec3(), part.state))
    }
    fn collect(p: &Player, w: &World, origin: BlockPos, build: bool) -> Result<Self, &'static str> {
        let mut pieces = Vec::new();
        for y in 0..HEIGHT {
            for x in -RADIUS..=RADIUS {
                for z in -RADIUS..=RADIUS {
                    let source = origin.offset(x, y, z);
                    if !w.is_loaded(source) {
                        return Err(CHANGED);
                    }
                    let state = w.get_block_state(source);
                    let structural = build
                        && ([
                            BlockTag::SLABS,
                            BlockTag::STAIRS,
                            BlockTag::WALLS,
                            BlockTag::LOGS,
                        ]
                        .iter()
                        .any(|tag| state.get_block().has_tag(tag))
                            || [
                                &b::GLASS,
                                &b::GLASS_PANE,
                                &b::BRICKS,
                                &b::STONE_BRICKS,
                                &b::COBBLESTONE,
                                &b::SEA_LANTERN,
                                &b::QUARTZ_BLOCK,
                            ]
                            .contains(&state.get_block()));
                    if !portable(state) && !structural {
                        continue;
                    }
                    let entity = check(p, w, source, state)?.as_ref().map(Arc::downgrade);
                    pieces.push(Piece {
                        source,
                        state,
                        entity,
                    });
                }
            }
        }
        for item in &pieces {
            if let Some(other) = partner(item.source, item.state)
                && !pieces
                    .iter()
                    .any(|i| i.source == other && i.state.get_block() == item.state.get_block())
            {
                return Err("Caravan · centre the camp so both halves fit within seven blocks");
            }
        }
        Ok(Self { origin, pieces })
    }

    pub(super) fn len(&self) -> usize {
        self.pieces.len()
    }

    pub(super) fn land(
        &self,
        p: &Player,
        w: &Arc<World>,
        dest: BlockPos,
    ) -> Result<(), &'static str> {
        let delta = dest.0 - self.origin.0;
        let mut plan = Vec::with_capacity(self.len());
        for piece in &self.pieces {
            let src = piece.source;
            let to = BlockPos(src.0 + delta);
            if !w.is_block_ticking_chunk_loaded(src) || w.get_block_state(src) != piece.state {
                return Err(CHANGED);
            }
            let entity = check(p, w, src, piece.state)?;
            if let Some(token) = &piece.entity
                && !entity
                    .as_ref()
                    .is_some_and(|be| token.ptr_eq(&Arc::downgrade(be)))
            {
                return Err(CHANGED);
            }
            if !allowed(p, w, to) {
                return Err(DENIED);
            }
            if !w.get_block_state(to).is_air()
                || (src.y() == self.origin.y() && !w.get_block_state(to.below()).is_solid())
                || w.has_entity_in_aabb_matching(
                    &WorldAabb::of_size(to.get_center(), 1., 1., 1.),
                    |e| {
                        e.as_living_entity().is_some()
                            && !e
                                .base()
                                .temporary_summon
                                .load(std::sync::atomic::Ordering::Relaxed)
                    },
                )
            {
                return Err(BLOCKED);
            }
            plan.push((src, to, piece.state, entity));
        }
        // Stage all writes before removing a single original. Suppress drops on
        // rollback, including partially loaded container data.
        let air = b::AIR.default_state();
        for (i, (_, to, state, entity)) in plan.iter().enumerate() {
            let placed = w.set_block(*to, *state, MOVE);
            let ok = placed && transfer_data(w, *to, entity.as_ref());
            if !ok {
                for (_, at, _, _) in plan.iter().take(i + usize::from(placed)) {
                    w.set_block(*at, air, MOVE);
                }
                return Err(BLOCKED);
            }
        }
        for (i, (src, _, state, _)) in plan.iter().enumerate().rev() {
            if w.set_block_if_unchanged(*src, *state, air, MOVE)
                == crate::world::ConditionalBlockSetResult::Changed
            {
                continue;
            }
            // Never discard the only copy if the source became unavailable.
            for (j, (old, at, previous, _)) in plan.iter().enumerate() {
                if j > i
                    && (!w.set_block(*old, *previous, MOVE)
                        || !transfer_data(w, *old, w.get_block_entity(*at).as_ref()))
                {
                    log::error!("Caravan rollback left cargo at {at:?} instead of {old:?}");
                    continue;
                }
                w.set_block(*at, air, MOVE);
            }
            return Err(CHANGED);
        }
        for (src, to, state, _) in plan.iter().rev() {
            w.update_neighbors_on_block_set(*src, *state);
            w.update_neighbors_on_block_set(*to, air);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        behavior::init_behaviors,
        chunk::{chunk_holder::TickingReadiness, chunk_ticket_manager::ChunkTicketLevel},
        entity::{init_entities, next_entity_id},
        inventory::lock::ContainerLockGuard,
        player::ResetReason,
        test_support::{TestPlayerBuilder, fresh_test_world, insert_ready_full_chunk},
    };
    use steel_registry::{init_vanilla_registry, item_stack::ItemStack, vanilla_items};
    use steel_utils::ChunkPos;

    #[test]
    fn blocked_landing_preserves_camp_and_retry_moves_latest_chest_contents_once() {
        init_vanilla_registry();
        init_behaviors();
        init_entities();
        let fixture = fresh_test_world("caravan_move");
        let w = &fixture.world;
        let chunk = ChunkPos::new(0, 0);
        let holder = insert_ready_full_chunk(w, chunk);
        holder.set_simulation_level(Some(ChunkTicketLevel::ENTITY_TICKING_CHUNK));
        holder.transition_ticking_readiness(TickingReadiness::EntityTicking);
        w.update_entity_chunk_visibility(chunk, holder.entity_visibility());
        let p = TestPlayerBuilder::new(Arc::clone(w), "Traveller", next_entity_id()).build();
        assert!(w.add_player(Arc::clone(&p), ResetReason::InitialJoin));
        let _ = p.mark_joined_world();
        let from = BlockPos::new(4, 65, 5);
        let dest = from.offset(7, 0, 0);
        p.teleport_to(from.get_center()).unwrap();
        for center in [from, dest] {
            for x in 1..=2 {
                w.set_block(center.offset(x, -1, 0), b::STONE.default_state(), MOVE);
            }
        }
        let old = from.offset(1, 0, 0);
        let new = dest.offset(1, 0, 0);
        let obstacle = dest.offset(2, 0, 0);
        w.set_block(old, b::CHEST.default_state(), MOVE);
        w.set_block(
            from.offset(2, 0, 0),
            b::CRAFTING_TABLE.default_state(),
            MOVE,
        );
        w.set_block(obstacle, b::GOLD_BLOCK.default_state(), MOVE);
        let cargo = Cargo::pack(&p, w, from).unwrap();
        assert_eq!(cargo.len(), 2);
        p.teleport_to(dest.get_center()).unwrap();
        assert_eq!(cargo.land(&p, w, dest), Err(BLOCKED));
        assert!(w.get_block_state(new).is_air());
        assert_eq!(w.get_block_state(obstacle), b::GOLD_BLOCK.default_state());
        let original = w.get_block_entity(old).unwrap();
        let chest = original.container_ref().unwrap();
        {
            let mut guard = ContainerLockGuard::lock_all(&[&chest]).unwrap();
            assert!(guard.set_item(
                chest.container_id(),
                3,
                ItemStack::with_count(&vanilla_items::DIAMOND, 7)
            ));
        }
        w.set_block(obstacle, b::AIR.default_state(), MOVE);
        cargo.land(&p, w, dest).unwrap();
        assert!(w.get_block_state(old).is_air());
        assert!(w.get_block_entity(old).is_none());
        assert_eq!(
            w.get_block_state(obstacle),
            b::CRAFTING_TABLE.default_state()
        );
        assert_eq!(cargo.land(&p, w, dest), Err(CHANGED));
        let moved = w.get_block_entity(new).unwrap();
        let storage = moved.container_ref().unwrap();
        let guard = ContainerLockGuard::lock_all(&[&storage]).unwrap();
        let stack = guard.get(storage.container_id()).unwrap().get_item(3);
        assert!(stack.is(&vanilla_items::DIAMOND) && stack.count() == 7);
    }
}
