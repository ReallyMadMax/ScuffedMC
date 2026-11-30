//! Vanilla `AcquirePoi`.

use rustc_hash::FxHashMap;
use steel_registry::poi::PoiTypeRef;
use steel_registry::{REGISTRY, RegistryExt as _};
use steel_utils::entity_events::EntityStatus;
use steel_utils::{BlockPos, GlobalPos};

use super::{BehaviorBuilder, BehaviorContext, BehaviorControl, absent};
use crate::entity::PathfinderMob;
use crate::entity::ai::brain::memory::MemoryModuleType;
use crate::entity::ai::path::Path;
use crate::entity::mob::block_pos_distance_sqr;
use crate::poi::{OccupationStatus, PointOfInterestStorage};
use crate::world::World;

/// Vanilla `batchSize`: how many of the nearest POIs one search tries.
const BATCH_SIZE: usize = 5;
/// Vanilla `rate`: ticks between searches, plus up to as many again of jitter.
const RATE: i64 = 20;
/// Vanilla `findPathToPois` reaches a POI from at least this many blocks away.
const MIN_POI_REACH_RANGE: i32 = 1;
/// Vanilla's radius, in blocks, of the `take` around the reached POI.
const TAKE_RADIUS: i32 = 1;

/// Claims a POI ticket and remembers where (vanilla `AcquirePoi`).
///
/// Vanilla's POI type predicate tests only the type; Steel's also receives the body so
/// one behavior can follow a body whose wanted POI changes, such as a villager's job
/// site after a profession change.
pub struct AcquirePoi;

impl AcquirePoi {
    /// Vanilla `AcquirePoi.SCAN_RANGE`: how far, in blocks, POIs are searched for.
    pub const SCAN_RANGE: i32 = 48;

    /// Claims a POI `poi_type` accepts into `memory_to_acquire` while it is empty,
    /// skipping babies when `only_if_adult`, and broadcasts `on_poi_acquisition_event`
    /// once claimed.
    pub fn create<E: PathfinderMob>(
        poi_type: impl Fn(&E, PoiTypeRef) -> bool + Send + Sync,
        memory_to_acquire: &'static MemoryModuleType<GlobalPos>,
        only_if_adult: bool,
        on_poi_acquisition_event: Option<EntityStatus>,
    ) -> impl BehaviorControl<E> {
        Self::create_if_valid(
            poi_type,
            memory_to_acquire,
            only_if_adult,
            on_poi_acquisition_event,
            |_, _| true,
        )
    }

    /// Like [`Self::create`], only claiming POIs `valid_poi` accepts.
    pub fn create_if_valid<E: PathfinderMob>(
        poi_type: impl Fn(&E, PoiTypeRef) -> bool + Send + Sync,
        memory_to_acquire: &'static MemoryModuleType<GlobalPos>,
        only_if_adult: bool,
        on_poi_acquisition_event: Option<EntityStatus>,
        valid_poi: impl Fn(&World, BlockPos) -> bool + Send + Sync,
    ) -> impl BehaviorControl<E> {
        Self::create_with_memory_to_validate(
            poi_type,
            memory_to_acquire,
            memory_to_acquire,
            only_if_adult,
            on_poi_acquisition_event,
            valid_poi,
        )
    }

