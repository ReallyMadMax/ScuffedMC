//! Lectern block behavior.

use std::sync::{Arc, Weak};

use steel_macros::block_behavior;
use steel_protocol::packets::game::SoundSource;
use steel_registry::{
    blocks::{
        BlockRef,
        block_state_ext::BlockStateExt as _,
        properties::{BlockStateProperties, BoolProperty, EnumProperty},
    },
    item_stack::ItemStack,
    level_events, sound_events, vanilla_block_entity_types, vanilla_custom_stats,
    vanilla_game_events,
    vanilla_item_tags::ItemTag,
};
use steel_utils::{
    BlockPos, BlockStateId, Direction, Downcast as _, translations,
    types::{InteractionHand, UpdateFlags},
};
use text_components::TextComponent;

use crate::{
    behavior::{
        BlockBehavior, BlockHitResult, BlockPlaceContext, InteractionResult, InventoryAccess,
        block::BlockEntityCreation,
        blocks::{MAX_REDSTONE_SIGNAL, MIN_REDSTONE_SIGNAL},
    },
    block_entity::{BLOCK_ENTITIES, SharedBlockEntity, entities::LecternBlockEntity},
    entity::{Entity, ai::path::PathComputationType},
    inventory::menu::kinds::lectern,
    player::Player,
    world::{LevelReader, SignalQueryContext, World, game_event::GameEventContext},
};

const FACING: &EnumProperty<Direction> = &BlockStateProperties::HORIZONTAL_FACING;
const POWERED: &BoolProperty = &BlockStateProperties::POWERED;
const HAS_BOOK: &BoolProperty = &BlockStateProperties::HAS_BOOK;
/// Vanilla `PAGE_CHANGE_IMPULSE_TICKS`.
const PAGE_CHANGE_IMPULSE_TICKS: i32 = 2;
const BOOK_PUT_VOLUME: f32 = 1.0;
const BOOK_PUT_PITCH: f32 = 1.0;

/// Vanilla `LecternBlock`: holds a book, opens it for reading, and pulses redstone on page turns.
#[block_behavior]
pub struct LecternBlock {
    block: BlockRef,
}

impl LecternBlock {
    /// Creates lectern behavior.
    #[must_use]
    pub const fn new(block: BlockRef) -> Self {
        Self { block }
    }

    /// Vanilla `placeBook`, given the already consumed single book.
    pub fn place_book(
        source: Option<&dyn Entity>,
        world: &Arc<World>,
        pos: BlockPos,
        state: BlockStateId,
        book: ItemStack,
    ) {
        let Some(entity) = world.get_block_entity(pos) else {
            return;
        };
        let Some(lectern) = entity.downcast_ref::<LecternBlockEntity>() else {
            return;
        };
        lectern.set_book(book);
        Self::reset_book_state(source, world, pos, state, true);
        world.play_sound(
            &sound_events::ITEM_BOOK_PUT,
            SoundSource::Blocks,
            pos,
            BOOK_PUT_VOLUME,
            BOOK_PUT_PITCH,
            None,
        );
    }

    /// Vanilla `resetBookState`.
    pub fn reset_book_state(
        source: Option<&dyn Entity>,
        world: &Arc<World>,
        pos: BlockPos,
        state: BlockStateId,
        has_book: bool,
    ) {
        let new_state = state
            .set_value(POWERED, false)
            .set_value(HAS_BOOK, has_book);
        world.set_block(pos, new_state, UpdateFlags::UPDATE_ALL);
        world.game_event(
            &vanilla_game_events::BLOCK_CHANGE,
            pos,
            &GameEventContext::new(source, Some(new_state)),
        );
        Self::update_below(world, pos, state);
    }

    /// Vanilla `signalPageChange`.
    pub fn signal_page_change(world: &Arc<World>, pos: BlockPos, state: BlockStateId) {
        Self::change_powered(world, pos, state, true);
        world.schedule_block_tick_default(pos, state.get_block(), PAGE_CHANGE_IMPULSE_TICKS);
        world.level_event(level_events::SOUND_PAGE_TURN, pos, 0, None);
    }

    fn change_powered(world: &Arc<World>, pos: BlockPos, state: BlockStateId, powered: bool) {
        world.set_block(
            pos,
            state.set_value(POWERED, powered),
            UpdateFlags::UPDATE_ALL,
        );
        Self::update_below(world, pos, state);
    }

