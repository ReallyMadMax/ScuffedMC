//! Vanilla `BeehiveBlock`: beehives and bee nests, harvested for honey and defended by
//! their bees.
//!
//! VANILLA CLIENT-LOCAL: the dripping honey particles of `animateTick` only matter to the
//! client.

use std::sync::{Arc, Weak};

use glam::DVec3;
use rand::seq::IndexedRandom as _;
use steel_macros::block_behavior;
use steel_protocol::packets::game::SoundSource;
use steel_registry::block_entity_type::BlockEntityTypeRef;
use steel_registry::blocks::BlockRef;
use steel_registry::blocks::block_state_ext::BlockStateExt;
use steel_registry::blocks::properties::{
    BlockStateProperties, Direction, EnumProperty, IntProperty,
};
use steel_registry::data_components::components::BlockItemStateProperties;
use steel_registry::data_components::vanilla_components::BLOCK_STATE;
use steel_registry::item_stack::ItemStack;
use steel_registry::items::item::BlockHitResult;
use steel_registry::stat::vanilla_stat_types;
use steel_registry::vanilla_enchantment_tags::EnchantmentTag;
use steel_registry::vanilla_game_rules::BLOCK_DROPS;
use steel_registry::{
    REGISTRY, sound_events, vanilla_block_entity_types, vanilla_blocks, vanilla_entities,
    vanilla_game_events, vanilla_items,
};
use steel_utils::types::{InteractionHand, UpdateFlags};
use steel_utils::{BlockPos, BlockStateId, Downcast, WorldAabb};

use crate::behavior::block::{
    BlockBehavior, BlockEntityCreation, drop_from_block_interact_loot_table,
};
use crate::behavior::blocks::CampfireBlock;
use crate::behavior::context::BlockPlaceContext;
use crate::behavior::{BlockLootContext, InteractionResult, InventoryAccess};
use crate::block_entity::entities::{BeeReleaseStatus, BeehiveBlockEntity};
use crate::block_entity::{BLOCK_ENTITIES, BlockEntity as _, BlockEntityTicker, SharedBlockEntity};
use crate::enchantment_helper;
use crate::entity::entities::BeeEntity;
use crate::entity::{Entity, LivingEntity as _};
use crate::inventory::equipment::EquipmentSlot;
use crate::loot::vanilla_loot_tables;
use crate::player::Player;
use crate::player::player_inventory::Prediction;
use crate::world::explosion::Explosion;
use crate::world::game_event::GameEventContext;
use crate::world::{ScheduledTickAccess, World};

/// Behavior for beehive and bee nest blocks.
#[block_behavior]
pub struct BeehiveBlock {
    block: BlockRef,
}

const HORIZONTAL_FACING: &EnumProperty<Direction> = &BlockStateProperties::HORIZONTAL_FACING;
const LEVEL_HONEY: &IntProperty = &BlockStateProperties::LEVEL_HONEY;
/// Vanilla `MAX_HONEY_LEVELS`.
const MAX_HONEY_LEVELS: u8 = 5;
/// Vanilla `angerNearbyBees`: bees and players this far around the hive's block, on each
/// horizontal and the vertical axis.
const ANGER_HORIZONTAL_RANGE: f64 = 8.0;
const ANGER_VERTICAL_RANGE: f64 = 6.0;
const SOUND_VOLUME: f32 = 1.0;
const SOUND_PITCH: f32 = 1.0;

impl BeehiveBlock {
    /// Creates a new beehive block behavior.
    #[must_use]
    pub const fn new(block: BlockRef) -> Self {
        Self { block }
    }

    /// Vanilla `angerNearbyBees`: calm bees around the hive go for a random player
    /// around it.
    fn anger_nearby_bees(world: &World, pos: BlockPos) {
        let area = WorldAabb::single(pos.0).inflate_xyz(
            ANGER_HORIZONTAL_RANGE,
            ANGER_VERTICAL_RANGE,
            ANGER_HORIZONTAL_RANGE,
        );
        let bees = world.get_entities_in_aabb_matching(&area, Downcast::is::<BeeEntity>);
        if bees.is_empty() {
            return;
        }
        let players = world.get_entities_in_aabb_matching(&area, |entity| {
            entity.entity_type() == &vanilla_entities::PLAYER
        });
        if players.is_empty() {
            return;
        }
        for bee in &bees {
            let Some(bee) = bee.as_mob() else {
                continue;
            };
            if bee.target().is_none()
                && let Some(player) = players.choose(&mut rand::rng())
            {
                let _ = bee.set_target(Some(player));
            }
        }
    }

