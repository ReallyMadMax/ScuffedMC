//! Vanilla `AllayAi`: the allay's brain, which collects items like the one it holds and
//! brings them to the player or note block it likes.

use std::sync::Arc;

use glam::DVec3;
use steel_protocol::packets::game::SoundSource;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::sound_events;
use steel_registry::vanilla_blocks;
use steel_utils::types::GameType;
use steel_utils::{BlockPos, GlobalPos};

use super::AllayEntity;
use crate::entity::ai::brain::behavior::{
    AnimalPanic, BehaviorControl, BehaviorUtils, BlockPosTracker, CountDownCooldownTicks,
    DoNothing, EntityTracker, GateBehavior, GoAndGiveItemsToTarget, GoToWantedItem,
    LookAtTargetSink, MoveToTargetSink, PositionTracker, RandomStroll,
    SetEntityLookTargetSometimes, SetWalkTargetFromLookTarget, StayCloseToTarget, Swim,
};
use crate::entity::ai::brain::memory;
use crate::entity::ai::brain::{Activity, ActivityData};
use crate::entity::{Entity, LivingEntity, SharedEntity};
use crate::inventory::container::Container as _;
use crate::world::{LevelReader as _, World};

const SPEED_MULTIPLIER_WHEN_IDLING: f32 = 1.0;
const SPEED_MULTIPLIER_WHEN_FOLLOWING_DEPOSIT_TARGET: f32 = 2.25;
const SPEED_MULTIPLIER_WHEN_RETRIEVING_ITEM: f32 = 1.75;
const SPEED_MULTIPLIER_WHEN_PANICKING: f32 = 2.5;
/// Vanilla `CLOSE_ENOUGH_TO_TARGET` and `TOO_FAR_FROM_TARGET`, in blocks: the allay
/// heads back to its deposit target once this far away, until this close.
const CLOSE_ENOUGH_TO_TARGET: i32 = 4;
const TOO_FAR_FROM_TARGET: i32 = 16;
/// Vanilla `MAX_LOOK_DISTANCE`, in blocks.
const MAX_LOOK_DISTANCE: f32 = 6.0;
/// Vanilla `MIN_WAIT_DURATION` and `MAX_WAIT_DURATION`, in ticks.
const MIN_WAIT_DURATION: i32 = 30;
const MAX_WAIT_DURATION: i32 = 60;
/// Vanilla `TIME_TO_FORGET_NOTEBLOCK`: ticks the allay keeps liking a silent note block.
pub(super) const TIME_TO_FORGET_NOTEBLOCK: i32 = 600;
/// Vanilla `DISTANCE_TO_WANTED_ITEM`, in blocks.
const DISTANCE_TO_WANTED_ITEM: i32 = 32;
/// Vanilla `GIVE_ITEM_TIMEOUT_DURATION`, in ticks.
const GIVE_ITEM_TIMEOUT_DURATION: i32 = 20;
/// Vanilla `THROW_VELOCITY`.
const THROW_VELOCITY: DVec3 = DVec3::new(0.2_f32 as f64, 0.3_f32 as f64, 0.2_f32 as f64);
/// Vanilla `ITEM_PICKUP_COOLDOWN_DURATION`: ticks after a throw before it picks up again.
pub(super) const ITEM_PICKUP_COOLDOWN_DURATION: i32 = 60;
/// Thrown items leave from this far below the allay's eyes.
const THROW_HAND_Y_DISTANCE_FROM_EYE: f32 = 0.2;
/// Items are thrown at a spot this far above the deposit target.
const THROW_TARGET_Y_OFFSET: f64 = 1.0;
/// Vanilla `getLikedPlayer`: the liked player is followed while this close, in blocks.
const LIKED_PLAYER_MAX_DISTANCE: f64 = 64.0;
/// The throw sound plays on game ticks divisible by this, with [`THROW_SOUND_CHANCE`].
const THROW_SOUND_TICK_INTERVAL: i64 = 7;
const THROW_SOUND_CHANCE: f64 = 0.9;
const THROW_SOUND_VOLUME: f32 = 1.0;
/// Vanilla `Allay.THROW_SOUND_PITCHES`.
const THROW_SOUND_PITCHES: [f32; 16] = [
    0.5625, 0.625, 0.75, 0.9375, 1.0, 1.0, 1.125, 1.25, 1.5, 1.875, 2.0, 2.25, 2.5, 3.0, 3.75, 4.0,
];
const SWIM_JUMP_CHANCE: f32 = 0.8;
const LOOK_AT_TARGET_MIN_DURATION: i32 = 45;
const LOOK_AT_TARGET_MAX_DURATION: i32 = 90;
const WALK_TO_LOOK_TARGET_CLOSE_ENOUGH_DISTANCE: i32 = 3;
const CORE_FIRST_PRIORITY: i32 = 0;
const IDLE_FIRST_PRIORITY: i32 = 0;
const IDLE_FLY_WEIGHT: i32 = 2;
const IDLE_WALK_TO_LOOK_TARGET_WEIGHT: i32 = 2;
const IDLE_WAIT_WEIGHT: i32 = 1;

