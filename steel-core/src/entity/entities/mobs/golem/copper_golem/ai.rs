//! Vanilla `CopperGolemAi`: the copper golem's activities.

use rustc_hash::FxHashMap;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_block_tags::BlockTag;
use steel_registry::{sound_events, vanilla_blocks, vanilla_entities};
use steel_utils::{BlockStateId, Downcast as _};

use super::{CopperGolemEntity, CopperGolemState};
use crate::block_entity::entities::ChestBlockEntity;
use crate::entity::ai::brain::behavior::{
    AnimalPanic, BehaviorControl, ContainerInteractionState, CountDownCooldownTicks, DoNothing,
    GateBehavior, InteractWithDoor, LookAtTargetSink, MoveToTargetSink, OnTargetReachedInteraction,
    OrderPolicy, RandomStroll, RunningPolicy, SetEntityLookTargetSometimes,
    TARGET_INTERACTION_TIME, TransportItemTarget, TransportItemsBetweenContainers,
    TransportItemsConfig,
};
use crate::entity::ai::brain::memory::{self, MemoryStatus};
use crate::entity::ai::brain::{Activity, ActivityData};
use crate::entity::{Entity as _, LivingEntity as _};

const SPEED_MULTIPLIER_WHEN_PANICKING: f32 = 1.5;
const SPEED_MULTIPLIER_WHEN_IDLING: f32 = 1.0;
const TRANSPORT_ITEM_HORIZONTAL_SEARCH_RADIUS: i32 = 32;
const TRANSPORT_ITEM_VERTICAL_SEARCH_RADIUS: i32 = 8;
/// Interaction tick on which the golem opens the container.
const TICK_TO_START_ON_REACHED_INTERACTION: i32 = 1;
/// Interaction tick on which the golem plays the interaction sound.
const TICK_TO_PLAY_ON_REACHED_SOUND: i32 = 9;
const LOOK_AT_TARGET_MIN_DURATION: i32 = 45;
const LOOK_AT_TARGET_MAX_DURATION: i32 = 90;
/// How far away players catch the golem's eye.
const LOOK_AT_PLAYER_MAX_DISTANCE: f32 = 6.0;
/// Ticks between glances at players, inclusive.
const LOOK_AT_PLAYER_INTERVAL_MIN: i32 = 40;
const LOOK_AT_PLAYER_INTERVAL_MAX: i32 = 80;
/// Reach of the short idle strolls.
const STROLL_HORIZONTAL_DISTANCE: i32 = 2;
const STROLL_VERTICAL_DISTANCE: i32 = 2;
/// Ticks the golem stands still when idling, inclusive.
const DO_NOTHING_MIN_DURATION: i32 = 30;
const DO_NOTHING_MAX_DURATION: i32 = 60;
const IDLE_CHOICE_WEIGHT: i32 = 1;
const SOUND_VOLUME: f32 = 1.0;
const SOUND_PITCH: f32 = 1.0;

/// The copper golem's brain setup (vanilla `CopperGolemAi`).
pub struct CopperGolemAi;

impl CopperGolemAi {
    /// The golem's activities.
    #[must_use]
    pub fn activities() -> Vec<ActivityData<CopperGolemEntity>> {
        vec![Self::init_core_activity(), Self::init_idle_activity()]
    }

    /// The golem only ever idles besides its core behaviors.
    pub fn update_activity(body: &CopperGolemEntity) {
        body.living_base()
            .brain()
            .set_active_activity_to_first_valid(&[Activity::IDLE]);
    }

    fn init_core_activity() -> ActivityData<CopperGolemEntity> {
        ActivityData::create(
            Activity::CORE,
            0,
            vec![
                Box::new(AnimalPanic::new(SPEED_MULTIPLIER_WHEN_PANICKING)),
                Box::new(LookAtTargetSink::new(
                    LOOK_AT_TARGET_MIN_DURATION,
                    LOOK_AT_TARGET_MAX_DURATION,
                )),
                Box::new(MoveToTargetSink::new()),
                Box::new(InteractWithDoor::create()),
                Box::new(CountDownCooldownTicks::new(&memory::GAZE_COOLDOWN_TICKS)),
                Box::new(CountDownCooldownTicks::new(
                    &memory::TRANSPORT_ITEMS_COOLDOWN_TICKS,
                )),
            ],
        )
    }