    /// Like [`Self::create_if_valid`], also waiting for `memory_to_validate` to be empty,
    /// as job sites are sought into `POTENTIAL_JOB_SITE` while no `JOB_SITE` is held.
    ///
    /// Vanilla returns the plain behavior when both memories are the same; requiring
    /// one memory to be absent twice is the same condition.
    pub fn create_with_memory_to_validate<E: PathfinderMob>(
        poi_type: impl Fn(&E, PoiTypeRef) -> bool + Send + Sync,
        memory_to_validate: &'static MemoryModuleType<GlobalPos>,
        memory_to_acquire: &'static MemoryModuleType<GlobalPos>,
        only_if_adult: bool,
        on_poi_acquisition_event: Option<EntityStatus>,
        valid_poi: impl Fn(&World, BlockPos) -> bool + Send + Sync,
    ) -> impl BehaviorControl<E> {
        let mut next_scheduled_start: i64 = 0;
        let mut batch_cache: FxHashMap<BlockPos, JitteredLinearRetry> = FxHashMap::default();
        BehaviorBuilder::create(
            (absent(memory_to_validate), absent(memory_to_acquire)),
            move |ctx: &BehaviorContext<'_, E>, (_to_validate, to_acquire)| {
                let body = ctx.body;
                if only_if_adult && body.is_baby() {
                    return false;
                }

                let timestamp = ctx.game_time;
                if next_scheduled_start == 0 {
                    next_scheduled_start = timestamp + rand::random_range(0..RATE);
                    return false;
                }
                if timestamp < next_scheduled_start {
                    return false;
                }
                next_scheduled_start = timestamp + RATE + rand::random_range(0..RATE);

                batch_cache.retain(|_, retry| retry.is_still_valid(timestamp));
                let matches_type = |type_id: usize| {
                    REGISTRY
                        .poi_types
                        .by_id(type_id)
                        .is_some_and(|poi| poi_type(body, poi))
                };
                let center = body.block_position();
                let mut poi_positions = ctx.world.poi_storage.lock().get_in_range(
                    &matches_type,
                    center,
                    Self::SCAN_RANGE,
                    OccupationStatus::Free,
                );
                poi_positions.retain(|&(pos, _)| {
                    let Some(retry_marker) = batch_cache.get_mut(&pos) else {
                        return true;
                    };
                    if !retry_marker.should_retry(timestamp) {
                        return false;
                    }
                    retry_marker.mark_attempt(timestamp);
                    true
                });
                poi_positions.sort_by(|&(a, _), &(b, _)| {
                    block_pos_distance_sqr(a, center).total_cmp(&block_pos_distance_sqr(b, center))
                });
                poi_positions.truncate(BATCH_SIZE);
                poi_positions.retain(|&(pos, _)| valid_poi(ctx.world, pos));

                let Some(path) =
                    Self::find_path_to_pois(body, &poi_positions).filter(Path::can_reach)
                else {
                    for &(pos, _) in &poi_positions {
                        batch_cache
                            .entry(pos)
                            .or_insert_with(|| JitteredLinearRetry::new(timestamp));
                    }
                    return true;
                };

                let target_pos = path.target();
                {
                    let mut storage = ctx.world.poi_storage.lock();
                    if storage.get_type(target_pos).is_none() {
                        return true;
                    }
                    take(
                        &mut storage,
                        &matches_type,
                        |pos| pos == target_pos,
                        target_pos,
                        TAKE_RADIUS,
                    );
                }
                to_acquire.set(
                    ctx.brain(),
                    GlobalPos::new(ctx.world.key.clone(), target_pos),
                );
                if let Some(event) = on_poi_acquisition_event {
                    body.broadcast_entity_event(event);
                }
                batch_cache.clear();
                // Vanilla's `debugSynchronizers().updatePoi` only feeds debug renderers.
                true
            },
        )
    }

    /// A path to whichever of `pois`, `(position, POI type id)` pairs as POI storage
    /// queries return them, is nearest, ending within the largest valid range of their
    /// types.
    #[must_use]
    pub fn find_path_to_pois(
        body: &(impl PathfinderMob + ?Sized),
        pois: &[(BlockPos, usize)],
    ) -> Option<Path> {
        if pois.is_empty() {
            return None;
        }

        let max_range = pois
            .iter()
            .filter_map(|&(_, type_id)| REGISTRY.poi_types.by_id(type_id))
            .map(|poi_type| poi_type.search_distance as i32)
            .fold(MIN_POI_REACH_RANGE, i32::max);
        let targets: Vec<BlockPos> = pois.iter().map(|&(pos, _)| pos).collect();
        body.create_path_to_targets(&body.level()?, &targets, max_range)
    }
}

/// Vanilla `PoiManager.take`: claims a ticket of the first free POI within `radius` of
/// `center` whose type and position match, returning where.
fn take(
    storage: &mut PointOfInterestStorage,
    poi_type: &impl Fn(usize) -> bool,
    filter: impl Fn(BlockPos) -> bool,
    center: BlockPos,
    radius: i32,
) -> Option<BlockPos> {
    let (pos, _) = storage
        .get_in_range(poi_type, center, radius, OccupationStatus::Free)
        .into_iter()
        .find(|&(pos, _)| filter(pos))?;
    storage.reserve_ticket(pos).then_some(pos)
}

/// Backs off from a POI no path reached, retrying at linearly growing, jittered
/// intervals (vanilla `AcquirePoi.JitteredLinearRetry`).
struct JitteredLinearRetry {
    previous_attempt_timestamp: i64,
    next_scheduled_attempt_timestamp: i64,
    current_delay: i32,
}

impl JitteredLinearRetry {
    /// The least each failed attempt adds to the delay, in ticks.
    const MIN_INTERVAL_INCREASE: i32 = 40;
    /// The delay grows by less than this per failed attempt, in ticks.
    const MAX_INTERVAL_INCREASE: i32 = 80;
    /// The longest delay, in ticks; a marker untried this long is dropped.
    const MAX_RETRY_PATHFINDING_INTERVAL: i32 = 400;

    fn new(first_attempt_timestamp: i64) -> Self {
        let mut retry = Self {
            previous_attempt_timestamp: 0,
            next_scheduled_attempt_timestamp: 0,
            current_delay: 0,
        };
        retry.mark_attempt(first_attempt_timestamp);
        retry
    }

