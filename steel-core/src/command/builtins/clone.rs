//! Vanilla `/clone` command.

use std::collections::VecDeque;
use std::sync::Arc;

use glam::IVec3;
use simdnbt::owned::NbtCompound;
use steel_registry::{
    blocks::block_state_ext::BlockStateExt as _, data_components::DataComponentMap, vanilla_blocks,
};
use steel_utils::{
    BlockPos, BlockStateId, BoundingBox, Identifier, translations, types::UpdateFlags,
};
use text_components::TextComponent;

use super::super::{
    brigadier::{CommandNodeBuilder, CommandSyntaxError},
    execution::{
        BlockPredicate, CommandSource, SteelArgumentType, SteelCommandContext, SteelCommandRuntime,
        argument, literal,
    },
    registration::CommandRegistration,
};
use super::block_region::ensure_within_block_limit;
use super::execute::{
    ensure_region_chunks_block_ticking, ensure_region_chunks_loaded, loaded_block_position_in,
};
use crate::block_entity::SharedBlockEntity;
use crate::world::World;

type Builder = CommandNodeBuilder<CommandSource, SteelCommandRuntime>;

/// Flags vanilla adds to every `/clone` placement in `strict` mode (`816`).
const STRICT_FLAGS: UpdateFlags = UpdateFlags::UPDATE_KNOWN_SHAPE
    .union(UpdateFlags::UPDATE_SUPPRESS_DROPS)
    .union(UpdateFlags::UPDATE_SKIP_BLOCK_ENTITY_SIDEEFFECTS)
    .union(UpdateFlags::UPDATE_SKIP_ON_PLACE);

