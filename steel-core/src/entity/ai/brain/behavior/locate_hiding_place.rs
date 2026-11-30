//! Vanilla `LocateHidingPlace`.

use rand::seq::IndexedRandom as _;
use steel_registry::{RegistryEntry as _, vanilla_poi_types};
use steel_utils::{BlockPos, GlobalPos};

use super::{BehaviorBuilder, BehaviorContext, BehaviorControl, absent, registered};
use crate::entity::LivingEntity;
use crate::entity::ai::brain::memory::{self, WalkTarget};
use crate::poi::{OccupationStatus, PointOfInterestStorage};

/// Finds a home to hide in and walks there (vanilla `LocateHidingPlace`).
pub struct LocateHidingPlace;

impl LocateHidingPlace {
    /// Hides in a home POI within `close_enough_dist` blocks, else a random one within
    /// `radius` blocks, else the remembered `HOME`, walking there at `speed_modifier`
    /// until within `close_enough_dist` blocks. Choosing one drops the body's path,
    /// look, breeding and interaction targets.
    pub fn create<E: LivingEntity>(
        radius: i32,
        speed_modifier: f32,
        close_enough_dist: i32,
    ) -> impl BehaviorControl<E> {
        BehaviorBuilder::create(
            (
                absent(&memory::WALK_TARGET),
                registered(&memory::HOME),
                registered(&memory::HIDING_PLACE),
                registered(&memory::PATH),
                registered(&memory::LOOK_TARGET),
                registered(&memory::BREED_TARGET),
                registered(&memory::INTERACTION_TARGET),
            ),
            move |ctx: &BehaviorContext<'_, E>,
                  (
                walk_target,
                home,
                hiding_place,
                path,
                look_target,
                breed_target,
                interaction_target,
            )| {
                let body = ctx.body;
                let body_pos = body.block_position();
                let close_enough = f64::from(close_enough_dist);
                let found = {
                    let storage = ctx.world.poi_storage.lock();
                    find(
                        &storage,
                        &is_home,
                        body_pos,
                        close_enough_dist + 1,
                        OccupationStatus::Any,
                    )
                    .filter(|pos| pos.closer_to_center_than(body.position(), close_enough))
                    .or_else(|| {
                        get_random(&storage, &is_home, OccupationStatus::Any, body_pos, radius)
                    })
                };
                // Vanilla falls back to the home's position whatever its dimension.
                let Some(pos) = found.or_else(|| home.try_get().map(|home| home.pos)) else {
                    return true;
                };

                let brain = ctx.brain();
                path.erase(brain);
                look_target.erase(brain);
                breed_target.erase(brain);
                interaction_target.erase(brain);
                hiding_place.set(brain, GlobalPos::new(ctx.world.key.clone(), pos));
                if !pos.closer_to_center_than(body.position(), close_enough) {
                    walk_target.set(
                        brain,
                        WalkTarget::to_block(pos, speed_modifier, close_enough_dist),
                    );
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

/// Vanilla `PoiManager.find` accepting any position: the first matching POI within
/// `radius` of `center`.
fn find(
    storage: &PointOfInterestStorage,
    poi_type: &impl Fn(usize) -> bool,
    center: BlockPos,
    radius: i32,
    occupancy: OccupationStatus,
) -> Option<BlockPos> {
    storage
        .get_in_range(poi_type, center, radius, occupancy)
        .first()
        .map(|&(pos, _)| pos)
}

/// Vanilla `PoiManager.getRandom` accepting any position: a random matching POI within
/// `radius` of `center`.
fn get_random(
    storage: &PointOfInterestStorage,
    poi_type: &impl Fn(usize) -> bool,
    occupancy: OccupationStatus,
    center: BlockPos,
    radius: i32,
) -> Option<BlockPos> {
    storage
        .get_in_range(poi_type, center, radius, occupancy)
        .choose(&mut rand::rng())
        .map(|&(pos, _)| pos)
}

#[cfg(test)]
mod tests {
    use steel_registry::vanilla_poi_types;
    use steel_utils::{BlockPos, GlobalPos, Identifier};

    use super::super::BlockPosTracker;
    use super::super::poi_walk_test_fixture::{FLOOR_Y, Fixture, memories_only, on_floor};
    use super::LocateHidingPlace;
    use crate::entity::ai::brain::BrainProvider;
    use crate::entity::ai::brain::behavior::BehaviorControl;
    use crate::entity::ai::brain::memory::{self, MemoryKey};
    use crate::entity::entities::GoatEntity;

    static MEMORIES: [MemoryKey; 7] = [
        memory::WALK_TARGET.key(),
        memory::HOME.key(),
        memory::HIDING_PLACE.key(),
        memory::PATH.key(),
        memory::LOOK_TARGET.key(),
        memory::BREED_TARGET.key(),
        memory::INTERACTION_TARGET.key(),
    ];
    static PROVIDER: BrainProvider<GoatEntity> = memories_only(&MEMORIES);
    const RADIUS: i32 = 32;
    const SPEED: f32 = 0.875;
    const CLOSE_ENOUGH: i32 = 2;

    fn fixture(key: &'static str) -> Fixture {
        let fixture = Fixture::new(key, &PROVIDER, 0..=0, on_floor(2.5, 8.5));
        fixture.brain().set_memory(
            &memory::LOOK_TARGET,
            BlockPosTracker::new(BlockPos::new(0, FLOOR_Y + 1, 0)).into(),
        );
        fixture
    }

    fn behavior() -> impl BehaviorControl<GoatEntity> {
        LocateHidingPlace::create(RADIUS, SPEED, CLOSE_ENOUGH)
    }

    fn walk_target_block(fixture: &Fixture) -> Option<BlockPos> {
        fixture
            .brain()
            .get_memory(&memory::WALK_TARGET)
            .map(|target| {
                assert_eq!(target.close_enough_dist(), CLOSE_ENOUGH);
                target.target().current_block_position()
            })
    }

    #[test]
    fn hides_in_a_home_within_reach_without_walking() {
        let fixture = fixture("hiding_place_beside");
        let bed = BlockPos::new(3, FLOOR_Y + 1, 9);
        fixture.add_poi(bed, &vanilla_poi_types::HOME);

        assert!(fixture.try_start(&mut behavior()));

        assert_eq!(
            fixture.brain().get_memory(&memory::HIDING_PLACE),
            Some(fixture.here(bed))
        );
        assert_eq!(walk_target_block(&fixture), None);
        assert!(!fixture.brain().has_memory_value(&memory::LOOK_TARGET));
    }

    #[test]
    fn walks_to_a_home_further_away() {
        let fixture = fixture("hiding_place_walks");
        let bed = BlockPos::new(14, FLOOR_Y + 1, 12);
        fixture.add_poi(bed, &vanilla_poi_types::HOME);

        assert!(fixture.try_start(&mut behavior()));

        assert_eq!(
            fixture.brain().get_memory(&memory::HIDING_PLACE),
            Some(fixture.here(bed))
        );
        assert_eq!(walk_target_block(&fixture), Some(bed));
        assert!(!fixture.brain().has_memory_value(&memory::LOOK_TARGET));
    }

    #[test]
    fn falls_back_to_its_own_home_out_of_range() {
        let fixture = fixture("hiding_place_own_home");
        let home = BlockPos::new(200, FLOOR_Y + 1, 8);
        // Vanilla keeps only the position, hiding in this dimension.
        fixture.brain().set_memory(
            &memory::HOME,
            GlobalPos::new(Identifier::vanilla_static("the_nether"), home),
        );

        assert!(fixture.try_start(&mut behavior()));

        assert_eq!(
            fixture.brain().get_memory(&memory::HIDING_PLACE),
            Some(fixture.here(home))
        );
        assert_eq!(walk_target_block(&fixture), Some(home));
    }

    #[test]
    fn stays_put_with_nowhere_to_hide() {
        let fixture = fixture("hiding_place_none");

        assert!(fixture.try_start(&mut behavior()));

        assert!(!fixture.brain().has_memory_value(&memory::HIDING_PLACE));
        assert!(fixture.brain().has_memory_value(&memory::LOOK_TARGET));
    }
}
