//! Dispenser and dropper block behaviors.

use std::sync::{Arc, Weak};

use steel_macros::block_behavior;
use steel_protocol::packets::game::SoundSource;
use steel_registry::block_entity_type::BlockEntityTypeRef;
use steel_registry::blocks::BlockRef;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::{BlockStateProperties, BoolProperty, EnumProperty};
use steel_registry::item_stack::ItemStack;
use steel_registry::stat::custom::CustomStatRef;
use steel_registry::{
    level_events, sound_events, vanilla_block_entity_types, vanilla_custom_stats,
    vanilla_game_events,
};
use steel_utils::{
    BlockPos, BlockStateId, Direction, Downcast as _, translations, types::UpdateFlags,
};

use crate::behavior::block::{BlockBehavior, BlockEntityCreation};
use crate::behavior::dispense::{
    BlockSource, DISPENSE_BEHAVIORS, DefaultDispenseItemBehavior, DispenseItemBehavior,
};
use crate::behavior::{BlockHitResult, BlockPlaceContext, InteractionResult, InventoryAccess};
use crate::block_entity::entities::{DispenserBlockEntity, add_item_to_container_at};
use crate::block_entity::{
    BLOCK_ENTITIES, BlockEntity as _, RandomizableContainer as _, SharedBlockEntity,
};
use crate::entity::Entity as _;
use crate::inventory::container::calculate_redstone_signal_from_containers;
use crate::inventory::lock::{ContainerLockGuard, ContainerRef};
use crate::inventory::menu::kinds::dispenser_menu;
use crate::nameable::Nameable as _;
use crate::player::Player;
use crate::world::{SignalGetter as _, World, game_event::GameEventContext};

const FACING: &EnumProperty<Direction> = &BlockStateProperties::FACING;
const TRIGGERED: &BoolProperty = &BlockStateProperties::TRIGGERED;
/// Vanilla `DispenserBlock.TRIGGER_DURATION`.
const TRIGGER_DURATION: i32 = 4;
const LOCKED_SOUND_VOLUME: f32 = 1.0;
const LOCKED_SOUND_PITCH: f32 = 1.0;

/// Which vanilla class a dispensing block behaves as.
#[derive(Clone, Copy, PartialEq, Eq)]
enum DispenserKind {
    /// `DispenserBlock`.
    Dispenser,
    /// `DropperBlock`.
    Dropper,
}

impl DispenserKind {
    const fn block_entity_type(self) -> BlockEntityTypeRef {
        match self {
            Self::Dispenser => &vanilla_block_entity_types::DISPENSER,
            Self::Dropper => &vanilla_block_entity_types::DROPPER,
        }
    }

    const fn inspect_stat(self) -> CustomStatRef {
        match self {
            Self::Dispenser => &vanilla_custom_stats::INSPECT_DISPENSER,
            Self::Dropper => &vanilla_custom_stats::INSPECT_DROPPER,
        }
    }
}

/// Vanilla `DispenserBlock`.
#[block_behavior]
pub struct DispenserBlock {
    block: BlockRef,
}

/// Vanilla `DropperBlock`: dispenses into the container it faces, else drops items.
#[block_behavior]
pub struct DropperBlock {
    block: BlockRef,
}

impl DispenserBlock {
    /// Creates dispenser behavior.
    #[must_use]
    pub const fn new(block: BlockRef) -> Self {
        Self { block }
    }
}

impl DropperBlock {
    /// Creates dropper behavior.
    #[must_use]
    pub const fn new(block: BlockRef) -> Self {
        Self { block }
    }
}

fn dispenser_at(world: &World, pos: BlockPos, kind: DispenserKind) -> Option<SharedBlockEntity> {
    world
        .get_block_entity(pos)
        .filter(|entity| entity.get_type() == kind.block_entity_type())
        .filter(|entity| entity.downcast_ref::<DispenserBlockEntity>().is_some())
}

fn read_slot(container: &ContainerRef, slot: usize) -> Option<ItemStack> {
    let guard = ContainerLockGuard::lock_all(&[container]).ok()?;
    Some(guard.get(container.container_id())?.get_item(slot).clone())
}

fn write_slot(container: &ContainerRef, slot: usize, stack: ItemStack) {
    if let Ok(mut guard) = ContainerLockGuard::lock_all(&[container]) {
        guard.set_item(container.container_id(), slot, stack);
    }
}