    /// Vanilla `updateBelow`. Steel does not model the experimental-redstone orientation.
    fn update_below(world: &Arc<World>, pos: BlockPos, state: BlockStateId) {
        world.update_neighbors_at(pos.below(), state.get_block());
    }

    fn lectern_at(world: &World, pos: BlockPos) -> Option<SharedBlockEntity> {
        world
            .get_block_entity(pos)
            .filter(|entity| entity.downcast_ref::<LecternBlockEntity>().is_some())
    }
}

impl BlockBehavior for LecternBlock {
    fn get_state_for_placement(&self, context: &BlockPlaceContext<'_>) -> Option<BlockStateId> {
        // TODO: Start with `has_book` when a player who `can_use_game_master_blocks` places an
        // item whose `block_entity_data` holds a `Book`, once block items apply op-only
        // `block_entity_data` (vanilla `BlockItem.updateCustomBlockEntityTag`) so the book
        // actually reaches the block entity.
        Some(
            self.block
                .default_state()
                .set_value(FACING, context.horizontal_direction().opposite())
                .set_value(HAS_BOOK, false),
        )
    }

    fn new_block_entity(
        &self,
        level: Weak<World>,
        pos: BlockPos,
        state: BlockStateId,
    ) -> BlockEntityCreation {
        BlockEntityCreation::from_registered_factory(BLOCK_ENTITIES.create(
            &vanilla_block_entity_types::LECTERN,
            level,
            pos,
            state,
        ))
    }

    fn tick(&self, state: BlockStateId, world: &Arc<World>, pos: BlockPos) {
        Self::change_powered(world, pos, state, false);
    }

    fn affect_neighbors_after_removal(
        &self,
        state: BlockStateId,
        world: &Arc<World>,
        pos: BlockPos,
        _moved: bool,
    ) {
        if state.get_value(POWERED) {
            Self::update_below(world, pos, state);
        }
    }

    fn is_signal_source(&self, _state: BlockStateId, _context: SignalQueryContext) -> bool {
        true
    }

    fn get_own_signal(
        &self,
        state: BlockStateId,
        _world: &dyn LevelReader,
        _pos: BlockPos,
        _context: SignalQueryContext,
    ) -> i32 {
        if state.get_value(POWERED) {
            MAX_REDSTONE_SIGNAL
        } else {
            MIN_REDSTONE_SIGNAL
        }
    }

    fn get_direct_signal(
        &self,
        state: BlockStateId,
        _world: &dyn LevelReader,
        _pos: BlockPos,
        direction: Direction,
        _context: SignalQueryContext,
    ) -> i32 {
        if direction == Direction::Up && state.get_value(POWERED) {
            MAX_REDSTONE_SIGNAL
        } else {
            MIN_REDSTONE_SIGNAL
        }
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
        if !state.get_value(HAS_BOOK) {
            return MIN_REDSTONE_SIGNAL;
        }
        Self::lectern_at(world, pos)
            .and_then(|entity| {
                entity
                    .downcast_ref::<LecternBlockEntity>()
                    .map(LecternBlockEntity::redstone_signal)
            })
            .unwrap_or(MIN_REDSTONE_SIGNAL)
    }

    fn use_item_on(
        &self,
        state: BlockStateId,
        world: &Arc<World>,
        pos: BlockPos,
        player: &Player,
        hand: InteractionHand,
        _hit_result: &BlockHitResult,
        inv: &mut InventoryAccess,
    ) -> InteractionResult {
        if state.get_value(HAS_BOOK) {
            return InteractionResult::TryEmptyHandInteraction;
        }
        let infinite = player.has_infinite_materials();
        let held = inv.with_item(|stack| {
            if stack.item().has_tag(&ItemTag::LECTERN_BOOKS) {
                // Vanilla `consumeAndReturn(1, player)`.
                Ok(if infinite {
                    stack.copy_with_count(1)
                } else {
                    stack.split(1)
                })
            } else {
                Err(stack.is_empty())
            }
        });
        match held {
            Ok(book) => {
                Self::place_book(Some(player as &dyn Entity), world, pos, state, book);
                InteractionResult::Success
            }
            Err(true) if hand == InteractionHand::MainHand => InteractionResult::Pass,
            Err(_) => InteractionResult::TryEmptyHandInteraction,
        }
    }