    /// Vanilla `dropHoneycomb`.
    pub fn drop_honeycomb(
        world: &Arc<World>,
        tool: &ItemStack,
        state: BlockStateId,
        entity: Option<&dyn Entity>,
        pos: BlockPos,
    ) {
        for stack in drop_from_block_interact_loot_table(
            &vanilla_loot_tables::HARVEST_BEEHIVE,
            world,
            pos,
            state,
            Some(tool),
            entity,
        ) {
            world.pop_resource(pos, stack);
        }
    }

    fn hive_contains_bees(world: &World, pos: BlockPos) -> bool {
        BeehiveBlockEntity::with_at(world, pos, |hive| !hive.is_empty()).unwrap_or(false)
    }

    /// Vanilla `releaseBeesAndResetHoneyLevel`.
    pub fn release_bees_and_reset_honey_level(
        world: &Arc<World>,
        state: BlockStateId,
        pos: BlockPos,
        player: Option<&Player>,
        release_status: BeeReleaseStatus,
    ) {
        Self::reset_honey_level(world, state, pos);
        BeehiveBlockEntity::with_at(world, pos, |hive| {
            hive.empty_all_living_from_hive(player, state, release_status);
        });
    }

    /// Vanilla `resetHoneyLevel`.
    pub fn reset_honey_level(world: &Arc<World>, state: BlockStateId, pos: BlockPos) {
        world.set_block(
            pos,
            state.set_value(LEVEL_HONEY, 0),
            UpdateFlags::UPDATE_ALL,
        );
    }

    /// The shears branch of vanilla `useItemOn`.
    fn shear(
        world: &Arc<World>,
        state: BlockStateId,
        pos: BlockPos,
        player: &Player,
        hand: InteractionHand,
        inv: &mut InventoryAccess,
    ) {
        let tool = inv.with_item(|stack| stack.clone());
        Self::drop_honeycomb(world, &tool, state, Some(player), pos);
        world.play_sound_at(
            &sound_events::BLOCK_BEEHIVE_SHEAR,
            SoundSource::Blocks,
            player.position(),
            SOUND_VOLUME,
            SOUND_PITCH,
            None,
        );
        let has_infinite_materials = player.has_infinite_materials();
        let broken = inv.with_item(|stack| {
            let item = stack.item;
            player
                .ancestry_wear(stack, 1, has_infinite_materials)
                .then_some(item)
        });
        if let Some(item) = broken {
            let slot = match hand {
                InteractionHand::MainHand => EquipmentSlot::MainHand,
                InteractionHand::OffHand => EquipmentSlot::OffHand,
            };
            player.on_equipped_item_broken(item, slot);
        }
        world.game_event(
            &vanilla_game_events::SHEAR,
            pos,
            &GameEventContext::new(Some(player), None),
        );
    }

    /// The glass bottle branch of vanilla `useItemOn`, which shrinks the stack even for
    /// creative players.
    fn bottle(
        world: &Arc<World>,
        pos: BlockPos,
        player: &Player,
        hand: InteractionHand,
        inv: &mut InventoryAccess,
    ) {
        let emptied = inv.with_item(|stack| {
            stack.shrink(1);
            stack.is_empty()
        });
        world.play_sound_at(
            &sound_events::ITEM_BOTTLE_FILL,
            SoundSource::Blocks,
            player.position(),
            SOUND_VOLUME,
            SOUND_PITCH,
            Some(player.id()),
        );
        let honey_bottle = ItemStack::new(&vanilla_items::HONEY_BOTTLE);
        if emptied {
            player.inventory.lock().set_item_in_hand(hand, honey_bottle);
        } else {
            player.add_item_or_drop(honey_bottle, Prediction::Predicted);
        }
        world.game_event(
            &vanilla_game_events::FLUID_PICKUP,
            pos,
            &GameEventContext::new(Some(player), None),
        );
    }