/// Vanilla `DispenserBlock.dispenseFrom` / `DropperBlock.dispenseFrom`.
fn dispense_from(world: &Arc<World>, state: BlockStateId, pos: BlockPos, kind: DispenserKind) {
    let Some(entity) = dispenser_at(world, pos, kind) else {
        log::warn!("Ignoring dispensing attempt without a matching block entity at {pos:?}");
        return;
    };
    let Some(dispenser) = entity.downcast_ref::<DispenserBlockEntity>() else {
        return;
    };
    let slot = match dispenser.get_random_slot() {
        Ok(slot) => slot,
        Err(error) => {
            log::error!("Could not unpack dispenser loot at {pos:?}: {error}");
            return;
        }
    };
    let Some(slot) = slot else {
        world.level_event(level_events::SOUND_DISPENSER_FAIL, pos, 0, None);
        if kind == DispenserKind::Dispenser {
            world.game_event(
                &vanilla_game_events::BLOCK_ACTIVATE,
                pos,
                &GameEventContext::new(None, Some(dispenser.get_block_state())),
            );
        }
        return;
    };
    let container = dispenser.container();
    let Some(stack) = read_slot(&container, slot) else {
        return;
    };
    let source = BlockSource {
        world,
        pos,
        state,
        block_entity: dispenser,
    };
    let remaining = match kind {
        DispenserKind::Dispenser => DISPENSE_BEHAVIORS
            .get_dispense_method(&stack)
            .dispense(&source, stack),
        DispenserKind::Dropper => {
            if stack.is_empty() {
                return;
            }
            drop_into_facing_container(&source, &container, stack)
        }
    };
    write_slot(&container, slot, remaining);
}

/// Vanilla `DropperBlock.dispenseFrom`'s transfer into the faced container.
fn drop_into_facing_container(
    source: &BlockSource<'_>,
    container: &ContainerRef,
    stack: ItemStack,
) -> ItemStack {
    let direction = source.world.get_block_state(source.pos).get_value(FACING);
    match add_item_to_container_at(
        source.world,
        source.pos.relative(direction),
        container,
        stack.copy_with_count(1),
        direction.opposite(),
    ) {
        None => DefaultDispenseItemBehavior.dispense(source, stack),
        Some(rest) if rest.is_empty() => {
            let mut remaining = stack;
            remaining.shrink(1);
            remaining
        }
        Some(_) => stack,
    }
}

/// Vanilla `useWithoutItem`: opens the menu, honoring the container lock, and awards the stat.
fn open(world: &Arc<World>, pos: BlockPos, player: &Player, kind: DispenserKind) {
    let Some(entity) = dispenser_at(world, pos, kind) else {
        return;
    };
    let Some(dispenser) = entity.downcast_ref::<DispenserBlockEntity>() else {
        return;
    };
    let title = dispenser.name();
    if dispenser.can_open(player) {
        if let Err(error) = dispenser.unpack_loot_table(Some(player)) {
            log::error!("Could not unpack dispenser loot at {pos:?}: {error}");
            return;
        }
        let container = dispenser.container();
        let inventory = Arc::clone(&player.inventory);
        player.open_menu(title, move |context| {
            dispenser_menu(inventory, context.container_id, container)
        });
    } else if !player.is_spectator() {
        player.send_overlay_message(
            &translations::CONTAINER_IS_LOCKED
                .message([title])
                .component(),
        );
        world.play_sound_at(
            &sound_events::BLOCK_CHEST_LOCKED,
            SoundSource::Blocks,
            pos.get_center(),
            LOCKED_SOUND_VOLUME,
            LOCKED_SOUND_PITCH,
            None,
        );
    }
    player.award_custom_stat(kind.inspect_stat());
}

fn analog_output(world: &World, pos: BlockPos) -> i32 {
    let Some(container) = world
        .get_block_entity(pos)
        .and_then(ContainerRef::from_block_entity)
    else {
        return 0;
    };
    let Ok(guard) = ContainerLockGuard::lock_all(&[&container]) else {
        return 0;
    };
    calculate_redstone_signal_from_containers(guard.get(container.container_id()))
}

