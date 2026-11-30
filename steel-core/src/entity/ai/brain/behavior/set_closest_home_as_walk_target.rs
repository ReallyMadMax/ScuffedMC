//! Vanilla `SetClosestHomeAsWalkTarget`.

use rustc_hash::FxHashMap;
use steel_registry::{RegistryEntry as _, vanilla_poi_types};
use steel_utils::BlockPos;

use super::{AcquirePoi, BehaviorBuilder, BehaviorContext, BehaviorControl, absent};
use crate::entity::PathfinderMob;
use crate::entity::ai::brain::memory::{self, WalkTarget};
use crate::entity::ai::path::Path;
use crate::entity::mob::block_pos_distance_sqr;
use crate::poi::{OccupationStatus, PointOfInterestStorage};

/// Vanilla `CACHE_TIMEOUT`: ticks a tried home stays skipped, counted from its search.
const CACHE_TIMEOUT: i64 = 40;
/// Vanilla `BATCH_SIZE`: one search tries fewer homes than this.
const BATCH_SIZE: i32 = 5;
/// Vanilla `RATE`: ticks between searches, plus up to as many again of jitter.
const RATE: i64 = 20;
/// Vanilla `OK_DISTANCE_SQR`: a home this close, in squared blocks, needs no walk.
const OK_DISTANCE_SQR: f64 = 4.0;
/// How far, in blocks, homes are searched for (vanilla's literal `48`).
const SEARCH_RADIUS: i32 = 48;
/// How close, in blocks, the walk to a home counts as arrived.
const HOME_CLOSE_ENOUGH_DIST: i32 = 1;

/// Walks a homeless body to the nearest bed it can reach (vanilla
/// `SetClosestHomeAsWalkTarget`).
pub struct SetClosestHomeAsWalkTarget;

impl SetClosestHomeAsWalkTarget {
    /// Walks to a reachable home POI at `speed_modifier` while no `HOME` is
    /// remembered, searching at most every one to two seconds.
    pub fn create<E: PathfinderMob>(speed_modifier: f32) -> impl BehaviorControl<E> {
        let mut batch_cache: FxHashMap<BlockPos, i64> = FxHashMap::default();
        let mut last_update: i64 = 0;
        BehaviorBuilder::create(
            (absent(&memory::WALK_TARGET), absent(&memory::HOME)),
            move |ctx: &BehaviorContext<'_, E>, (walk_target, _home)| {
                if ctx.game_time - last_update < RATE {
                    return false;
                }

                let body_pos = ctx.body.block_position();
                let closest = find_closest(
                    &ctx.world.poi_storage.lock(),
                    &is_home,
                    body_pos,
                    SEARCH_RADIUS,
                    OccupationStatus::Any,
                );
                let Some(closest) = closest else {
                    return false;
                };
                if block_pos_distance_sqr(closest, body_pos) <= OK_DISTANCE_SQR {
                    return false;
                }

                let mut tried_count = 0;
                last_update = ctx.game_time + rand::random_range(0..RATE);
                let mut pois = ctx.world.poi_storage.lock().get_in_range(
                    &is_home,
                    body_pos,
                    SEARCH_RADIUS,
                    OccupationStatus::Any,
                );
                pois.retain(|&(pos, _)| {
                    if batch_cache.contains_key(&pos) {
                        return false;
                    }
                    tried_count += 1;
                    if tried_count >= BATCH_SIZE {
                        return false;
                    }
                    batch_cache.insert(pos, last_update + CACHE_TIMEOUT);
                    true
                });

                if let Some(path) =
                    AcquirePoi::find_path_to_pois(ctx.body, &pois).filter(Path::can_reach)
                {
                    let target_pos = path.target();
                    if ctx.world.poi_storage.lock().get_type(target_pos).is_some() {
                        walk_target.set(
                            ctx.brain(),
                            WalkTarget::to_block(
                                target_pos,
                                speed_modifier,
                                HOME_CLOSE_ENOUGH_DIST,
                            ),
                        );
                        // Vanilla's `debugSynchronizers().updatePoi` only feeds debug
                        // renderers.
                    }
                } else if tried_count < BATCH_SIZE {
                    batch_cache.retain(|_, &mut expiry| expiry >= last_update);
                }
                true
            },
        )
    }
}

/// Vanilla `PoiTypes.HOME` predicate.
fn is_home(type_id: usize) -> bool {
    type_id == vanilla_poi_types::HOME.id()
}