/// Where a `/clone` side takes its world from.
#[derive(Clone, Copy)]
enum DimensionSelector {
    /// The command source's world.
    Source,
    /// A world argument with the given node name.
    Argument(&'static str),
}

impl DimensionSelector {
    fn resolve(
        self,
        context: &SteelCommandContext<CommandSource>,
    ) -> Result<Arc<World>, CommandSyntaxError> {
        match self {
            Self::Source => Ok(Arc::clone(context.source().world())),
            Self::Argument(name) => context.world_argument(name)?.resolve(context.source()),
        }
    }
}

#[derive(Clone, Copy)]
struct Dimensions {
    from: DimensionSelector,
    to: DimensionSelector,
}

/// Which source blocks a `/clone` copies.
#[derive(Clone, Copy)]
enum FilterSelector {
    /// `replace` and the bare command: every block.
    All,
    /// `masked`: every non-air block.
    Masked,
    /// `filtered <filter>`.
    Argument,
}

enum CloneFilter<'predicate> {
    All,
    Masked,
    Predicate(&'predicate BlockPredicate),
}

impl CloneFilter<'_> {
    fn matches(&self, world: &World, pos: BlockPos, state: BlockStateId) -> bool {
        match self {
            Self::All => true,
            Self::Masked => !state.is_air(),
            Self::Predicate(predicate) => predicate.matches(world, pos),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CloneMode {
    Force,
    Move,
    Normal,
}

impl CloneMode {
    const fn can_overlap(self) -> bool {
        matches!(self, Self::Force | Self::Move)
    }
}

pub(super) fn registration() -> CommandRegistration<CommandSource> {
    CommandRegistration::new(Identifier::vanilla_static("clone"), |_| command())
}

fn command() -> Builder {
    literal("clone")
        .then(begin_end_destination_and_mode_suffix(
            DimensionSelector::Source,
        ))
        .then(literal("from").then(
            argument("sourceDimension", SteelArgumentType::world()).then(
                begin_end_destination_and_mode_suffix(DimensionSelector::Argument(
                    "sourceDimension",
                )),
            ),
        ))
}

fn begin_end_destination_and_mode_suffix(from: DimensionSelector) -> Builder {
    argument("begin", SteelArgumentType::block_pos()).then(
        argument("end", SteelArgumentType::block_pos())
            .then(destination_and_strict_suffix(Dimensions {
                from,
                to: DimensionSelector::Source,
            }))
            .then(literal("to").then(
                argument("targetDimension", SteelArgumentType::world()).then(
                    destination_and_strict_suffix(Dimensions {
                        from,
                        to: DimensionSelector::Argument("targetDimension"),
                    }),
                ),
            )),
    )
}

fn destination_and_strict_suffix(dimensions: Dimensions) -> Builder {
    mode_suffix(
        dimensions,
        false,
        argument("destination", SteelArgumentType::block_pos()),
    )
    .then(mode_suffix(dimensions, true, literal("strict")))
}

fn mode_suffix(dimensions: Dimensions, strict: bool, builder: Builder) -> Builder {
    builder
        .executes(move |context| {
            execute_clone(
                context,
                dimensions,
                FilterSelector::All,
                CloneMode::Normal,
                strict,
            )
        })
        .then(wrap_with_clone_mode(
            dimensions,
            FilterSelector::All,
            strict,
            literal("replace"),
        ))
        .then(wrap_with_clone_mode(
            dimensions,
            FilterSelector::Masked,
            strict,
            literal("masked"),
        ))
        .then(literal("filtered").then(wrap_with_clone_mode(
            dimensions,
            FilterSelector::Argument,
            strict,
            argument("filter", SteelArgumentType::block_predicate()),
        )))
}

fn wrap_with_clone_mode(
    dimensions: Dimensions,
    filter: FilterSelector,
    strict: bool,
    builder: Builder,
) -> Builder {
    let executes = move |mode: CloneMode| {
        move |context: &SteelCommandContext<CommandSource>| {
            execute_clone(context, dimensions, filter, mode, strict)
        }
    };
    builder
        .executes(executes(CloneMode::Normal))
        .then(literal("force").executes(executes(CloneMode::Force)))
        .then(literal("move").executes(executes(CloneMode::Move)))
        .then(literal("normal").executes(executes(CloneMode::Normal)))
}

fn execute_clone(
    context: &SteelCommandContext<CommandSource>,
    dimensions: Dimensions,
    filter: FilterSelector,
    mode: CloneMode,
    strict: bool,
) -> Result<i32, CommandSyntaxError> {
    let from_world = dimensions.from.resolve(context)?;
    let begin = loaded_block_position_in(context, &from_world, "begin")?;
    let end = loaded_block_position_in(context, &from_world, "end")?;
    let to_world = dimensions.to.resolve(context)?;
    let destination = loaded_block_position_in(context, &to_world, "destination")?;
    let filter = match filter {
        FilterSelector::All => CloneFilter::All,
        FilterSelector::Masked => CloneFilter::Masked,
        FilterSelector::Argument => CloneFilter::Predicate(context.block_predicate("filter")?),
    };

    let count = clone_blocks(
        context.source().world(),
        CloneRequest {
            from_world: &from_world,
            to_world: &to_world,
            from: BoundingBox::from_corners(begin, end),
            destination,
            filter,
            mode,
            strict,
        },
    )?;

    let message = translations::COMMANDS_CLONE_SUCCESS
        .message([TextComponent::from(count.to_string())])
        .component();
    context.source().send_success(&message, true);
    Ok(count)
}

struct CloneRequest<'a> {
    from_world: &'a Arc<World>,
    to_world: &'a Arc<World>,
    from: BoundingBox,
    destination: BlockPos,
    filter: CloneFilter<'a>,
    mode: CloneMode,
    strict: bool,
}

/// A block-entity snapshot taken from the source and applied to the placed block entity.
struct BlockEntityData {
    custom: NbtCompound,
    components: DataComponentMap,
}

impl BlockEntityData {
    fn capture(entity: &SharedBlockEntity) -> Self {
        Self {
            custom: entity.save_custom_only(),
            components: entity.base().stored_components(),
        }
    }

    fn apply(self, entity: &SharedBlockEntity) {
        if let Err(error) = entity.load_with_owned_components(&self.custom) {
            log::warn!(
                "Failed to load cloned block entity data at {:?}: {error}",
                entity.get_block_pos(),
            );
        }
        entity.base().set_components(self.components);
        entity.set_changed();
    }
}

struct CloneBlockInfo {
    pos: BlockPos,
    state: BlockStateId,
    block_entity: Option<BlockEntityData>,
    previous_state_at_destination: BlockStateId,
}

/// The blocks selected for a clone, grouped by the order vanilla places them in.
struct ClonePlan {
    solid: Vec<CloneBlockInfo>,
    block_entities: Vec<CloneBlockInfo>,
    other: Vec<CloneBlockInfo>,
    /// Source positions to clear in `move` mode: block entities and solid blocks in scan order,
    /// then the remaining blocks in reverse scan order ahead of them.
    clear_blocks: VecDeque<BlockPos>,
}

impl ClonePlan {
    fn collect(
        from_world: &World,
        to_world: &World,
        from: BoundingBox,
        offset: IVec3,
        filter: &CloneFilter<'_>,
    ) -> Self {
        let mut plan = Self {
            solid: Vec::new(),
            block_entities: Vec::new(),
            other: Vec::new(),
            clear_blocks: VecDeque::new(),
        };
        for z in from.min_z()..=from.max_z() {
            for y in from.min_y()..=from.max_y() {
                for x in from.min_x()..=from.max_x() {
                    let source_pos = BlockPos::new(x, y, z);
                    let destination_pos = source_pos.offset(offset.x, offset.y, offset.z);
                    let state = from_world.get_block_state(source_pos);
                    if !filter.matches(from_world, source_pos, state) {
                        continue;
                    }
                    let info = |block_entity| CloneBlockInfo {
                        pos: destination_pos,
                        state,
                        block_entity,
                        previous_state_at_destination: to_world.get_block_state(destination_pos),
                    };
                    if let Some(block_entity) = from_world.get_block_entity(source_pos) {
                        let data = BlockEntityData::capture(&block_entity);
                        plan.block_entities.push(info(Some(data)));
                        plan.clear_blocks.push_back(source_pos);
                    } else if !state.is_solid_render()
                        && !from_world.is_collision_shape_full_block_at(source_pos, state)
                    {
                        plan.other.push(info(None));
                        plan.clear_blocks.push_front(source_pos);
                    } else {
                        plan.solid.push(info(None));
                        plan.clear_blocks.push_back(source_pos);
                    }
                }
            }
        }
        plan
    }

    /// Every selected block in placement order: solid, block entities, then the rest.
    fn blocks(&self) -> impl DoubleEndedIterator<Item = &CloneBlockInfo> {
        self.solid
            .iter()
            .chain(&self.block_entities)
            .chain(&self.other)
    }
}

/// Copies `request.from` of one world onto the destination of another in vanilla's phases:
/// solid blocks, then block entities, then the rest are placed over a barrier-filled area,
/// then neighbors are updated and scheduled block ticks are copied.
///
/// `limit_world` supplies the `commandModificationBlockLimit` game rule.
fn clone_blocks(limit_world: &World, request: CloneRequest<'_>) -> Result<i32, CommandSyntaxError> {
    let CloneRequest {
        from_world,
        to_world,
        from,
        destination: destination_start,
        filter,
        mode,
        strict,
    } = request;
    let destination_end = destination_start.offset(
        from.max_x() - from.min_x(),
        from.max_y() - from.min_y(),
        from.max_z() - from.min_z(),
    );
    let destination = BoundingBox::from_corners(destination_start, destination_end);
    if !mode.can_overlap() && Arc::ptr_eq(from_world, to_world) && destination.intersects(from) {
        return Err(CommandSyntaxError::dynamic(TextComponent::from(
            &translations::COMMANDS_CLONE_OVERLAP,
        )));
    }

    ensure_within_block_limit(limit_world, from, &translations::COMMANDS_CLONE_TOOBIG)?;
    // Placement reads the radius-one neighborhood of every written block, so written chunks
    // need block-ticking readiness (see `/fill`); read-only source chunks only need to be Full.
    if mode == CloneMode::Move {
        ensure_region_chunks_block_ticking(from_world, &from)?;
    } else {
        ensure_region_chunks_loaded(from_world, &from)?;
    }
    ensure_region_chunks_block_ticking(to_world, &destination)?;

    let offset = destination.min_corner() - from.min_corner();
    let mut plan = ClonePlan::collect(from_world, to_world, from, offset, &filter);

    let default_flags = UpdateFlags::UPDATE_CLIENTS
        | if strict {
            STRICT_FLAGS
        } else {
            UpdateFlags::empty()
        };
    let barrier = vanilla_blocks::BARRIER.default_state();
    if mode == CloneMode::Move {
        for pos in &plan.clear_blocks {
            from_world.set_block(*pos, barrier, default_flags | STRICT_FLAGS);
        }
        let standard_flags = if strict {
            default_flags
        } else {
            UpdateFlags::UPDATE_ALL
        };
        let air = vanilla_blocks::AIR.default_state();
        for pos in &plan.clear_blocks {
            from_world.set_block(*pos, air, standard_flags);
        }
    }

    for info in plan.blocks().rev() {
        to_world.set_block(info.pos, barrier, default_flags | STRICT_FLAGS);
    }

    let mut count = 0;
    for info in plan.blocks() {
        if to_world.set_block(info.pos, info.state, default_flags) {
            count += 1;
        }
    }

    for info in &mut plan.block_entities {
        if let Some(data) = info.block_entity.take()
            && let Some(new_block_entity) = to_world.get_block_entity(info.pos)
        {
            data.apply(&new_block_entity);
        }
        to_world.set_block(info.pos, info.state, default_flags);
    }

    if !strict {
        for info in plan.blocks().rev() {
            to_world.update_neighbors_on_block_set(info.pos, info.previous_state_at_destination);
        }
    }

    to_world.copy_scheduled_block_ticks_from(from_world, &from, offset);

    if count == 0 {
        return Err(CommandSyntaxError::dynamic(TextComponent::from(
            &translations::COMMANDS_CLONE_FAILED,
        )));
    }
    Ok(count)
}

#[cfg(test)]
mod tests;
