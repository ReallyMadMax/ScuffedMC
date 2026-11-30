//! Decorated pot block behavior.

use std::sync::{Arc, Weak};

use glam::DVec3;
use steel_macros::block_behavior;
use steel_protocol::packets::game::SoundSource;
use steel_registry::blocks::BlockRef;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::{BlockStateProperties, BoolProperty, EnumProperty};
use steel_registry::item_stack::ItemStack;
use steel_registry::particle_type::ParticleData;
use steel_registry::stat::vanilla_stat_types;
use steel_registry::vanilla_enchantment_tags::EnchantmentTag;
use steel_registry::vanilla_item_tags::ItemTag;
use steel_registry::{
    REGISTRY, RegistryExt as _, TaggedRegistryExt as _, sound_events, vanilla_block_entity_types,
    vanilla_game_events, vanilla_particle_types,
};
use steel_utils::{
    BlockPos, BlockStateId, Direction, Downcast as _, Identifier, types::InteractionHand,
    types::UpdateFlags,
};

use crate::behavior::block::{
    BlockBehavior, BlockEntityCreation, schedule_water_tick_if_waterlogged,
};
use crate::behavior::{BlockHitResult, BlockPlaceContext, InteractionResult, InventoryAccess};
use crate::block_entity::entities::{DecoratedPotBlockEntity, WobbleStyle};
use crate::block_entity::{BLOCK_ENTITIES, BlockEntity, SharedBlockEntity};
use crate::entity::ai::path::PathComputationType;
use crate::entity::{Entity, Projectile};
use crate::inventory::container::calculate_redstone_signal_from_containers;
use crate::inventory::lock::{ContainerLockGuard, ContainerRef};
use crate::player::Player;
use crate::world::{ClipHitResult, ScheduledTickAccess, World, game_event::GameEventContext};

const FACING: &EnumProperty<Direction> = &BlockStateProperties::HORIZONTAL_FACING;
const CRACKED: &BoolProperty = &BlockStateProperties::CRACKED;
const WATERLOGGED: &BoolProperty = &BlockStateProperties::WATERLOGGED;
/// Vanilla `SHERDS_DYNAMIC_DROP_ID`.
const SHERDS_DYNAMIC_DROP: Identifier = Identifier::vanilla_static("sherds");
const INSERT_VOLUME: f32 = 1.0;
/// Vanilla's insert pitch is `0.7 + 0.5 * fullness`.
const INSERT_BASE_PITCH: f32 = 0.7;
const INSERT_PITCH_RANGE: f32 = 0.5;
const INSERT_FAIL_VOLUME: f32 = 1.0;
const INSERT_FAIL_PITCH: f32 = 1.0;
/// Vanilla sends seven dust plume particles from just above the pot.
const DUST_PLUME_COUNT: i32 = 7;
const DUST_PLUME_HEIGHT: f64 = 1.2;

/// Vanilla `DecoratedPotBlock`.
// TODO: Use `SoundType.DECORATED_POT_CRACKED` for cracked pots (vanilla `getSoundType`)
// once block sound types can depend on state.
#[block_behavior]
pub struct DecoratedPotBlock {
    block: BlockRef,
}

impl DecoratedPotBlock {
    /// Creates decorated pot behavior.
    #[must_use]
    pub const fn new(block: BlockRef) -> Self {
        Self { block }
    }

    fn pot_at(world: &World, pos: BlockPos) -> Option<SharedBlockEntity> {
        world
            .get_block_entity(pos)
            .filter(|entity| entity.downcast_ref::<DecoratedPotBlockEntity>().is_some())
    }

    /// Vanilla `EnchantmentHelper.hasTag(stack, PREVENTS_DECORATED_POT_SHATTERING)`.
    fn prevents_shattering(tool: &ItemStack) -> bool {
        tool.get_enchantments().is_some_and(|enchantments| {
            enchantments.iter().any(|(key, _)| {
                REGISTRY
                    .enchantments
                    .by_key(key)
                    .is_some_and(|enchantment| {
                        REGISTRY.enchantments.is_in_tag(
                            enchantment,
                            &EnchantmentTag::PREVENTS_DECORATED_POT_SHATTERING,
                        )
                    })
            })
        })
    }

    fn play_insert_sound(world: &World, pos: BlockPos, fullness: f32) {
        world.play_sound(
            &sound_events::BLOCK_DECORATED_POT_INSERT,
            SoundSource::Blocks,
            pos,
            INSERT_VOLUME,
            INSERT_BASE_PITCH + INSERT_PITCH_RANGE * fullness,
            None,
        );
    }
}