type Boxed = Box<dyn BehaviorControl<AllayEntity>>;

/// The allay's brain activities and helpers (vanilla `AllayAi`).
pub struct AllayAi;

impl AllayAi {
    /// Vanilla `AllayAi.getActivities`.
    pub(super) fn activities() -> Vec<ActivityData<AllayEntity>> {
        vec![Self::core_activity(), Self::idle_activity()]
    }

    fn core_activity() -> ActivityData<AllayEntity> {
        ActivityData::create(
            Activity::CORE,
            CORE_FIRST_PRIORITY,
            vec![
                Box::new(Swim::new(SWIM_JUMP_CHANCE)),
                Box::new(AnimalPanic::new(SPEED_MULTIPLIER_WHEN_PANICKING)),
                Box::new(LookAtTargetSink::new(
                    LOOK_AT_TARGET_MIN_DURATION,
                    LOOK_AT_TARGET_MAX_DURATION,
                )),
                Box::new(MoveToTargetSink::new()),
                Box::new(CountDownCooldownTicks::new(
                    &memory::LIKED_NOTEBLOCK_COOLDOWN_TICKS,
                )),
                Box::new(CountDownCooldownTicks::new(
                    &memory::ITEM_PICKUP_COOLDOWN_TICKS,
                )),
            ],
        )
    }

    fn idle_activity() -> ActivityData<AllayEntity> {
        let wander: Vec<(Boxed, i32)> = vec![
            (
                Box::new(RandomStroll::fly(SPEED_MULTIPLIER_WHEN_IDLING)),
                IDLE_FLY_WEIGHT,
            ),
            (
                Box::new(SetWalkTargetFromLookTarget::create(
                    SPEED_MULTIPLIER_WHEN_IDLING,
                    WALK_TO_LOOK_TARGET_CLOSE_ENOUGH_DISTANCE,
                )),
                IDLE_WALK_TO_LOOK_TARGET_WEIGHT,
            ),
            (
                Box::new(DoNothing::new(MIN_WAIT_DURATION, MAX_WAIT_DURATION)),
                IDLE_WAIT_WEIGHT,
            ),
        ];
        ActivityData::create(
            Activity::IDLE,
            IDLE_FIRST_PRIORITY,
            vec![
                Box::new(GoToWantedItem::create(
                    SPEED_MULTIPLIER_WHEN_RETRIEVING_ITEM,
                    true,
                    DISTANCE_TO_WANTED_ITEM,
                )),
                Box::new(GoAndGiveItemsToTarget::new(
                    Self::get_item_deposit_position,
                    SPEED_MULTIPLIER_WHEN_FOLLOWING_DEPOSIT_TARGET,
                    GIVE_ITEM_TIMEOUT_DURATION,
                    Self::throw_item,
                    &memory::ITEM_PICKUP_COOLDOWN_TICKS,
                    ITEM_PICKUP_COOLDOWN_DURATION,
                    Self::has_item_to_throw,
                )),
                Box::new(StayCloseToTarget::create(
                    Self::get_item_deposit_position,
                    |allay| !Self::has_wanted_item(allay),
                    CLOSE_ENOUGH_TO_TARGET,
                    TOO_FAR_FROM_TARGET,
                    SPEED_MULTIPLIER_WHEN_FOLLOWING_DEPOSIT_TARGET,
                )),
                Box::new(SetEntityLookTargetSometimes::create(
                    MAX_LOOK_DISTANCE,
                    MIN_WAIT_DURATION,
                    MAX_WAIT_DURATION,
                )),
                Box::new(GateBehavior::run_one(wander)),
            ],
        )
    }

    fn has_item_to_throw(allay: &AllayEntity) -> bool {
        !allay.inventory.lock().is_empty()
    }

    /// Vanilla `AllayAi.updateActivity`.
    pub(super) fn update_activity(allay: &AllayEntity) {
        allay
            .living_base()
            .brain()
            .set_active_activity_to_first_valid(&[Activity::IDLE]);
    }

    /// Vanilla `GlobalPos.isCloseEnough`: in `world`'s dimension and at most
    /// `max_distance` blocks away along every axis.
    pub(super) fn is_close_enough(
        global_pos: &GlobalPos,
        world: &World,
        pos: BlockPos,
        max_distance: i32,
    ) -> bool {
        let offset = global_pos.pos.0 - pos.0;
        global_pos.dimension == world.key && offset.abs().max_element() <= max_distance
    }