    fn init_idle_activity() -> ActivityData<CopperGolemEntity> {
        let idle: Vec<(Box<dyn BehaviorControl<CopperGolemEntity>>, i32)> = vec![
            (
                Box::new(RandomStroll::stroll_within(
                    SPEED_MULTIPLIER_WHEN_IDLING,
                    STROLL_HORIZONTAL_DISTANCE,
                    STROLL_VERTICAL_DISTANCE,
                )),
                IDLE_CHOICE_WEIGHT,
            ),
            (
                Box::new(DoNothing::new(
                    DO_NOTHING_MIN_DURATION,
                    DO_NOTHING_MAX_DURATION,
                )),
                IDLE_CHOICE_WEIGHT,
            ),
        ];
        ActivityData::from_priority_pairs(
            Activity::IDLE,
            vec![
                (0, Box::new(Self::transport_items())),
                (
                    1,
                    Box::new(SetEntityLookTargetSometimes::create_for_type(
                        &vanilla_entities::PLAYER,
                        LOOK_AT_PLAYER_MAX_DISTANCE,
                        LOOK_AT_PLAYER_INTERVAL_MIN,
                        LOOK_AT_PLAYER_INTERVAL_MAX,
                    )),
                ),
                (
                    2,
                    Box::new(GateBehavior::new(
                        vec![
                            (memory::WALK_TARGET.key(), MemoryStatus::ValueAbsent),
                            (
                                memory::TRANSPORT_ITEMS_COOLDOWN_TICKS.key(),
                                MemoryStatus::ValuePresent,
                            ),
                        ],
                        Vec::new(),
                        OrderPolicy::Shuffled,
                        RunningPolicy::RunOne,
                        idle,
                    )),
                ),
            ],
            Vec::new(),
            Vec::new(),
        )
    }

    /// Copper chests are where the golem fetches items from.
    fn is_transport_item_source(state: BlockStateId) -> bool {
        state.get_block().has_tag(&BlockTag::COPPER_CHESTS)
    }

    /// Chests and trapped chests are where the golem brings them.
    fn is_transport_item_destination(state: BlockStateId) -> bool {
        let block = state.get_block();
        block == &vanilla_blocks::CHEST || block == &vanilla_blocks::TRAPPED_CHEST
    }

    fn transport_items() -> impl BehaviorControl<CopperGolemEntity> + use<> {
        TransportItemsBetweenContainers::new(TransportItemsConfig {
            speed_modifier: SPEED_MULTIPLIER_WHEN_IDLING,
            source_block_type: Self::is_transport_item_source,
            destination_block_type: Self::is_transport_item_destination,
            horizontal_search_distance: TRANSPORT_ITEM_HORIZONTAL_SEARCH_RADIUS,
            vertical_search_distance: TRANSPORT_ITEM_VERTICAL_SEARCH_RADIUS,
            on_target_interaction_actions: Self::get_target_reached_interactions(),
            on_start_travelling: Self::on_travelling,
            should_queue_for_target: Self::should_queue_for_target,
        })
    }

    fn get_target_reached_interactions()
    -> FxHashMap<ContainerInteractionState, OnTargetReachedInteraction<CopperGolemEntity>> {
        let mut interactions = FxHashMap::default();
        interactions.insert(
            ContainerInteractionState::PickupItem,
            Self::on_reached_target_interaction(
                CopperGolemState::GettingItem,
                &sound_events::ENTITY_COPPER_GOLEM_NO_ITEM_GET,
            ),
        );
        interactions.insert(
            ContainerInteractionState::PickupNoItem,
            Self::on_reached_target_interaction(
                CopperGolemState::GettingNoItem,
                &sound_events::ENTITY_COPPER_GOLEM_NO_ITEM_NO_GET,
            ),
        );
        interactions.insert(
            ContainerInteractionState::PlaceItem,
            Self::on_reached_target_interaction(
                CopperGolemState::DroppingItem,
                &sound_events::ENTITY_COPPER_GOLEM_ITEM_DROP,
            ),
        );
        interactions.insert(
            ContainerInteractionState::PlaceNoItem,
            Self::on_reached_target_interaction(
                CopperGolemState::DroppingNoItem,
                &sound_events::ENTITY_COPPER_GOLEM_ITEM_NO_DROP,
            ),
        );
        interactions
    }

    /// Opens the container, plays `sound` a little later and closes it again.
    fn on_reached_target_interaction(
        state: CopperGolemState,
        sound: SoundEventRef,
    ) -> OnTargetReachedInteraction<CopperGolemEntity> {
        Box::new(
            move |copper_golem: &CopperGolemEntity,
                  target: &TransportItemTarget,
                  ticks_since_reaching_target: i32| {
                let container = &target.container;
                if ticks_since_reaching_target == TICK_TO_START_ON_REACHED_INTERACTION {
                    container.start_open(copper_golem);
                    copper_golem.set_opened_chest_pos(target.pos);
                    copper_golem.set_state(state);
                }
                if ticks_since_reaching_target == TICK_TO_PLAY_ON_REACHED_SOUND {
                    copper_golem.play_sound(sound, SOUND_VOLUME, SOUND_PITCH);
                }
                if ticks_since_reaching_target == TARGET_INTERACTION_TIME {
                    if container
                        .get_entities_with_container_open()
                        .iter()
                        .any(|user| copper_golem.is_same_entity(user.as_ref()))
                    {
                        container.stop_open(copper_golem);
                    }
                    copper_golem.clear_opened_chest_pos();
                }
            },
        )
    }

    fn on_travelling(copper_golem: &CopperGolemEntity) {
        copper_golem.clear_opened_chest_pos();
        copper_golem.set_state(CopperGolemState::Idle);
    }

    /// The golem waits while anything has a chest open.
    fn should_queue_for_target(target: &TransportItemTarget) -> bool {
        target
            .block_entity
            .downcast_ref::<ChestBlockEntity>()
            .is_some_and(|chest| !chest.get_entities_with_container_open().is_empty())
    }
}