impl BlockBehavior for DecoratedPotBlock {
    fn get_state_for_placement(&self, context: &BlockPlaceContext<'_>) -> Option<BlockStateId> {
        Some(
            self.block
                .default_state()
                .set_value(FACING, context.horizontal_direction())
                .set_value(WATERLOGGED, context.is_water_source())
                .set_value(CRACKED, false),
        )
    }

    fn update_shape(
        &self,
        state: BlockStateId,
        world: &dyn ScheduledTickAccess,
        pos: BlockPos,
        _direction: Direction,
        _neighbor_pos: BlockPos,
        _neighbor: BlockStateId,
    ) -> BlockStateId {
        schedule_water_tick_if_waterlogged(state, world, pos);
        state
    }

    fn new_block_entity(
        &self,
        level: Weak<World>,
        pos: BlockPos,
        state: BlockStateId,
    ) -> BlockEntityCreation {
        BlockEntityCreation::from_registered_factory(BLOCK_ENTITIES.create(
            &vanilla_block_entity_types::DECORATED_POT,
            level,
            pos,
            state,
        ))
    }

    /// Vanilla `useItemOn`: inserts one of the held item when it fits the pot's stack.
    fn use_item_on(
        &self,
        _state: BlockStateId,
        world: &Arc<World>,
        pos: BlockPos,
        player: &Player,
        _hand: InteractionHand,
        _hit_result: &BlockHitResult,
        inv: &mut InventoryAccess,
    ) -> InteractionResult {
        let Some(entity) = Self::pot_at(world, pos) else {
            return InteractionResult::Pass;
        };
        let Some(pot) = entity.downcast_ref::<DecoratedPotBlockEntity>() else {
            return InteractionResult::Pass;
        };
        let pot_item = match pot.the_item() {
            Ok(item) => item,
            Err(error) => {
                log::error!("Could not unpack decorated pot loot at {pos:?}: {error}");
                return InteractionResult::Pass;
            }
        };
        let infinite = player.has_infinite_materials();
        let inserted = inv.with_item(|held| {
            let fits = !held.is_empty()
                && (pot_item.is_empty()
                    || ItemStack::is_same_item_same_components(&pot_item, held)
                        && pot_item.count() < pot_item.max_stack_size());
            fits.then(|| {
                let item = held.item();
                // Vanilla `consumeAndReturn(1, player)`.
                let one = if infinite {
                    held.copy_with_count(1)
                } else {
                    held.split(1)
                };
                (item, one)
            })
        });
        let Some((used_item, one)) = inserted else {
            return InteractionResult::TryEmptyHandInteraction;
        };
        pot.wobble(WobbleStyle::Positive);
        player.award_stat(&vanilla_stat_types::ITEM_USED, used_item);
        let stored = if pot_item.is_empty() {
            one
        } else {
            let mut grown = pot_item;
            grown.grow(1);
            grown
        };
        let fullness = stored.count() as f32 / stored.max_stack_size() as f32;
        if let Err(error) = pot.set_the_item(stored) {
            log::error!("Could not store decorated pot item at {pos:?}: {error}");
        }
        Self::play_insert_sound(world, pos, fullness);
        world.send_particles(
            ParticleData::simple(&vanilla_particle_types::DUST_PLUME),
            pos.get_center()
                .with_y(f64::from(pos.y()) + DUST_PLUME_HEIGHT),
            DUST_PLUME_COUNT,
            DVec3::ZERO,
            0.0,
        );
        world.game_event(
            &vanilla_game_events::BLOCK_CHANGE,
            pos,
            &GameEventContext::new(Some(player as &dyn Entity), None),
        );
        InteractionResult::Success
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
        let Some(entity) = Self::pot_at(world, pos) else {
            return InteractionResult::Pass;
        };
        let Some(pot) = entity.downcast_ref::<DecoratedPotBlockEntity>() else {
            return InteractionResult::Pass;
        };
        world.play_sound(
            &sound_events::BLOCK_DECORATED_POT_INSERT_FAIL,
            SoundSource::Blocks,
            pos,
            INSERT_FAIL_VOLUME,
            INSERT_FAIL_PITCH,
            None,
        );
        pot.wobble(WobbleStyle::Negative);
        world.game_event(
            &vanilla_game_events::BLOCK_CHANGE,
            pos,
            &GameEventContext::new(Some(player as &dyn Entity), None),
        );
        InteractionResult::Success
    }

