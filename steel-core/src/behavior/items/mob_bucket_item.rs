//! Vanilla `MobBucketItem`: a bucket carrying a mob, released with its water.

use std::sync::Arc;

use simdnbt::owned::NbtCompound;
use steel_macros::item_behavior;
use steel_protocol::packets::game::SoundSource;
use steel_registry::data_components::CustomData;
use steel_registry::data_components::vanilla_components::BUCKET_ENTITY_DATA;
use steel_registry::entity_type::EntityTypeRef;
use steel_registry::fluid::FluidRef;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_game_events;
use steel_utils::BlockPos;

use super::bucket::use_filled_bucket;
use crate::behavior::context::InteractionResult;
use crate::behavior::{ItemBehavior, UseItemContext};
use crate::entity::{
    Entity as _, EntitySpawnPlacement, EntitySpawnReason, EntitySpawnRequest, add_spawned_entity,
    create_spawned_entity,
};
use crate::world::game_event::GameEventContext;

const EMPTY_SOUND_VOLUME: f32 = 1.0;
const EMPTY_SOUND_PITCH: f32 = 1.0;

/// A bucket of `content` holding a mob of `entity_type`.
#[item_behavior]
pub struct MobBucketItem {
    #[json_arg(vanilla_entities, json = "type")]
    entity_type: EntityTypeRef,
    #[json_arg(vanilla_fluids, ref, json = "content")]
    content: FluidRef,
    #[json_arg(sound_events, json = "empty_sound")]
    empty_sound: SoundEventRef,
}

impl MobBucketItem {
    /// Creates a mob bucket behavior.
    #[must_use]
    pub const fn new(
        entity_type: EntityTypeRef,
        content: FluidRef,
        empty_sound: SoundEventRef,
    ) -> Self {
        Self {
            entity_type,
            content,
            empty_sound,
        }
    }

    /// Vanilla `MobBucketItem.playEmptySound`: only the bucket's own sound, without
    /// the fluid-place game event of plain buckets.
    fn play_empty_sound(&self, context: &UseItemContext, pos: BlockPos) {
        context.world.play_sound(
            self.empty_sound,
            SoundSource::Neutral,
            pos,
            EMPTY_SOUND_VOLUME,
            EMPTY_SOUND_PITCH,
            Some(context.player.id()),
        );
    }

    /// Vanilla `MobBucketItem.checkExtraContent`: releases the carried mob.
    fn check_extra_content(&self, context: &UseItemContext, pos: BlockPos) {
        self.spawn(context, pos);
        context.world.game_event(
            &vanilla_game_events::ENTITY_PLACE,
            pos,
            &GameEventContext::new(Some(context.player.as_ref()), None),
        );
    }

    fn spawn(&self, context: &UseItemContext, pos: BlockPos) {
        let stack = context.inv.with_item(|item| item.clone());
        let Ok(entity) = create_spawned_entity(
            context.world,
            EntitySpawnRequest {
                entity_type: self.entity_type,
                placement: EntitySpawnPlacement::Block {
                    pos,
                    try_move_down: true,
                    moved_up: false,
                },
                reason: EntitySpawnReason::Bucket,
                finalize_spawn: true,
                play_ambient_sound: false,
                item_stack: Some(&stack),
                user_is_operator: false,
            },
        ) else {
            return;
        };
        if let Some(bucketable) = entity.as_bucketable() {
            let tag = stack
                .get(BUCKET_ENTITY_DATA)
                .map_or_else(NbtCompound::new, CustomData::copy_tag);
            bucketable.load_from_bucket_tag(&tag);
            bucketable.set_from_bucket(true);
        }
        if add_spawned_entity(context.world, Arc::clone(&entity)).is_err() {
            return;
        }
        if let Some(mob) = entity.as_mob() {
            mob.play_ambient_sound();
        }
    }
}

impl ItemBehavior for MobBucketItem {
    fn use_item(&self, context: &mut UseItemContext) -> InteractionResult {
        use_filled_bucket(
            self.content,
            context,
            &|context, pos| self.play_empty_sound(context, pos),
            &|context, pos| self.check_extra_content(context, pos),
        )
    }
}
