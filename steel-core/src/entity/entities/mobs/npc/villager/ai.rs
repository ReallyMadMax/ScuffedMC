//! Vanilla `VillagerGoalPackages` and the villager's brain provider.
//!
//! Vanilla builds one brain per villager from its profession and age. Steel's brain
//! providers are static, so there is one per age and for farmers (whose work package
//! differs); profession-specific checks read the villager's current profession, which
//! is the one the brain was built for since vanilla rebuilds the brain whenever the
//! profession or the age changes.

use std::io::Cursor;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::BlockStateProperties;

use simdnbt::borrow::read_compound;
use steel_registry::entity_type::{EntityTypeRef, MobCategory};
use steel_registry::items::Item;
use steel_registry::poi::PoiTypeRef;
use steel_registry::vanilla_block_tags::BlockTag;
use steel_registry::vanilla_poi_type_tags::PoiTag;
use steel_registry::villager_profession::VillagerProfessionRef;
use steel_registry::{
    REGISTRY, TaggedRegistryExt as _, vanilla_entities, vanilla_poi_types,
    vanilla_villager_professions,
};
use steel_utils::Downcast as _;
use steel_utils::entity_events::EntityStatus;

use super::VillagerEntity;
use super::behaviors::CelebrateVillagersSurvivedRaid;
use super::behaviors::{
    AssignProfessionFromJobSite, GiveGiftToHero, GoToPotentialJobSite, HarvestFarmland,
    LookAndFollowTradingPlayerSink, PoiCompetitorScan, ResetProfession, ResetRaidStatus,
    SetRaidStatus, ShowTradesToPlayer, TradeWithVillager, UseBonemeal, VillagerCalmDown,
    VillagerMakeLove, VillagerPanicTrigger, WorkAtComposter, WorkAtPoi, YieldJobSite,
    raid_exists_and_active, raid_exists_and_not_victory,
};
use crate::entity::ai::brain::behavior::{
    AcquirePoi, BehaviorBuilder, BehaviorControl, DoNothing, GateBehavior, GoToClosestVillage,
    GoToWantedItem, InsideBrownianWalk, InteractWith, InteractWithDoor, JumpOnBed,
    LocateHidingPlace, LookAtTargetSink, MoveToSkySeeingSpot, MoveToTargetSink, OrderPolicy,
    PlayTagWithOtherKids, ReactToBell, RingBell, RunningPolicy, SetClosestHomeAsWalkTarget,
    SetEntityLookTarget, SetHiddenState, SetLookAndInteract, SetWalkTargetAwayFrom,
    SetWalkTargetFromBlockMemory, SetWalkTargetFromLookTarget, SleepInBed, SocializeAtBell,
    StrollAroundPoi, StrollToPoi, StrollToPoiList, Swim, TriggerGate, UpdateActivityFromSchedule,
    ValidateNearbyPoi, VillageBoundRandomStroll, WakeUp,
};
use crate::entity::ai::brain::memory::{self, MemoryStatus};
use crate::entity::ai::brain::sensing::SensorType;
use crate::entity::ai::brain::{Activity, ActivityData, BrainProvider};
use crate::entity::{AgeableMob, Entity, LivingEntity};
use crate::trading::{TradeSet, vanilla_trade_sets};
use crate::world::World;