    fn use_without_item(
        &self,
        state: BlockStateId,
        world: &Arc<World>,
        pos: BlockPos,
        player: &Player,
        _hit_result: &BlockHitResult,
        _inv: &mut InventoryAccess,
    ) -> InteractionResult {
        if !state.get_value(HAS_BOOK) {
            return InteractionResult::Consume;
        }
        if let Some(entity) = Self::lectern_at(world, pos)
            && let Some(book) = entity
                .downcast_ref::<LecternBlockEntity>()
                .map(LecternBlockEntity::book_container)
        {
            player.open_menu(
                TextComponent::translated(translations::CONTAINER_LECTERN.msg()),
                move |context| lectern(context.container_id, entity, book),
            );
            player.award_custom_stat(&vanilla_custom_stats::INTERACT_WITH_LECTERN);
        }
        InteractionResult::Success
    }

    fn is_pathfindable(&self, _state: BlockStateId, _kind: PathComputationType) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use steel_registry::{
        data_components::{
            components::{Filterable, WritableBookContent},
            vanilla_components::WRITABLE_BOOK_CONTENT,
        },
        init_vanilla_registry,
        stat::vanilla_stat_types,
        vanilla_blocks, vanilla_items,
    };
    use steel_utils::{ChunkPos, types::GameType};

    use super::*;
    use crate::{
        behavior::{BLOCK_BEHAVIORS, init_behaviors},
        block_entity::{BlockEntity as _, init_block_entities},
        inventory::container::Container as _,
        inventory::menu::Menu,
        test_support::{
            TestPlayerBuilder, TestWorld, fresh_test_world, insert_ready_full_chunk, use_block,
        },
    };

    const POS: BlockPos = BlockPos::new(5, 64, 5);
    const NEXT_PAGE: i32 = 2;
    const TAKE_BOOK: i32 = 3;

    fn fixture(name: &'static str) -> (TestWorld, Arc<Player>) {
        init_vanilla_registry();
        init_behaviors();
        init_block_entities();
        let fixture = fresh_test_world(name);
        insert_ready_full_chunk(&fixture.world, ChunkPos::from_block_pos(POS));
        assert!(fixture.world.set_block(
            POS,
            vanilla_blocks::LECTERN.default_state(),
            UpdateFlags::UPDATE_NONE
        ));
        let player = TestPlayerBuilder::new(Arc::clone(&fixture.world), "Reader", 1).build();
        player.set_client_loaded(true);
        player.restore_game_modes(GameType::Survival, None);
        (fixture, player)
    }

    fn book(pages: usize) -> ItemStack {
        let mut book = ItemStack::new(&vanilla_items::WRITABLE_BOOK);
        let pages = (0..pages)
            .map(|page| Filterable::pass_through(format!("page {page}")))
            .collect();
        book.set(
            WRITABLE_BOOK_CONTENT,
            WritableBookContent::new(pages).expect("valid pages"),
        );
        book
    }

    fn use_with(world: &Arc<World>, player: &Player, stack: ItemStack) -> InteractionResult {
        player.inventory.lock().set_item(0, stack);
        let mut inv =
            InventoryAccess::new(Arc::clone(&player.inventory), InteractionHand::MainHand);
        let hit = BlockHitResult {
            location: POS.get_center(),
            direction: Direction::Up,
            block_pos: POS,
            miss: false,
            inside: false,
            world_border_hit: false,
        };
        BLOCK_BEHAVIORS
            .get_behavior(&vanilla_blocks::LECTERN)
            .use_item_on(
                world.get_block_state(POS),
                world,
                POS,
                player,
                InteractionHand::MainHand,
                &hit,
                &mut inv,
            )
    }

    fn lectern_entity(world: &World) -> SharedBlockEntity {
        world.get_block_entity(POS).expect("lectern block entity")
    }

    fn menu(world: &World) -> Menu {
        let entity = lectern_entity(world);
        let book = entity
            .downcast_ref::<LecternBlockEntity>()
            .expect("lectern")
            .book_container();
        lectern(1, entity, book)
    }

    fn page(world: &World) -> i32 {
        lectern_entity(world)
            .downcast_ref::<LecternBlockEntity>()
            .expect("lectern")
            .page()
    }

    fn analog(world: &World) -> i32 {
        BLOCK_BEHAVIORS
            .get_behavior(&vanilla_blocks::LECTERN)
            .get_analog_output_signal(world.get_block_state(POS), world, POS, Direction::North)
    }