    /// The honey level as a `block_state` item component.
    fn honey_level_component(state: BlockStateId) -> BlockItemStateProperties {
        BlockItemStateProperties::empty().with(LEVEL_HONEY.name, state.get_value(LEVEL_HONEY))
    }

    /// Vanilla `getDrops`: these explosion sources drive the bees out of a hive they
    /// blow up.
    fn is_bee_releasing_explosion_source(entity: &dyn Entity) -> bool {
        let entity_type = entity.entity_type();
        entity_type == &vanilla_entities::TNT
            || entity_type == &vanilla_entities::CREEPER
            || entity_type == &vanilla_entities::WITHER_SKULL
            || entity_type == &vanilla_entities::WITHER
            || entity_type == &vanilla_entities::TNT_MINECART
    }
}

impl BlockBehavior for BeehiveBlock {
    fn get_state_for_placement(&self, context: &BlockPlaceContext<'_>) -> Option<BlockStateId> {
        Some(
            self.block
                .default_state()
                .set_value(HORIZONTAL_FACING, context.horizontal_direction().opposite()),
        )
    }

    fn new_block_entity(
        &self,
        level: Weak<World>,
        pos: BlockPos,
        state: BlockStateId,
    ) -> BlockEntityCreation {
        BlockEntityCreation::from_registered_factory(BLOCK_ENTITIES.create(
            &vanilla_block_entity_types::BEEHIVE,
            level,
            pos,
            state,
        ))
    }

    fn get_block_entity_ticker(
        &self,
        _world: &Arc<World>,
        _state: BlockStateId,
        block_entity_type: BlockEntityTypeRef,
    ) -> Option<BlockEntityTicker> {
        BlockEntityTicker::for_matching_entity_tick(
            block_entity_type,
            &vanilla_block_entity_types::BEEHIVE,
        )
    }

    fn has_analog_output_signal(&self, _state: BlockStateId) -> bool {
        true
    }

    fn get_analog_output_signal(
        &self,
        state: BlockStateId,
        _world: &World,
        _pos: BlockPos,
        _direction: Direction,
    ) -> i32 {
        state.get_value(LEVEL_HONEY).into()
    }

    /// Vanilla `useItemOn`: shears or a glass bottle empty a full hive; without smoke
    /// the bees burst out at the player.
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
        if state.get_value(LEVEL_HONEY) < MAX_HONEY_LEVELS {
            return InteractionResult::TryEmptyHandInteraction;
        }
        let item = inv.with_item(|stack| stack.item);
        if inv.with_item(|stack| stack.is(&vanilla_items::SHEARS)) {
            Self::shear(world, state, pos, player, hand, inv);
        } else if inv.with_item(|stack| stack.is(&vanilla_items::GLASS_BOTTLE)) {
            Self::bottle(world, pos, player, hand, inv);
        } else {
            return InteractionResult::TryEmptyHandInteraction;
        }
        player.award_stat(&vanilla_stat_types::ITEM_USED, item);