    /// Vanilla `AllayAi.hearNoteblock`: the first note block heard becomes the liked one,
    /// and hearing the liked one again keeps it liked for another while.
    pub(super) fn hear_noteblock(allay: &AllayEntity, world: &World, pos: BlockPos) {
        let brain = allay.living_base().brain();
        let global_pos = GlobalPos::new(world.key.clone(), pos);
        match brain.get_memory(&memory::LIKED_NOTEBLOCK_POSITION) {
            None => {
                brain.set_memory(&memory::LIKED_NOTEBLOCK_POSITION, global_pos);
                brain.set_memory(
                    &memory::LIKED_NOTEBLOCK_COOLDOWN_TICKS,
                    TIME_TO_FORGET_NOTEBLOCK,
                );
            }
            Some(liked) if liked == global_pos => {
                brain.set_memory(
                    &memory::LIKED_NOTEBLOCK_COOLDOWN_TICKS,
                    TIME_TO_FORGET_NOTEBLOCK,
                );
            }
            Some(_) => {}
        }
    }

    /// Vanilla `getItemDepositPosition`: above the liked note block while it is close,
    /// still a note block and recently heard, else the liked player. A note block that
    /// no longer qualifies is forgotten.
    pub(super) fn get_item_deposit_position(allay: &AllayEntity) -> Option<PositionTracker> {
        let brain = allay.living_base().brain();
        if let Some(liked_noteblock) = brain.get_memory(&memory::LIKED_NOTEBLOCK_POSITION) {
            if Self::should_deposit_items_at_liked_noteblock(allay, &liked_noteblock) {
                return Some(BlockPosTracker::new(liked_noteblock.pos.above()).into());
            }
            brain.erase_memory(&memory::LIKED_NOTEBLOCK_POSITION);
        }

        Self::get_liked_player(allay).map(|player| EntityTracker::new(player, true).into())
    }

    fn has_wanted_item(allay: &AllayEntity) -> bool {
        allay
            .living_base()
            .brain()
            .has_memory_value(&memory::NEAREST_VISIBLE_WANTED_ITEM)
    }

    fn should_deposit_items_at_liked_noteblock(
        allay: &AllayEntity,
        liked_noteblock: &GlobalPos,
    ) -> bool {
        let Some(world) = allay.level() else {
            return false;
        };
        Self::is_close_enough(
            liked_noteblock,
            &world,
            allay.block_position(),
            super::MAX_NOTEBLOCK_DISTANCE,
        ) && world.get_block_state(liked_noteblock.pos).get_block() == &vanilla_blocks::NOTE_BLOCK
            && allay
                .living_base()
                .brain()
                .has_memory_value(&memory::LIKED_NOTEBLOCK_COOLDOWN_TICKS)
    }

    /// Vanilla `getLikedPlayer`: the liked player while they are in this world, in
    /// survival, adventure or creative, and within 64 blocks.
    pub(super) fn get_liked_player(allay: &AllayEntity) -> Option<SharedEntity> {
        let world = allay.level()?;
        let liked_player = allay
            .living_base()
            .brain()
            .get_memory(&memory::LIKED_PLAYER)?;
        let entity = world.get_entity_by_uuid(&liked_player)?;
        let player = entity.as_player()?;
        let game_mode = player.game_mode();
        let in_range = player.distance_to_sqr(allay.position())
            < LIKED_PLAYER_MAX_DISTANCE * LIKED_PLAYER_MAX_DISTANCE;
        ((game_mode.is_survival() || game_mode == GameType::Creative) && in_range).then_some(entity)
    }

    /// Vanilla `AllayAi.throwItem`: throws one item from the inventory just above
    /// `target_pos`, now and then with a throw sound.
    fn throw_item(world: &Arc<World>, thrower: &AllayEntity, target_pos: DVec3) {
        let item = thrower.inventory.lock().remove_item(0, 1);
        if item.is_empty() {
            return;
        }
        BehaviorUtils::throw_item_with_velocity(
            thrower,
            item,
            target_pos + DVec3::new(0.0, THROW_TARGET_Y_OFFSET, 0.0),
            THROW_VELOCITY,
            THROW_HAND_Y_DISTANCE_FROM_EYE,
        );
        // TODO(advancements): vanilla triggers ALLAY_DROP_ITEM_ON_BLOCK for the liked
        // player at the block below `target_pos`.
        if world.game_time() % THROW_SOUND_TICK_INTERVAL == 0
            && rand::random::<f64>() < THROW_SOUND_CHANCE
        {
            let pitch = THROW_SOUND_PITCHES[rand::random_range(0..THROW_SOUND_PITCHES.len())];
            world.play_sound_at(
                &sound_events::ENTITY_ALLAY_ITEM_THROWN,
                SoundSource::Neutral,
                thrower.position(),
                THROW_SOUND_VOLUME,
                pitch,
                None,
            );
        }
    }
}