macro_rules! impl_dispensing_block {
    ($name:ident, $kind:expr) => {
        impl BlockBehavior for $name {
            fn get_state_for_placement(
                &self,
                context: &BlockPlaceContext<'_>,
            ) -> Option<BlockStateId> {
                Some(
                    self.block
                        .default_state()
                        .set_value(FACING, context.get_nearest_looking_direction().opposite()),
                )
            }

            fn new_block_entity(
                &self,
                level: Weak<World>,
                pos: BlockPos,
                state: BlockStateId,
            ) -> BlockEntityCreation {
                BlockEntityCreation::from_registered_factory(BLOCK_ENTITIES.create(
                    $kind.block_entity_type(),
                    level,
                    pos,
                    state,
                ))
            }

            fn use_without_item(
                &self,
                _state: BlockStateId,
                world: &Arc<World>,
                pos: BlockPos,
                player: &Player,
                _hit_result: &BlockHitResult,
                _inv: &mut InventoryAccess,
            ) -> InteractionResult {
                open(world, pos, player, $kind);
                InteractionResult::Success
            }

            /// Vanilla `neighborChanged`: triggers on a rising signal at or above the block.
            fn handle_neighbor_changed(
                &self,
                state: BlockStateId,
                world: &Arc<World>,
                pos: BlockPos,
                _source_block: BlockRef,
                _moved_by_piston: bool,
            ) {
                let should_trigger =
                    world.has_neighbor_signal(pos) || world.has_neighbor_signal(pos.above());
                let triggered = state.get_value(TRIGGERED);
                if should_trigger && !triggered {
                    world.schedule_block_tick_default(pos, self.block, TRIGGER_DURATION);
                    world.set_block(
                        pos,
                        state.set_value(TRIGGERED, true),
                        UpdateFlags::UPDATE_CLIENTS,
                    );
                } else if !should_trigger && triggered {
                    world.set_block(
                        pos,
                        state.set_value(TRIGGERED, false),
                        UpdateFlags::UPDATE_CLIENTS,
                    );
                }
            }

            fn tick(&self, state: BlockStateId, world: &Arc<World>, pos: BlockPos) {
                dispense_from(world, state, pos, $kind);
            }

            /// Vanilla `Containers.updateNeighboursAfterDestroy`.
            fn affect_neighbors_after_removal(
                &self,
                _state: BlockStateId,
                world: &Arc<World>,
                pos: BlockPos,
                _moved: bool,
            ) {
                world.update_neighbor_for_output_signal(pos, self.block);
            }

            fn has_analog_output_signal(&self, _state: BlockStateId) -> bool {
                true
            }

            fn get_analog_output_signal(
                &self,
                _state: BlockStateId,
                world: &World,
                pos: BlockPos,
                _direction: Direction,
            ) -> i32 {
                analog_output(world, pos)
            }
        }
    };
}