    fn mark_attempt(&mut self, timestamp: i64) {
        self.previous_attempt_timestamp = timestamp;
        let suggested_delay = self.current_delay
            + rand::random_range(Self::MIN_INTERVAL_INCREASE..Self::MAX_INTERVAL_INCREASE);
        self.current_delay = suggested_delay.min(Self::MAX_RETRY_PATHFINDING_INTERVAL);
        self.next_scheduled_attempt_timestamp = timestamp + i64::from(self.current_delay);
    }

    fn is_still_valid(&self, timestamp: i64) -> bool {
        timestamp - self.previous_attempt_timestamp
            < i64::from(Self::MAX_RETRY_PATHFINDING_INTERVAL)
    }

    const fn should_retry(&self, timestamp: i64) -> bool {
        timestamp >= self.next_scheduled_attempt_timestamp
    }
}

#[cfg(test)]
mod tests {
    use steel_registry::poi::PoiTypeRef;
    use steel_registry::vanilla_blocks;
    use steel_registry::vanilla_poi_types;
    use steel_utils::BlockPos;

    use super::super::poi_walk_test_fixture::{
        FLOOR_Y, Fixture, TICK_LIMIT, memories_only, on_floor,
    };
    use super::{AcquirePoi, JitteredLinearRetry};
    use crate::entity::AgeableMob as _;
    use crate::entity::ai::brain::BrainProvider;
    use crate::entity::ai::brain::memory::{self, MemoryKey};
    use crate::entity::entities::GoatEntity;

    static MEMORIES: [MemoryKey; 4] = [
        memory::HOME.key(),
        memory::MEETING_POINT.key(),
        memory::JOB_SITE.key(),
        memory::POTENTIAL_JOB_SITE.key(),
    ];
    static PROVIDER: BrainProvider<GoatEntity> = memories_only(&MEMORIES);
    /// Ten blocks east of the goat.
    const BED: BlockPos = BlockPos::new(12, FLOOR_Y + 1, 8);

    fn fixture(key: &'static str) -> Fixture {
        Fixture::new(key, &PROVIDER, 0..=0, on_floor(2.5, 8.5))
    }

    fn is_home(_body: &GoatEntity, poi_type: PoiTypeRef) -> bool {
        poi_type == &vanilla_poi_types::HOME
    }

    fn is_meeting(_body: &GoatEntity, poi_type: PoiTypeRef) -> bool {
        poi_type == &vanilla_poi_types::MEETING
    }

    #[test]
    fn claims_a_ticket_of_a_reachable_poi() {
        let fixture = fixture("acquire_poi_claims");
        fixture.add_poi(BED, &vanilla_poi_types::HOME);
        let mut behavior = AcquirePoi::create(is_home, &memory::HOME, false, None);

        fixture.run_until_started(&mut behavior);

        assert_eq!(
            fixture.brain().get_memory(&memory::HOME),
            Some(fixture.here(BED))
        );
        assert!(
            fixture.world().poi_storage.lock().is_occupied(BED),
            "the bed's only ticket is taken"
        );
    }

    #[test]
    fn searches_within_a_second_of_asking_then_every_one_to_two_seconds() {
        let fixture = fixture("acquire_poi_rate");
        let mut behavior = AcquirePoi::create(is_home, &memory::HOME, false, None);

        assert!(
            !fixture.try_start(&mut behavior),
            "the first call only schedules a search"
        );
        let scheduled_at = fixture.game_time();
        let first = fixture.run_until_started(&mut behavior);
        let second = fixture.run_until_started(&mut behavior);

        assert!(
            (1..20).contains(&(first - scheduled_at)),
            "{first} after {scheduled_at}"
        );
        assert!(
            (20..40).contains(&(second - first)),
            "{second} after {first}"
        );
    }

    #[test]
    fn only_adults_claim_when_asked_to() {
        let fixture = fixture("acquire_poi_adults");
        fixture.goat.set_age(fixture.goat.get_baby_start_age());
        let bell = BlockPos::new(8, FLOOR_Y + 1, 8);
        fixture.add_poi(bell, &vanilla_poi_types::MEETING);
        let mut adults_only = AcquirePoi::create(is_meeting, &memory::MEETING_POINT, true, None);
        for _ in 0..TICK_LIMIT / 10 {
            assert!(!fixture.try_start(&mut adults_only));
        }

        let mut anyone = AcquirePoi::create(is_meeting, &memory::MEETING_POINT, false, None);
        fixture.run_until_started(&mut anyone);

        assert_eq!(
            fixture.brain().get_memory(&memory::MEETING_POINT),
            Some(fixture.here(bell))
        );
    }