    /// Vanilla `playerWillDestroy`: pot-breaking tools without Silk Touch crack the pot.
    fn player_will_destroy(
        &self,
        state: BlockStateId,
        world: &Arc<World>,
        pos: BlockPos,
        player: &Player,
    ) -> BlockStateId {
        let tool = player.inventory.lock().get_selected_item().clone();
        if tool.item().has_tag(&ItemTag::BREAKS_DECORATED_POTS) && !Self::prevents_shattering(&tool)
        {
            let cracked = state.set_value(CRACKED, true);
            world.set_block(pos, cracked, UpdateFlags::UPDATE_NONE);
            return cracked;
        }
        state
    }

    /// Vanilla `getDrops`' `sherds` dynamic drop: left, back, front, then right.
    fn add_dynamic_drops(
        &self,
        _state: BlockStateId,
        block_entity: Option<&dyn BlockEntity>,
        name: &Identifier,
        output: &mut dyn FnMut(ItemStack),
    ) {
        if *name != SHERDS_DYNAMIC_DROP {
            return;
        }
        let Some(pot) =
            block_entity.and_then(|entity| entity.downcast_ref::<DecoratedPotBlockEntity>())
        else {
            return;
        };
        let decorations = pot.decorations();
        for sherd in [
            decorations.left(),
            decorations.back(),
            decorations.front(),
            decorations.right(),
        ]
        .into_iter()
        .flatten()
        {
            output(sherd.create());
        }
    }

    /// Vanilla `onProjectileHit`: a projectile that may interact and break shatters the pot.
    fn on_projectile_hit(
        &self,
        state: BlockStateId,
        world: &Arc<World>,
        hit: &ClipHitResult,
        projectile: &dyn Projectile,
    ) {
        let pos = hit.block_pos;
        if projectile.projectile_may_interact(world, pos) && projectile.may_break(world, pos) {
            world.set_block(
                pos,
                state.set_value(CRACKED, true),
                UpdateFlags::UPDATE_NONE,
            );
            world.destroy_block_by_entity(pos, true, projectile.as_entity_event_source());
        }
    }