impl_dispensing_block!(DispenserBlock, DispenserKind::Dispenser);
impl_dispensing_block!(DropperBlock, DispenserKind::Dropper);

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use steel_registry::blocks::properties::ChestType;
    use steel_registry::stat::vanilla_stat_types;
    use steel_registry::{init_vanilla_registry, vanilla_blocks, vanilla_items};
    use steel_utils::ChunkPos;

    use super::*;
    use crate::behavior::{BLOCK_BEHAVIORS, init_behaviors};
    use crate::block_entity::init_block_entities;
    use crate::test_support::{
        TestPlayerBuilder, TestWorld, dropped_items, fresh_test_world, insert_ready_full_chunk,
        use_block,
    };

    const POS: BlockPos = BlockPos::new(5, 64, 5);

    fn fixture(name: &'static str, block: BlockRef, facing: Direction) -> TestWorld {
        init_vanilla_registry();
        init_behaviors();
        init_block_entities();
        let fixture = fresh_test_world(name);
        insert_ready_full_chunk(&fixture.world, ChunkPos::from_block_pos(POS));
        assert!(fixture.world.set_block(
            POS,
            block.default_state().set_value(FACING, facing),
            UpdateFlags::UPDATE_NONE
        ));
        fixture
    }

    fn container(world: &World) -> ContainerRef {
        world
            .get_block_entity(POS)
            .and_then(ContainerRef::from_block_entity)
            .expect("dispenser container")
    }

    fn count_in(container: &ContainerRef) -> i32 {
        let guard = ContainerLockGuard::lock_all(&[container]).expect("lock");
        let storage = guard.get(container.container_id()).expect("container");
        (0..storage.get_container_size())
            .map(|slot| storage.get_item(slot).count())
            .sum()
    }

    fn fire(world: &Arc<World>, block: BlockRef) {
        BLOCK_BEHAVIORS
            .get_behavior(block)
            .tick(world.get_block_state(POS), world, POS);
    }

    #[test]
    fn rising_and_falling_redstone_toggle_triggered() {
        let fixture = fixture(
            "dispenser_trigger",
            &vanilla_blocks::DISPENSER,
            Direction::North,
        );
        let world = &fixture.world;
        let behavior = BLOCK_BEHAVIORS.get_behavior(&vanilla_blocks::DISPENSER);

        assert!(world.set_block(
            POS.east(),
            vanilla_blocks::REDSTONE_BLOCK.default_state(),
            UpdateFlags::UPDATE_NONE
        ));
        behavior.handle_neighbor_changed(
            world.get_block_state(POS),
            world,
            POS,
            &vanilla_blocks::REDSTONE_BLOCK,
            false,
        );
        assert!(world.get_block_state(POS).get_value(TRIGGERED));

        assert!(world.set_block(
            POS.east(),
            vanilla_blocks::AIR.default_state(),
            UpdateFlags::UPDATE_NONE
        ));
        behavior.handle_neighbor_changed(
            world.get_block_state(POS),
            world,
            POS,
            &vanilla_blocks::AIR,
            false,
        );
        assert!(!world.get_block_state(POS).get_value(TRIGGERED));
    }

    #[test]
    fn dispenser_ejects_one_item_with_the_default_behavior() {
        let fixture = fixture(
            "dispenser_default",
            &vanilla_blocks::DISPENSER,
            Direction::East,
        );
        let world = &fixture.world;
        let container = container(world);
        {
            let mut guard = ContainerLockGuard::lock_all(&[&container]).expect("lock");
            guard.set_item(
                container.container_id(),
                4,
                ItemStack::with_count(&vanilla_items::STONE, 3),
            );
        }

        fire(world, &vanilla_blocks::DISPENSER);

        assert_eq!(count_in(&container), 2);
        assert_eq!(
            dropped_items(world, POS.east().get_center()).len(),
            1,
            "one stone item entity in front"
        );
    }

    #[test]
    fn empty_dispenser_fails_without_dropping() {
        let fixture = fixture(
            "dispenser_empty",
            &vanilla_blocks::DISPENSER,
            Direction::East,
        );
        let world = &fixture.world;

        fire(world, &vanilla_blocks::DISPENSER);

        assert!(dropped_items(world, POS.east().get_center()).is_empty());
    }

    #[test]
    fn dropper_inserts_into_the_container_it_faces() {
        let fixture = fixture(
            "dropper_into_chest",
            &vanilla_blocks::DROPPER,
            Direction::East,
        );
        let world = &fixture.world;
        assert!(
            world.set_block(
                POS.east(),
                vanilla_blocks::CHEST
                    .default_state()
                    .set_value(&BlockStateProperties::CHEST_TYPE, ChestType::Single),
                UpdateFlags::UPDATE_NONE
            )
        );
        let dropper = container(world);
        {
            let mut guard = ContainerLockGuard::lock_all(&[&dropper]).expect("lock");
            guard.set_item(
                dropper.container_id(),
                0,
                ItemStack::with_count(&vanilla_items::STONE, 2),
            );
        }

        fire(world, &vanilla_blocks::DROPPER);

        let chest = world
            .get_block_entity(POS.east())
            .and_then(ContainerRef::from_block_entity)
            .expect("chest container");
        assert_eq!(count_in(&dropper), 1);
        assert_eq!(count_in(&chest), 1);
        assert!(dropped_items(world, POS.east().get_center()).is_empty());
    }

    #[test]
    fn dropper_without_a_container_drops_the_item() {
        let fixture = fixture("dropper_drop", &vanilla_blocks::DROPPER, Direction::East);
        let world = &fixture.world;
        let dropper = container(world);
        {
            let mut guard = ContainerLockGuard::lock_all(&[&dropper]).expect("lock");
            guard.set_item(
                dropper.container_id(),
                0,
                ItemStack::new(&vanilla_items::STONE),
            );
        }

        fire(world, &vanilla_blocks::DROPPER);

        assert_eq!(count_in(&dropper), 0);
        assert_eq!(dropped_items(world, POS.east().get_center()).len(), 1);
    }

    #[test]
    fn using_a_dropper_opens_its_menu_and_awards_inspect_dropper() {
        let fixture = fixture("dropper_open", &vanilla_blocks::DROPPER, Direction::North);
        let world = &fixture.world;
        let player = TestPlayerBuilder::new(Arc::clone(world), "Inspector", 1).build();
        player.set_client_loaded(true);

        use_block(world, POS, &player);

        assert!(player.has_container_open());
        let inspected = vanilla_stat_types::CUSTOM.get(&vanilla_custom_stats::INSPECT_DROPPER);
        assert!(
            player
                .stats()
                .into_iter()
                .any(|(stat, count)| stat == inspected && count == 1)
        );
    }
}