/// Vanilla `VillagerGoalPackages.STROLL_SPEED_MODIFIER`.
const STROLL_SPEED_MODIFIER: f32 = 0.4;
/// Vanilla `Villager.SPEED_MODIFIER`, every package's speed.
const SPEED_MODIFIER: f32 = super::SPEED_MODIFIER;
/// Vanilla `getPanicPackage`: running away is half again as fast.
const RUNAWAY_SPEED_FACTOR: f32 = 1.5;
/// Vanilla `getHidePackage`: hiding is a quarter faster.
const HIDE_SPEED_FACTOR: f32 = 1.25;
const SWIM_CHANCE: f32 = 0.8;
const LOOK_SINK_MIN_DURATION: i32 = 45;
const LOOK_SINK_MAX_DURATION: i32 = 90;
const PLAY_MOVE_MIN_TIMEOUT: i32 = 80;
const PLAY_MOVE_MAX_TIMEOUT: i32 = 120;
const GO_TO_WANTED_ITEM_DISTANCE: i32 = 4;
const SHOW_TRADES_MIN_DURATION: i32 = 400;
const SHOW_TRADES_MAX_DURATION: i32 = 1600;
const INTERACT_RANGE: i32 = 8;
const INTERACT_STOP_DISTANCE: i32 = 2;
const LOOK_AND_INTERACT_RANGE: i32 = 4;
const LOOK_RANGE: f32 = 8.0;
const GIFT_TIME_TO_RUN: i32 = 100;
const SET_WALK_FROM_LOOK_DISTANCE: i32 = 2;
const RUNAWAY_DISTANCE: i32 = 6;
const PANIC_STROLL_RANGE: i32 = 2;
/// Vanilla `getHidePackage`'s `SetHiddenState.create(15, 3)` and
/// `LocateHidingPlace.create(32, .., 2)`.
const HIDE_SECONDS: i32 = 15;
const HIDE_CLOSE_ENOUGH: i32 = 3;
const HIDING_PLACE_RADIUS: i32 = 32;
const HIDING_PLACE_CLOSE_ENOUGH: i32 = 2;
/// Vanilla `getRaidPackage`: sky spot or stroll (5 to 2), a quicker stroll and run to
/// cover, and 30 seconds of celebration.
const RAID_SKY_SPOT_WEIGHT: i32 = 5;
const RAID_STROLL_WEIGHT: i32 = 2;
const RAID_STROLL_SPEED_FACTOR: f32 = 1.1;
const RAID_HIDE_SPEED_FACTOR: f32 = 1.4;
const RAID_HIDING_PLACE_RADIUS: i32 = 24;
const RAID_HIDING_PLACE_CLOSE_ENOUGH: i32 = 1;
const RAID_CELEBRATION_TICKS: i32 = 600;
/// Vanilla `getWorkPackage`'s strolls and walks.
const WORK_STROLL_AROUND_DISTANCE: i32 = 4;
const WORK_STROLL_TO_CLOSE_ENOUGH: i32 = 1;
const WORK_STROLL_TO_MAX_DISTANCE: i32 = 10;
const SECONDARY_STROLL_CLOSE_ENOUGH: i32 = 1;
const SECONDARY_STROLL_MAX_DISTANCE: i32 = 6;
const JOB_SITE_CLOSE_ENOUGH: i32 = 9;
const JOB_SITE_TOO_FAR: i32 = 100;
const JOB_SITE_TOO_LONG_UNREACHABLE: i32 = 1200;
/// Vanilla `getRestPackage`'s walk home.
const HOME_CLOSE_ENOUGH: i32 = 1;
const HOME_TOO_FAR: i32 = 150;
const HOME_TOO_LONG_UNREACHABLE: i32 = 1200;
const GO_TO_VILLAGE_CLOSE_ENOUGH: i32 = 4;
/// Vanilla `getMeetPackage`'s walk to the bell and stroll around it.
const MEETING_CLOSE_ENOUGH: i32 = 6;
const MEETING_TOO_FAR: i32 = 100;
const MEETING_TOO_LONG_UNREACHABLE: i32 = 200;
const MEETING_STROLL_DISTANCE: i32 = 40;
/// Vanilla `getPreRaidPackage`'s walk to the bell.
const PRE_RAID_MEETING_CLOSE_ENOUGH: i32 = 2;
const PRE_RAID_MEETING_TOO_FAR: i32 = 150;
/// Vanilla's `RunOne` and gate weights, in package order.
const DO_NOTHING_IDLE: (i32, i32) = (30, 60);
const DO_NOTHING_REST: (i32, i32) = (20, 40);

/// Vanilla `BRAIN_PROVIDER` sensors.
static SENSORS: [SensorType<VillagerEntity>; 9] = [
    SensorType::nearest_living_entities(),
    SensorType::nearest_players(),
    SensorType::nearest_items(),
    SensorType::nearest_bed(),
    SensorType::hurt_by(),
    SensorType::villager_hostiles(),
    SensorType::villager_babies(),
    SensorType::secondary_pois(),
    SensorType::golem_detected(),
];
static BABY_PROVIDER: BrainProvider<VillagerEntity> =
    BrainProvider::new(&SENSORS, VillagerAi::baby_activities);
static ADULT_PROVIDER: BrainProvider<VillagerEntity> =
    BrainProvider::new(&SENSORS, VillagerAi::adult_activities);
static FARMER_PROVIDER: BrainProvider<VillagerEntity> =
    BrainProvider::new(&SENSORS, VillagerAi::farmer_activities);

/// Vanilla `EnvironmentAttributes.VILLAGER_ACTIVITY` and `BABY_VILLAGER_ACTIVITY`.
const VILLAGER_ACTIVITY_ATTRIBUTE: &str = "minecraft:gameplay/villager_activity";
const BABY_VILLAGER_ACTIVITY_ATTRIBUTE: &str = "minecraft:gameplay/baby_villager_activity";