/// Vanilla `PoiManager.findClosest`: the matching POI within `radius` of `center` nearest
/// it.
fn find_closest(
    storage: &PointOfInterestStorage,
    poi_type: &impl Fn(usize) -> bool,
    center: BlockPos,
    radius: i32,
    occupancy: OccupationStatus,
) -> Option<BlockPos> {
    storage
        .get_in_range(poi_type, center, radius, occupancy)
        .into_iter()
        .map(|(pos, _)| pos)
        .min_by(|&a, &b| {
            block_pos_distance_sqr(a, center).total_cmp(&block_pos_distance_sqr(b, center))
        })
}

#[cfg(test)]
mod tests {
    use steel_registry::vanilla_poi_types;
    use steel_utils::BlockPos;

    use super::super::poi_walk_test_fixture::{
        FLOOR_Y, Fixture, TICK_LIMIT, memories_only, on_floor,
    };
    use super::SetClosestHomeAsWalkTarget;
    use crate::entity::Entity as _;
    use crate::entity::ai::brain::BrainProvider;
    use crate::entity::ai::brain::memory::{self, MemoryKey};
    use crate::entity::entities::GoatEntity;

    static MEMORIES: [MemoryKey; 2] = [memory::WALK_TARGET.key(), memory::HOME.key()];
    static PROVIDER: BrainProvider<GoatEntity> = memories_only(&MEMORIES);
    const SPEED: f32 = 0.5;
    const NEAR_BED: BlockPos = BlockPos::new(8, FLOOR_Y + 1, 8);
    const FAR_BED: BlockPos = BlockPos::new(13, FLOOR_Y + 1, 12);

    fn fixture(key: &'static str) -> Fixture {
        let fixture = Fixture::new(key, &PROVIDER, 0..=0, on_floor(2.5, 8.5));
        fixture.add_poi(NEAR_BED, &vanilla_poi_types::HOME);
        fixture.add_poi(FAR_BED, &vanilla_poi_types::HOME);
        fixture
    }

    /// The bed walked to, taking the walk target.
    fn walked_to(fixture: &Fixture) -> Option<BlockPos> {
        let walk_target = fixture.brain().get_memory(&memory::WALK_TARGET)?;
        fixture.brain().erase_memory(&memory::WALK_TARGET);
        assert_eq!(walk_target.close_enough_dist(), 1);
        Some(walk_target.target().current_block_position())
    }

    #[test]
    fn walks_to_a_reachable_home() {
        let fixture = fixture("closest_home_walks");
        let mut behavior = SetClosestHomeAsWalkTarget::create(SPEED);

        fixture.run_until_started(&mut behavior);

        let bed = walked_to(&fixture).expect("a walk target");
        assert!([NEAR_BED, FAR_BED].contains(&bed), "{bed:?} is a bed");
    }

    #[test]
    fn searches_at_most_once_a_second() {
        let fixture = fixture("closest_home_rate");
        let mut behavior = SetClosestHomeAsWalkTarget::create(SPEED);
        let first = fixture.run_until_started(&mut behavior);
        assert!(walked_to(&fixture).is_some());

        let second = fixture.run_until_started(&mut behavior);

        assert!(
            (20..40).contains(&(second - first)),
            "{second} after {first}"
        );
    }

    #[test]
    fn homes_just_tried_are_skipped_by_the_next_search() {
        let fixture = fixture("closest_home_cache");
        let mut behavior = SetClosestHomeAsWalkTarget::create(SPEED);
        fixture.run_until_started(&mut behavior);
        assert!(walked_to(&fixture).is_some());

        fixture.run_until_started(&mut behavior);
        assert_eq!(walked_to(&fixture), None, "both beds are cached");

        let found_again = (0..TICK_LIMIT).any(|_| {
            fixture.try_start(&mut behavior);
            walked_to(&fixture).is_some()
        });
        assert!(found_again, "the cache expires");
    }

    #[test]
    fn stays_put_beside_the_closest_home() {
        let fixture = fixture("closest_home_beside");
        fixture
            .goat
            .teleport_to(on_floor(7.5, 9.5))
            .expect("the goat moves beside the bed");
        let mut behavior = SetClosestHomeAsWalkTarget::create(SPEED);

        for _ in 0..TICK_LIMIT / 10 {
            assert!(!fixture.try_start(&mut behavior));
        }
    }

    #[test]
    fn a_body_with_a_home_does_not_look_for_one() {
        let fixture = fixture("closest_home_has_home");
        fixture
            .brain()
            .set_memory(&memory::HOME, fixture.here(FAR_BED));
        let mut behavior = SetClosestHomeAsWalkTarget::create(SPEED);

        for _ in 0..TICK_LIMIT / 10 {
            assert!(!fixture.try_start(&mut behavior));
        }
    }
}