    #[test]
    fn using_a_book_places_one_and_sets_has_book() {
        let (fixture, player) = fixture("lectern_place_book");
        let world = &fixture.world;

        let result = use_with(world, &player, book(3).copy_with_count(2));

        assert_eq!(result, InteractionResult::Success);
        assert!(world.get_block_state(POS).get_value(HAS_BOOK));
        assert_eq!(player.inventory.lock().get_item(0).count(), 1);
        assert_eq!(analog(world), 1);
        assert_eq!(
            use_with(world, &player, book(1)),
            InteractionResult::TryEmptyHandInteraction
        );
    }

    #[test]
    fn non_books_and_empty_hands_do_not_place() {
        let (fixture, player) = fixture("lectern_non_book");
        let world = &fixture.world;

        assert_eq!(
            use_with(world, &player, ItemStack::new(&vanilla_items::STONE)),
            InteractionResult::TryEmptyHandInteraction
        );
        assert_eq!(
            use_with(world, &player, ItemStack::empty()),
            InteractionResult::Pass
        );
        assert!(!world.get_block_state(POS).get_value(HAS_BOOK));
    }

    #[test]
    fn opening_requires_a_book_and_awards_the_interaction_stat() {
        let (fixture, player) = fixture("lectern_open");
        let world = &fixture.world;
        use_block(world, POS, &player);
        assert!(!player.has_container_open());

        use_with(world, &player, book(2));
        player.inventory.lock().set_item(0, ItemStack::empty());
        use_block(world, POS, &player);

        assert!(player.has_container_open());
        let interacted =
            vanilla_stat_types::CUSTOM.get(&vanilla_custom_stats::INTERACT_WITH_LECTERN);
        assert!(
            player
                .stats()
                .into_iter()
                .any(|(stat, count)| stat == interacted && count == 1)
        );
    }

    #[test]
    fn page_turns_pulse_power_and_update_the_comparator_signal() {
        let (fixture, player) = fixture("lectern_pages");
        let world = &fixture.world;
        use_with(world, &player, book(3));
        let mut menu = menu(world);

        assert!(menu.click_menu_button(NEXT_PAGE, &player));
        assert_eq!(page(world), 1);
        assert!(world.get_block_state(POS).get_value(POWERED));
        assert_eq!(analog(world), 8);

        BLOCK_BEHAVIORS.get_behavior(&vanilla_blocks::LECTERN).tick(
            world.get_block_state(POS),
            world,
            POS,
        );
        assert!(!world.get_block_state(POS).get_value(POWERED));

        assert!(menu.click_menu_button(BUTTON_JUMP_TO_LAST, &player));
        assert_eq!(page(world), 2);
        assert_eq!(analog(world), 15);
    }

    /// Jumps far past the last page; vanilla clamps to the final page.
    const BUTTON_JUMP_TO_LAST: i32 = 150;

    #[test]
    fn taking_the_book_returns_it_and_clears_the_lectern() {
        let (fixture, player) = fixture("lectern_take");
        let world = &fixture.world;
        use_with(world, &player, book(3));
        player.inventory.lock().set_item(0, ItemStack::empty());
        let mut menu = menu(world);
        assert!(menu.click_menu_button(NEXT_PAGE, &player));

        assert!(menu.click_menu_button(TAKE_BOOK, &player));

        assert!(
            player
                .inventory
                .lock()
                .get_item(0)
                .is(&vanilla_items::WRITABLE_BOOK)
        );
        let state = world.get_block_state(POS);
        assert!(!state.get_value(HAS_BOOK));
        assert!(!state.get_value(POWERED));
        assert_eq!(page(world), 0);
        assert_eq!(analog(world), 0);
    }

    #[test]
    fn players_who_may_not_build_cannot_take_the_book() {
        let (fixture, player) = fixture("lectern_take_denied");
        let world = &fixture.world;
        use_with(world, &player, book(1));
        player.abilities.lock().may_build = false;

        assert!(!menu(world).click_menu_button(TAKE_BOOK, &player));
        assert!(world.get_block_state(POS).get_value(HAS_BOOK));
    }

    #[test]
    fn saved_book_and_page_reload() {
        let (fixture, player) = fixture("lectern_persist");
        let world = &fixture.world;
        use_with(world, &player, book(3));
        assert!(menu(world).click_menu_button(NEXT_PAGE, &player));
        let saved = lectern_entity(world).save_custom_only();

        let reloaded =
            LecternBlockEntity::new(Arc::downgrade(world), POS, world.get_block_state(POS));
        reloaded
            .load_with_owned_components(&saved)
            .expect("lectern reloads");

        assert_eq!(reloaded.page(), 1);
        assert!(reloaded.has_book());
    }
}