    #[test]
    fn pois_failing_the_validity_check_are_left_alone() {
        let fixture = fixture("acquire_poi_invalid");
        fixture.add_poi(BED, &vanilla_poi_types::HOME);
        let mut behavior =
            AcquirePoi::create_if_valid(is_home, &memory::HOME, false, None, |_, _| false);

        fixture.run_until_started(&mut behavior);

        assert!(!fixture.brain().has_memory_value(&memory::HOME));
        assert!(!fixture.world().poi_storage.lock().is_occupied(BED));
    }

    #[test]
    fn a_job_site_is_only_sought_while_none_is_held() {
        let fixture = fixture("acquire_poi_job_site");
        let lectern = BlockPos::new(12, FLOOR_Y + 1, 4);
        fixture.add_poi(lectern, &vanilla_poi_types::LIBRARIAN);
        // Nearer, but not a type this body accepts.
        fixture.add_poi(
            BlockPos::new(6, FLOOR_Y + 1, 8),
            &vanilla_poi_types::ARMORER,
        );
        fixture
            .brain()
            .set_memory(&memory::JOB_SITE, fixture.here(BED));
        let mut behavior = AcquirePoi::create_with_memory_to_validate(
            |_body: &GoatEntity, poi_type| poi_type == &vanilla_poi_types::LIBRARIAN,
            &memory::JOB_SITE,
            &memory::POTENTIAL_JOB_SITE,
            true,
            None,
            |_, _| true,
        );
        for _ in 0..TICK_LIMIT / 10 {
            assert!(!fixture.try_start(&mut behavior), "a job site is held");
        }

        fixture.brain().erase_memory(&memory::JOB_SITE);
        fixture.run_until_started(&mut behavior);

        assert_eq!(
            fixture.brain().get_memory(&memory::POTENTIAL_JOB_SITE),
            Some(fixture.here(lectern))
        );
        assert!(!fixture.brain().has_memory_value(&memory::JOB_SITE));
    }

    #[test]
    fn an_unreachable_poi_is_retried_only_after_backing_off() {
        let fixture = fixture("acquire_poi_back_off");
        fixture.add_poi(BED, &vanilla_poi_types::HOME);
        let walls: Vec<BlockPos> = [BED.west(), BED.east(), BED.north(), BED.south()]
            .into_iter()
            .flat_map(|pos| [pos, pos.above()])
            .collect();
        for &wall in &walls {
            fixture.set_block(wall, vanilla_blocks::STONE.default_state());
        }
        let mut behavior = AcquirePoi::create(is_home, &memory::HOME, false, None);
        let failed_at = fixture.run_until_started(&mut behavior);
        assert!(
            !fixture.brain().has_memory_value(&memory::HOME),
            "the walled-in bed is out of reach"
        );

        for &wall in &walls {
            fixture.set_block(wall, vanilla_blocks::AIR.default_state());
        }
        let acquired_at = (0..TICK_LIMIT)
            .find_map(|_| {
                fixture.try_start(&mut behavior);
                fixture
                    .brain()
                    .has_memory_value(&memory::HOME)
                    .then(|| fixture.game_time())
            })
            .expect("the bed is claimed once retried");

        assert!(
            acquired_at - failed_at >= i64::from(JitteredLinearRetry::MIN_INTERVAL_INCREASE),
            "retried {} ticks after failing",
            acquired_at - failed_at
        );
    }

    #[test]
    fn retry_delays_grow_by_two_to_four_seconds_up_to_twenty_seconds() {
        let min_increase = i64::from(JitteredLinearRetry::MIN_INTERVAL_INCREASE);
        let max_increase = i64::from(JitteredLinearRetry::MAX_INTERVAL_INCREASE);
        let max_delay = i64::from(JitteredLinearRetry::MAX_RETRY_PATHFINDING_INTERVAL);
        let mut retry = JitteredLinearRetry::new(0);
        let mut timestamp = 0;
        let mut previous_delay = 0;
        for _ in 0..20 {
            let delay = retry.next_scheduled_attempt_timestamp - timestamp;
            let shortest = (previous_delay + min_increase).min(max_delay);
            let longest = (previous_delay + max_increase - 1).min(max_delay);
            assert!(
                (shortest..=longest).contains(&delay),
                "{delay} after {previous_delay}"
            );
            assert!(!retry.should_retry(timestamp + delay - 1));
            assert!(retry.should_retry(timestamp + delay));
            assert!(retry.is_still_valid(timestamp + max_delay - 1));
            assert!(!retry.is_still_valid(timestamp + max_delay));
            previous_delay = delay;
            timestamp += delay;
            retry.mark_attempt(timestamp);
        }
        assert_eq!(previous_delay, max_delay, "the delay is capped");
    }
}