type Behaviors = Vec<(i32, Box<dyn BehaviorControl<VillagerEntity>>)>;

/// Vanilla `VillagerGoalPackages`.
pub(super) struct VillagerAi;

impl VillagerAi {
    fn provider(villager: &VillagerEntity) -> &'static BrainProvider<VillagerEntity> {
        if AgeableMob::is_baby(villager) {
            &BABY_PROVIDER
        } else if villager.villager_data().profession().key
            == vanilla_villager_professions::FARMER.key
        {
            &FARMER_PROVIDER
        } else {
            &ADULT_PROVIDER
        }
    }

    /// Vanilla `makeBrain` plus `registerBrainGoals`.
    pub(super) fn make_brain(villager: &VillagerEntity) {
        let brain = villager.living_base().brain();
        Self::provider(villager).make_brain(brain);
        Self::register_brain_goals(villager);
    }

    /// Vanilla `refreshBrain` after stopping the old behaviors: a fresh brain that
    /// keeps the saved memories (vanilla `makeBrain(oldBrain.pack())`).
    pub(super) fn rebuild_brain(villager: &VillagerEntity) {
        let brain = villager.living_base().brain();
        let packed = brain.pack();
        Self::provider(villager).make_brain(brain);
        let mut bytes = Vec::new();
        packed.write(&mut bytes);
        if let Ok(nbt) = read_compound(&mut Cursor::new(bytes.as_slice())) {
            brain.load((&nbt).into());
        }
        Self::register_brain_goals(villager);
    }

    /// Vanilla `registerBrainGoals`: the schedule for the age, applied at once.
    fn register_brain_goals(villager: &VillagerEntity) {
        let brain = villager.living_base().brain();
        brain.set_schedule(if AgeableMob::is_baby(villager) {
            BABY_VILLAGER_ACTIVITY_ATTRIBUTE
        } else {
            VILLAGER_ACTIVITY_ATTRIBUTE
        });
        if let Some(world) = villager.level() {
            brain.update_activity_from_schedule(&world, world.game_time());
        }
    }

    /// Vanilla `heldJobSite`.
    pub(super) fn held_job_site(profession: VillagerProfessionRef, poi_type: PoiTypeRef) -> bool {
        profession
            .held_job_sites
            .iter()
            .any(|held| held.key == poi_type.key)
    }

    /// Vanilla `acquirableJobSite`.
    pub(super) fn acquirable_job_site(
        profession: VillagerProfessionRef,
        poi_type: PoiTypeRef,
    ) -> bool {
        profession
            .acquirable_job_sites
            .iter()
            .any(|acquirable| acquirable.key == poi_type.key)
    }

    /// Vanilla `VillagerProfession.ALL_ACQUIRABLE_JOBS`.
    pub(super) fn is_acquirable_job_site(poi_type: PoiTypeRef) -> bool {
        REGISTRY
            .poi_types
            .is_in_tag(poi_type, &PoiTag::ACQUIRABLE_JOB_SITE)
    }

    /// Vanilla `requestedItems`.
    pub(super) fn requested_items(
        profession: VillagerProfessionRef,
    ) -> impl Iterator<Item = &'static Item> {
        profession.requested_items.iter().map(|item| &***item)
    }

    /// Vanilla `getTrades(level)`.
    pub(super) fn trade_set(
        profession: VillagerProfessionRef,
        level: i32,
    ) -> Option<&'static TradeSet> {
        profession
            .trade_sets
            .iter()
            .find(|(set_level, _)| *set_level == level)
            .and_then(|(_, key)| vanilla_trade_sets::by_key(key))
    }

    /// Vanilla `validateBedPoi`: a bed villagers sleep on, still free.
    fn validate_bed_poi(world: &World, pos: steel_utils::BlockPos) -> bool {
        let state = world.get_block_state(pos);
        state
            .get_block()
            .has_tag(&BlockTag::VILLAGERS_CAN_SLEEP_ON_BED)
            && !state.get_value(&BlockStateProperties::OCCUPIED)
    }

    fn baby_activities() -> Vec<ActivityData<VillagerEntity>> {
        let mut activities = vec![ActivityData::from_priority_pairs(
            Activity::PLAY,
            Self::play_package(),
            Vec::new(),
            Vec::new(),
        )];
        activities.extend(Self::shared_activities());
        activities
    }

    fn adult_activities() -> Vec<ActivityData<VillagerEntity>> {
        Self::adult_activities_for(false)
    }

    fn farmer_activities() -> Vec<ActivityData<VillagerEntity>> {
        Self::adult_activities_for(true)
    }

    fn adult_activities_for(farmer: bool) -> Vec<ActivityData<VillagerEntity>> {
        let mut activities = vec![ActivityData::from_priority_pairs(
            Activity::WORK,
            Self::work_package(farmer),
            vec![(memory::JOB_SITE.key(), MemoryStatus::ValuePresent)],
            Vec::new(),
        )];
        activities.extend(Self::shared_activities());
        activities
    }

    /// The activities every villager has, after its age-specific first one.
    fn shared_activities() -> Vec<ActivityData<VillagerEntity>> {
        vec![
            ActivityData::from_priority_pairs(
                Activity::CORE,
                Self::core_package(),
                Vec::new(),
                Vec::new(),
            ),
            ActivityData::from_priority_pairs(
                Activity::MEET,
                Self::meet_package(),
                vec![(memory::MEETING_POINT.key(), MemoryStatus::ValuePresent)],
                Vec::new(),
            ),
            ActivityData::from_priority_pairs(
                Activity::REST,
                Self::rest_package(),
                Vec::new(),
                Vec::new(),
            ),
            ActivityData::from_priority_pairs(
                Activity::IDLE,
                Self::idle_package(),
                Vec::new(),
                Vec::new(),
            ),
            ActivityData::from_priority_pairs(
                Activity::PANIC,
                Self::panic_package(),
                Vec::new(),
                Vec::new(),
            ),
            ActivityData::from_priority_pairs(
                Activity::PRE_RAID,
                Self::pre_raid_package(),
                Vec::new(),
                Vec::new(),
            ),
            ActivityData::from_priority_pairs(
                Activity::RAID,
                Self::raid_package(),
                Vec::new(),
                Vec::new(),
            ),
            ActivityData::from_priority_pairs(
                Activity::HIDE,
                Self::hide_package(),
                Vec::new(),
                Vec::new(),
            ),
        ]
    }

    /// Vanilla `getCorePackage`.
    fn core_package() -> Behaviors {
        vec![
            (0, Box::new(Swim::new(SWIM_CHANCE))),
            (0, Box::new(InteractWithDoor::create())),
            (
                0,
                Box::new(LookAtTargetSink::new(
                    LOOK_SINK_MIN_DURATION,
                    LOOK_SINK_MAX_DURATION,
                )),
            ),
            (0, Box::new(VillagerPanicTrigger::new())),
            (0, Box::new(WakeUp::create())),
            (0, Box::new(ReactToBell::create())),
            (0, Box::new(SetRaidStatus::create())),
            (
                0,
                Box::new(ValidateNearbyPoi::create(
                    |villager: &VillagerEntity, poi_type| {
                        Self::held_job_site(villager.villager_data().profession(), poi_type)
                    },
                    &memory::JOB_SITE,
                )),
            ),
            (
                0,
                Box::new(ValidateNearbyPoi::create(
                    |villager: &VillagerEntity, poi_type| {
                        Self::acquirable_job_site(villager.villager_data().profession(), poi_type)
                    },
                    &memory::POTENTIAL_JOB_SITE,
                )),
            ),
            (1, Box::new(MoveToTargetSink::new())),
            (2, Box::new(PoiCompetitorScan::create())),
            (
                3,
                Box::new(LookAndFollowTradingPlayerSink::new(SPEED_MODIFIER)),
            ),
            (
                5,
                Box::new(GoToWantedItem::create(
                    SPEED_MODIFIER,
                    false,
                    GO_TO_WANTED_ITEM_DISTANCE,
                )),
            ),
            (
                6,
                Box::new(AcquirePoi::create_with_memory_to_validate(
                    |villager: &VillagerEntity, poi_type| {
                        Self::acquirable_job_site(villager.villager_data().profession(), poi_type)
                    },
                    &memory::JOB_SITE,
                    &memory::POTENTIAL_JOB_SITE,
                    true,
                    None,
                    |_, _| true,
                )),
            ),
            (7, Box::new(GoToPotentialJobSite::new(SPEED_MODIFIER))),
            (8, Box::new(YieldJobSite::create(SPEED_MODIFIER))),
            (
                10,
                Box::new(AcquirePoi::create_if_valid(
                    |_: &VillagerEntity, poi_type| poi_type.key == vanilla_poi_types::HOME.key,
                    &memory::HOME,
                    false,
                    Some(EntityStatus::VillagerHappy),
                    Self::validate_bed_poi,
                )),
            ),
            (
                10,
                Box::new(AcquirePoi::create(
                    |_: &VillagerEntity, poi_type| poi_type.key == vanilla_poi_types::MEETING.key,
                    &memory::MEETING_POINT,
                    true,
                    Some(EntityStatus::VillagerHappy),
                )),
            ),
            (10, Box::new(AssignProfessionFromJobSite::create())),
            (10, Box::new(ResetProfession::create())),
        ]
    }

    /// Vanilla `getWorkPackage`.
    fn work_package(farmer: bool) -> Behaviors {
        let work_at_poi: Box<dyn BehaviorControl<VillagerEntity>> = if farmer {
            Box::new(WorkAtComposter::new())
        } else {
            Box::new(WorkAtPoi::new())
        };
        let (harvest_weight, bonemeal_weight) = if farmer { (2, 4) } else { (5, 7) };
        vec![
            Self::minimal_look_behavior(),
            (
                5,
                Box::new(GateBehavior::run_one(vec![
                    (work_at_poi, 7),
                    (
                        Box::new(StrollAroundPoi::create(
                            &memory::JOB_SITE,
                            STROLL_SPEED_MODIFIER,
                            WORK_STROLL_AROUND_DISTANCE,
                        )),
                        2,
                    ),
                    (
                        Box::new(StrollToPoi::create(
                            &memory::JOB_SITE,
                            STROLL_SPEED_MODIFIER,
                            WORK_STROLL_TO_CLOSE_ENOUGH,
                            WORK_STROLL_TO_MAX_DISTANCE,
                        )),
                        5,
                    ),
                    (
                        Box::new(StrollToPoiList::create(
                            &memory::SECONDARY_JOB_SITE,
                            SPEED_MODIFIER,
                            SECONDARY_STROLL_CLOSE_ENOUGH,
                            SECONDARY_STROLL_MAX_DISTANCE,
                            &memory::JOB_SITE,
                        )),
                        5,
                    ),
                    (Box::new(HarvestFarmland::new()), harvest_weight),
                    (Box::new(UseBonemeal::new()), bonemeal_weight),
                ])),
            ),
            (
                10,
                Box::new(ShowTradesToPlayer::new(
                    SHOW_TRADES_MIN_DURATION,
                    SHOW_TRADES_MAX_DURATION,
                )),
            ),
            (
                10,
                Box::new(SetLookAndInteract::create(
                    &vanilla_entities::PLAYER,
                    LOOK_AND_INTERACT_RANGE,
                )),
            ),
            (
                2,
                Box::new(SetWalkTargetFromBlockMemory::create(
                    &memory::JOB_SITE,
                    SPEED_MODIFIER,
                    JOB_SITE_CLOSE_ENOUGH,
                    JOB_SITE_TOO_FAR,
                    JOB_SITE_TOO_LONG_UNREACHABLE,
                    VillagerEntity::release_poi,
                )),
            ),
            (3, Box::new(GiveGiftToHero::new(GIFT_TIME_TO_RUN))),
            (99, Box::new(UpdateActivityFromSchedule::create())),
        ]
    }

    /// Vanilla `getPlayPackage`.
    fn play_package() -> Behaviors {
        vec![
            (
                0,
                Box::new(MoveToTargetSink::with_timeout(
                    PLAY_MOVE_MIN_TIMEOUT,
                    PLAY_MOVE_MAX_TIMEOUT,
                )),
            ),
            Self::full_look_behavior(),
            (5, Box::new(PlayTagWithOtherKids::create())),
            (
                5,
                Box::new(GateBehavior::new(
                    vec![(
                        memory::VISIBLE_VILLAGER_BABIES.key(),
                        MemoryStatus::ValueAbsent,
                    )],
                    Vec::new(),
                    OrderPolicy::Shuffled,
                    RunningPolicy::RunOne,
                    vec![
                        (Self::interact_with(&vanilla_entities::VILLAGER), 2),
                        (Self::interact_with(&vanilla_entities::CAT), 1),
                        (
                            Box::new(VillageBoundRandomStroll::create(SPEED_MODIFIER)),
                            1,
                        ),
                        (
                            Box::new(SetWalkTargetFromLookTarget::create(
                                SPEED_MODIFIER,
                                SET_WALK_FROM_LOOK_DISTANCE,
                            )),
                            1,
                        ),
                        (Box::new(JumpOnBed::new(SPEED_MODIFIER)), 2),
                        (
                            Box::new(DoNothing::new(DO_NOTHING_REST.0, DO_NOTHING_REST.1)),
                            2,
                        ),
                    ],
                )),
            ),
            (99, Box::new(UpdateActivityFromSchedule::create())),
        ]
    }

    /// Vanilla `getRestPackage`.
    fn rest_package() -> Behaviors {
        vec![
            (
                2,
                Box::new(SetWalkTargetFromBlockMemory::create(
                    &memory::HOME,
                    SPEED_MODIFIER,
                    HOME_CLOSE_ENOUGH,
                    HOME_TOO_FAR,
                    HOME_TOO_LONG_UNREACHABLE,
                    VillagerEntity::release_poi,
                )),
            ),
            (
                3,
                Box::new(ValidateNearbyPoi::create(
                    |_: &VillagerEntity, poi_type| poi_type.key == vanilla_poi_types::HOME.key,
                    &memory::HOME,
                )),
            ),
            (3, Box::new(SleepInBed::new())),
            (
                5,
                Box::new(GateBehavior::new(
                    vec![(memory::HOME.key(), MemoryStatus::ValueAbsent)],
                    Vec::new(),
                    OrderPolicy::Shuffled,
                    RunningPolicy::RunOne,
                    vec![
                        (
                            Box::new(SetClosestHomeAsWalkTarget::create(SPEED_MODIFIER)),
                            1,
                        ),
                        (Box::new(InsideBrownianWalk::create(SPEED_MODIFIER)), 4),
                        (
                            Box::new(GoToClosestVillage::create(
                                SPEED_MODIFIER,
                                GO_TO_VILLAGE_CLOSE_ENOUGH,
                            )),
                            2,
                        ),
                        (
                            Box::new(DoNothing::new(DO_NOTHING_REST.0, DO_NOTHING_REST.1)),
                            2,
                        ),
                    ],
                )),
            ),
            Self::minimal_look_behavior(),
            (99, Box::new(UpdateActivityFromSchedule::create())),
        ]
    }

    /// Vanilla `getMeetPackage`.
    fn meet_package() -> Behaviors {
        vec![
            (
                2,
                Box::new(TriggerGate::trigger_one_shuffled(vec![
                    (
                        Box::new(StrollAroundPoi::create(
                            &memory::MEETING_POINT,
                            STROLL_SPEED_MODIFIER,
                            MEETING_STROLL_DISTANCE,
                        )),
                        2,
                    ),
                    (Box::new(SocializeAtBell::create()), 2),
                ])),
            ),
            (
                10,
                Box::new(ShowTradesToPlayer::new(
                    SHOW_TRADES_MIN_DURATION,
                    SHOW_TRADES_MAX_DURATION,
                )),
            ),
            (
                10,
                Box::new(SetLookAndInteract::create(
                    &vanilla_entities::PLAYER,
                    LOOK_AND_INTERACT_RANGE,
                )),
            ),
            (
                2,
                Box::new(SetWalkTargetFromBlockMemory::create(
                    &memory::MEETING_POINT,
                    SPEED_MODIFIER,
                    MEETING_CLOSE_ENOUGH,
                    MEETING_TOO_FAR,
                    MEETING_TOO_LONG_UNREACHABLE,
                    VillagerEntity::release_poi,
                )),
            ),
            (3, Box::new(GiveGiftToHero::new(GIFT_TIME_TO_RUN))),
            (
                3,
                Box::new(ValidateNearbyPoi::create(
                    |_: &VillagerEntity, poi_type| poi_type.key == vanilla_poi_types::MEETING.key,
                    &memory::MEETING_POINT,
                )),
            ),
            (3, Self::trade_with_villager_gate()),
            Self::full_look_behavior(),
            (99, Box::new(UpdateActivityFromSchedule::create())),
        ]
    }

    /// Vanilla `getIdlePackage`.
    fn idle_package() -> Behaviors {
        vec![
            (
                2,
                Box::new(GateBehavior::run_one(vec![
                    (Self::interact_with(&vanilla_entities::VILLAGER), 2),
                    (
                        Box::new(InteractWith::of_filtered(
                            &vanilla_entities::VILLAGER,
                            INTERACT_RANGE,
                            VillagerEntity::villager_can_breed,
                            |target: &dyn LivingEntity| {
                                let target: &dyn Entity = target;
                                target
                                    .downcast_ref::<VillagerEntity>()
                                    .is_some_and(VillagerEntity::villager_can_breed)
                            },
                            &memory::BREED_TARGET,
                            SPEED_MODIFIER,
                            INTERACT_STOP_DISTANCE,
                        )),
                        1,
                    ),
                    (Self::interact_with(&vanilla_entities::CAT), 1),
                    (
                        Box::new(VillageBoundRandomStroll::create(SPEED_MODIFIER)),
                        1,
                    ),
                    (
                        Box::new(SetWalkTargetFromLookTarget::create(
                            SPEED_MODIFIER,
                            SET_WALK_FROM_LOOK_DISTANCE,
                        )),
                        1,
                    ),
                    (Box::new(JumpOnBed::new(SPEED_MODIFIER)), 1),
                    (
                        Box::new(DoNothing::new(DO_NOTHING_IDLE.0, DO_NOTHING_IDLE.1)),
                        1,
                    ),
                ])),
            ),
            (3, Box::new(GiveGiftToHero::new(GIFT_TIME_TO_RUN))),
            (
                3,
                Box::new(SetLookAndInteract::create(
                    &vanilla_entities::PLAYER,
                    LOOK_AND_INTERACT_RANGE,
                )),
            ),
            (
                3,
                Box::new(ShowTradesToPlayer::new(
                    SHOW_TRADES_MIN_DURATION,
                    SHOW_TRADES_MAX_DURATION,
                )),
            ),
            (3, Self::trade_with_villager_gate()),
            (
                3,
                Box::new(GateBehavior::new(
                    Vec::new(),
                    vec![memory::BREED_TARGET.key()],
                    OrderPolicy::Ordered,
                    RunningPolicy::RunOne,
                    vec![(Box::new(VillagerMakeLove::new()), 1)],
                )),
            ),
            Self::full_look_behavior(),
            (99, Box::new(UpdateActivityFromSchedule::create())),
        ]
    }

    /// Vanilla `getPanicPackage`.
    fn panic_package() -> Behaviors {
        let runaway_speed = SPEED_MODIFIER * RUNAWAY_SPEED_FACTOR;
        vec![
            (0, Box::new(VillagerCalmDown::create())),
            (
                1,
                Box::new(SetWalkTargetAwayFrom::entity(
                    &memory::NEAREST_HOSTILE,
                    runaway_speed,
                    RUNAWAY_DISTANCE,
                    false,
                )),
            ),
            (
                1,
                Box::new(SetWalkTargetAwayFrom::entity(
                    &memory::HURT_BY_ENTITY,
                    runaway_speed,
                    RUNAWAY_DISTANCE,
                    false,
                )),
            ),
            (
                3,
                Box::new(VillageBoundRandomStroll::create_within(
                    runaway_speed,
                    PANIC_STROLL_RANGE,
                    PANIC_STROLL_RANGE,
                )),
            ),
            Self::minimal_look_behavior(),
        ]
    }

    /// Vanilla `getPreRaidPackage`.
    fn pre_raid_package() -> Behaviors {
        let speed = SPEED_MODIFIER * RUNAWAY_SPEED_FACTOR;
        vec![
            (0, Box::new(RingBell::create())),
            (
                0,
                Box::new(TriggerGate::trigger_one_shuffled(vec![
                    (
                        Box::new(SetWalkTargetFromBlockMemory::create(
                            &memory::MEETING_POINT,
                            speed,
                            PRE_RAID_MEETING_CLOSE_ENOUGH,
                            PRE_RAID_MEETING_TOO_FAR,
                            MEETING_TOO_LONG_UNREACHABLE,
                            VillagerEntity::release_poi,
                        )),
                        6,
                    ),
                    (Box::new(VillageBoundRandomStroll::create(speed)), 2),
                ])),
            ),
            Self::minimal_look_behavior(),
            (99, Box::new(ResetRaidStatus::create())),
        ]
    }

    /// Vanilla `getRaidPackage`: out under the sky or roaming while the raid lasts,
    /// hiding while it is fought, cheering a won one.
    fn raid_package() -> Behaviors {
        vec![
            (
                0,
                Box::new(BehaviorBuilder::trigger_if_then(
                    raid_exists_and_not_victory,
                    TriggerGate::trigger_one_shuffled(vec![
                        (
                            Box::new(MoveToSkySeeingSpot::create(SPEED_MODIFIER)),
                            RAID_SKY_SPOT_WEIGHT,
                        ),
                        (
                            Box::new(VillageBoundRandomStroll::create(
                                SPEED_MODIFIER * RAID_STROLL_SPEED_FACTOR,
                            )),
                            RAID_STROLL_WEIGHT,
                        ),
                    ]),
                )),
            ),
            (
                0,
                Box::new(CelebrateVillagersSurvivedRaid::create(
                    RAID_CELEBRATION_TICKS,
                    RAID_CELEBRATION_TICKS,
                )),
            ),
            (
                2,
                Box::new(BehaviorBuilder::trigger_if_then(
                    raid_exists_and_active,
                    LocateHidingPlace::create(
                        RAID_HIDING_PLACE_RADIUS,
                        SPEED_MODIFIER * RAID_HIDE_SPEED_FACTOR,
                        RAID_HIDING_PLACE_CLOSE_ENOUGH,
                    ),
                )),
            ),
            Self::minimal_look_behavior(),
            (99, Box::new(ResetRaidStatus::create())),
        ]
    }

    /// Vanilla `getHidePackage`.
    fn hide_package() -> Behaviors {
        vec![
            (
                0,
                Box::new(SetHiddenState::create(HIDE_SECONDS, HIDE_CLOSE_ENOUGH)),
            ),
            (
                1,
                Box::new(LocateHidingPlace::create(
                    HIDING_PLACE_RADIUS,
                    SPEED_MODIFIER * HIDE_SPEED_FACTOR,
                    HIDING_PLACE_CLOSE_ENOUGH,
                )),
            ),
            Self::minimal_look_behavior(),
        ]
    }

    fn interact_with(entity_type: EntityTypeRef) -> Box<dyn BehaviorControl<VillagerEntity>> {
        Box::new(InteractWith::of(
            entity_type,
            INTERACT_RANGE,
            &memory::INTERACTION_TARGET,
            SPEED_MODIFIER,
            INTERACT_STOP_DISTANCE,
        ))
    }

    /// The meet and idle packages' `GateBehavior` over `TradeWithVillager`.
    fn trade_with_villager_gate() -> Box<dyn BehaviorControl<VillagerEntity>> {
        Box::new(GateBehavior::new(
            Vec::new(),
            vec![memory::INTERACTION_TARGET.key()],
            OrderPolicy::Ordered,
            RunningPolicy::RunOne,
            vec![(Box::new(TradeWithVillager::new()), 1)],
        ))
    }

    /// Vanilla `getFullLookBehavior`.
    fn full_look_behavior() -> (i32, Box<dyn BehaviorControl<VillagerEntity>>) {
        let by_category = |category: MobCategory| -> Box<dyn BehaviorControl<VillagerEntity>> {
            Box::new(SetEntityLookTarget::create_matching(
                move |entity| entity.entity_type().mob_category == category,
                LOOK_RANGE,
            ))
        };
        (
            5,
            Box::new(GateBehavior::run_one(vec![
                (
                    Box::new(SetEntityLookTarget::create_for_type(
                        &vanilla_entities::CAT,
                        LOOK_RANGE,
                    )),
                    8,
                ),
                (
                    Box::new(SetEntityLookTarget::create_for_type(
                        &vanilla_entities::VILLAGER,
                        LOOK_RANGE,
                    )),
                    2,
                ),
                (
                    Box::new(SetEntityLookTarget::create_for_type(
                        &vanilla_entities::PLAYER,
                        LOOK_RANGE,
                    )),
                    2,
                ),
                (by_category(MobCategory::Creature), 1),
                (by_category(MobCategory::WaterCreature), 1),
                (by_category(MobCategory::Axolotls), 1),
                (by_category(MobCategory::UndergroundWaterCreature), 1),
                (by_category(MobCategory::WaterAmbient), 1),
                (by_category(MobCategory::Monster), 1),
                (
                    Box::new(DoNothing::new(DO_NOTHING_IDLE.0, DO_NOTHING_IDLE.1)),
                    2,
                ),
            ])),
        )
    }

    /// Vanilla `getMinimalLookBehavior`.
    fn minimal_look_behavior() -> (i32, Box<dyn BehaviorControl<VillagerEntity>>) {
        (
            5,
            Box::new(GateBehavior::run_one(vec![
                (
                    Box::new(SetEntityLookTarget::create_for_type(
                        &vanilla_entities::VILLAGER,
                        LOOK_RANGE,
                    )),
                    2,
                ),
                (
                    Box::new(SetEntityLookTarget::create_for_type(
                        &vanilla_entities::PLAYER,
                        LOOK_RANGE,
                    )),
                    2,
                ),
                (
                    Box::new(DoNothing::new(DO_NOTHING_IDLE.0, DO_NOTHING_IDLE.1)),
                    8,
                ),
            ])),
        )
    }
}