    /// Vanilla `getCloneItemStack`: a pot carrying this pot's sherds.
    fn get_clone_item_stack(
        &self,
        block: BlockRef,
        _state: BlockStateId,
        block_entity: Option<SharedBlockEntity>,
        _include_data: bool,
    ) -> Option<ItemStack> {
        let decorations = block_entity
            .as_deref()
            .and_then(|entity| entity.downcast_ref::<DecoratedPotBlockEntity>())
            .map(DecoratedPotBlockEntity::decorations);
        Some(decorations.map_or_else(
            || ItemStack::new(REGISTRY.items.by_block(block)),
            DecoratedPotBlockEntity::decorated_pot_instance,
        ))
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

    fn is_pathfindable(&self, _state: BlockStateId, _kind: PathComputationType) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use steel_registry::data_components::components::PotDecorations;
    use steel_registry::data_components::vanilla_components::POT_DECORATIONS;
    use steel_registry::{
        ItemStackTemplate, init_vanilla_registry, vanilla_blocks, vanilla_entities, vanilla_items,
    };
    use steel_utils::{ChunkPos, WorldAabb};

    use super::*;
    use crate::behavior::{BLOCK_BEHAVIORS, init_behaviors};
    use crate::block_entity::init_block_entities;
    use crate::entity::entities::ItemEntity;
    use crate::inventory::container::Container as _;
    use crate::test_support::{
        TestPlayerBuilder, TestWorld, fresh_test_world, insert_ready_full_chunk,
    };

    const POS: BlockPos = BlockPos::new(5, 64, 5);
    const SEARCH_SIZE: f64 = 3.0;

    fn fixture(name: &'static str) -> TestWorld {
        init_vanilla_registry();
        init_behaviors();
        init_block_entities();
        let fixture = fresh_test_world(name);
        insert_ready_full_chunk(&fixture.world, ChunkPos::from_block_pos(POS));
        assert!(fixture.world.set_block(
            POS,
            vanilla_blocks::DECORATED_POT.default_state(),
            UpdateFlags::UPDATE_NONE
        ));
        fixture
    }

    fn pot(world: &World) -> SharedBlockEntity {
        world.get_block_entity(POS).expect("pot entity")
    }

    fn sherd_decorations() -> PotDecorations {
        PotDecorations::new(
            Some(ItemStackTemplate::new(&vanilla_items::ANGLER_POTTERY_SHERD)),
            None,
            Some(ItemStackTemplate::new(&vanilla_items::ARCHER_POTTERY_SHERD)),
            None,
        )
    }

    fn decorate(world: &World) {
        let mut item = ItemStack::new(&vanilla_items::DECORATED_POT);
        item.set(POT_DECORATIONS, sherd_decorations());
        pot(world).apply_components_from_item_stack(&item);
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
            .get_behavior(&vanilla_blocks::DECORATED_POT)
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

    fn dropped(world: &World) -> Vec<ItemStack> {
        world
            .get_entities_in_aabb_matching(
                &WorldAabb::of_size(POS.get_center(), SEARCH_SIZE, SEARCH_SIZE, SEARCH_SIZE),
                |entity| entity.entity_type() == &vanilla_entities::ITEM,
            )
            .iter()
            .filter_map(|entity| {
                entity
                    .downcast_ref::<ItemEntity>()
                    .map(ItemEntity::get_item)
            })
            .collect()
    }

    #[test]
    fn matching_items_stack_into_the_pot_one_at_a_time() {
        let fixture = fixture("pot_insert");
        let world = &fixture.world;
        let player = TestPlayerBuilder::new(Arc::clone(world), "Potter", 1).build();

        assert_eq!(
            use_with(
                world,
                &player,
                ItemStack::with_count(&vanilla_items::STONE, 2)
            ),
            InteractionResult::Success
        );
        assert_eq!(
            use_with(world, &player, ItemStack::new(&vanilla_items::STONE)),
            InteractionResult::Success
        );
        assert_eq!(
            use_with(world, &player, ItemStack::new(&vanilla_items::DIRT)),
            InteractionResult::TryEmptyHandInteraction
        );

        let stored = pot(world)
            .downcast_ref::<DecoratedPotBlockEntity>()
            .expect("pot")
            .the_item()
            .expect("no loot");
        assert!(stored.is(&vanilla_items::STONE));
        assert_eq!(stored.count(), 2);
    }

    #[test]
    fn cracked_pots_drop_their_sherds() {
        let fixture = fixture("pot_cracked_drops");
        let world = &fixture.world;
        decorate(world);
        let cracked = world.get_block_state(POS).set_value(CRACKED, true);
        assert!(world.set_block(POS, cracked, UpdateFlags::UPDATE_NONE));

        world.drop_resources(cracked, POS);

        let drops = dropped(world);
        assert!(
            drops
                .iter()
                .any(|stack| stack.is(&vanilla_items::ANGLER_POTTERY_SHERD))
        );
        assert!(
            drops
                .iter()
                .any(|stack| stack.is(&vanilla_items::ARCHER_POTTERY_SHERD))
        );
        assert!(
            !drops
                .iter()
                .any(|stack| stack.is(&vanilla_items::DECORATED_POT))
        );
    }

    #[test]
    fn intact_pots_drop_themselves_with_their_decorations() {
        let fixture = fixture("pot_intact_drops");
        let world = &fixture.world;
        decorate(world);

        world.drop_resources(world.get_block_state(POS), POS);

        let drops = dropped(world);
        let pot_drop = drops
            .iter()
            .find(|stack| stack.is(&vanilla_items::DECORATED_POT))
            .expect("pot item drops");
        assert_eq!(pot_drop.get(POT_DECORATIONS), Some(&sherd_decorations()));
    }

    #[test]
    fn sherds_and_item_survive_a_save_round_trip() {
        let fixture = fixture("pot_persist");
        let world = &fixture.world;
        decorate(world);
        let player = TestPlayerBuilder::new(Arc::clone(world), "Saver", 1).build();
        use_with(world, &player, ItemStack::new(&vanilla_items::STONE));
        let saved = pot(world).save_custom_only();

        let reloaded =
            DecoratedPotBlockEntity::new(Arc::downgrade(world), POS, world.get_block_state(POS));
        reloaded
            .load_with_owned_components(&saved)
            .expect("pot reloads");

        assert_eq!(reloaded.decorations(), sherd_decorations());
        assert!(
            reloaded
                .the_item()
                .expect("no loot")
                .is(&vanilla_items::STONE)
        );
    }
}