        if CampfireBlock::is_smokey_pos(world.as_ref(), pos) {
            Self::reset_honey_level(world, state, pos);
        } else {
            if Self::hive_contains_bees(world, pos) {
                Self::anger_nearby_bees(world, pos);
            }
            Self::release_bees_and_reset_honey_level(
                world,
                state,
                pos,
                Some(player),
                BeeReleaseStatus::Emergency,
            );
        }
        InteractionResult::Success
    }

    /// Vanilla `playerDestroy`: unless the tool keeps bees in, they burst out of the
    /// broken hive and every bee around goes for a player.
    fn player_destroy(
        &self,
        world: &Arc<World>,
        player: &Player,
        pos: BlockPos,
        state: BlockStateId,
        block_entity: Option<&SharedBlockEntity>,
        tool: &ItemStack,
    ) {
        let Some(hive) =
            block_entity.and_then(|block_entity| block_entity.downcast_ref::<BeehiveBlockEntity>())
        else {
            return;
        };
        if !enchantment_helper::has_tag(tool, &EnchantmentTag::PREVENTS_BEE_SPAWNS_WHEN_MINING) {
            hive.empty_all_living_from_hive(Some(player), state, BeeReleaseStatus::Emergency);
            // Vanilla `Containers.updateNeighboursAfterDestroy`.
            world.update_neighbor_for_output_signal(pos, state.get_block());
            Self::anger_nearby_bees(world, pos);
        }
        // TODO: Trigger `CriteriaTriggers.BEE_NEST_DESTROYED` with the occupant count once
        // the advancement-criteria foundation exists.
    }

    /// Vanilla `playerWillDestroy`: a creative player breaking a hive with bees or honey
    /// keeps them in a dropped hive item.
    fn player_will_destroy(
        &self,
        state: BlockStateId,
        world: &Arc<World>,
        pos: BlockPos,
        player: &Player,
    ) -> BlockStateId {
        if !player.prevents_block_drops() || !world.get_game_rule(&BLOCK_DROPS) {
            return state;
        }
        let Some(components) = BeehiveBlockEntity::with_at(world, pos, |hive| {
            (!hive.is_empty() || state.get_value(LEVEL_HONEY) > 0)
                .then(|| hive.collect_components())
        })
        .flatten() else {
            return state;
        };
        let mut stack = ItemStack::new(REGISTRY.items.by_block(self.block));
        for (key, data) in components.iter() {
            if !stack.set_raw(key.clone(), data.clone()) {
                log::warn!("beehive item skipped invalid component {key}");
            }
        }
        stack.set(BLOCK_STATE, Self::honey_level_component(state));
        let corner = DVec3::new(f64::from(pos.x()), f64::from(pos.y()), f64::from(pos.z()));
        if let Some(item) = world.spawn_item(corner, stack) {
            item.set_default_pickup_delay();
        }
        state
    }

    /// Vanilla `onExplosionHit`: the blast angers the bees around.
    fn on_explosion_hit(
        &self,
        state: BlockStateId,
        world: &Arc<World>,
        pos: BlockPos,
        explosion: &dyn Explosion,
        on_hit: &mut dyn FnMut(ItemStack, BlockPos),
    ) {
        self.default_on_explosion_hit(state, world, pos, explosion, on_hit);
        Self::anger_nearby_bees(world, pos);
    }

    /// Vanilla `getDrops`: blowing a hive up with TNT, a creeper or a wither drives its
    /// bees out first.
    fn get_drops(
        &self,
        state: BlockStateId,
        context: &BlockLootContext<'_>,
    ) -> Option<Vec<ItemStack>> {
        if context
            .entity()
            .is_some_and(Self::is_bee_releasing_explosion_source)
            && let Some(hive) = context
                .block_entity()
                .and_then(|block_entity| block_entity.downcast_ref::<BeehiveBlockEntity>())
        {
            hive.empty_all_living_from_hive(None, state, BeeReleaseStatus::Emergency);
        }
        None
    }

    /// Vanilla `getCloneItemStack`: picked with data, the hive keeps its honey level.
    fn get_clone_item_stack(
        &self,
        block: BlockRef,
        state: BlockStateId,
        _block_entity: Option<SharedBlockEntity>,
        include_data: bool,
    ) -> Option<ItemStack> {
        let mut stack = ItemStack::new(REGISTRY.items.by_block(block));
        if include_data {
            stack.set(BLOCK_STATE, Self::honey_level_component(state));
        }
        Some(stack)
    }

    /// Vanilla `updateShape`: fire next to the hive drives the bees out.
    fn update_shape(
        &self,
        state: BlockStateId,
        world: &dyn ScheduledTickAccess,
        pos: BlockPos,
        _direction: Direction,
        neighbor_pos: BlockPos,
        _neighbor_state: BlockStateId,
    ) -> BlockStateId {
        if world.get_block_state(neighbor_pos).get_block() == &vanilla_blocks::FIRE
            && let Some(block_entity) = world.get_block_entity(pos)
            && let Some(hive) = block_entity.downcast_ref::<BeehiveBlockEntity>()
        {
            hive.empty_all_living_from_hive(None, state, BeeReleaseStatus::Emergency);
        }
        state
    }
}
