//! Vanilla `SetWalkTargetFromBlockMemory`.

use glam::DVec3;
use steel_utils::{BlockPos, GlobalPos};

use super::{BehaviorBuilder, BehaviorContext, BehaviorControl, absent, present, registered};
use crate::entity::PathfinderMob;
use crate::entity::ai::brain::memory::{self, MemoryModuleType, WalkTarget};
use crate::entity::ai::goal::random_pos::{QUARTER_TURN_F32_RADIANS, default_random_pos_towards};

/// Vanilla `MAX_TRIES`: random steps tried towards a far block before giving it up.
const MAX_TRIES: i32 = 1000;
/// Horizontal reach, in blocks, of each random step towards a far block.
const STEP_HORIZONTAL_DISTANCE: i32 = 15;
/// Vertical reach, in blocks, of each random step towards a far block.
const STEP_VERTICAL_DISTANCE: i32 = 7;

/// Walks to a remembered block, giving it up once it stays unreachable or is in
/// another dimension (vanilla `SetWalkTargetFromBlockMemory`).
pub struct SetWalkTargetFromBlockMemory;

impl SetWalkTargetFromBlockMemory {
    /// Walks to the block `memory_type` remembers at `speed_modifier` until within
    /// `close_enough_dist` blocks, stepping towards it in random hops while it is more
    /// than `too_far_distance` blocks away. A block unreachable for more than
    /// `too_long_unreachable_duration` ticks is given up.
    ///
    /// Giving up calls `release_poi` with `memory_type` before forgetting the block:
    /// vanilla's body type is `Villager`, whose `releasePoi` frees the POI ticket.
    pub fn create<E: PathfinderMob>(
        memory_type: &'static MemoryModuleType<GlobalPos>,
        speed_modifier: f32,
        close_enough_dist: i32,
        too_far_distance: i32,
        too_long_unreachable_duration: i32,
        release_poi: impl Fn(&E, &'static MemoryModuleType<GlobalPos>) + Send + Sync,
    ) -> impl BehaviorControl<E> {
        BehaviorBuilder::create(
            (
                registered(&memory::CANT_REACH_WALK_TARGET_SINCE),
                absent(&memory::WALK_TARGET),
                present(memory_type),
            ),
            move |ctx: &BehaviorContext<'_, E>, (cant_reach_since, walk_target, memory)| {
                let brain = ctx.brain();
                let body = ctx.body;
                let give_up = || {
                    release_poi(body, memory_type);
                    memory.erase(brain);
                    cant_reach_since.set(brain, ctx.game_time);
                    true
                };

                let target_pos = memory.get();
                let reachable_lately = cant_reach_since.try_get().is_none_or(|&since| {
                    ctx.game_time - since <= i64::from(too_long_unreachable_duration)
                });
                if target_pos.dimension != ctx.world.key || !reachable_lately {
                    return give_up();
                }

                let body_pos = body.block_position();
                let distance = dist_manhattan(target_pos.pos, body_pos);
                if distance > too_far_distance {
                    let mut towards_target_pos: Option<DVec3> = None;
                    let mut tries = 0;
                    let towards_target_pos = loop {
                        if let Some(pos) = towards_target_pos
                            && dist_manhattan(BlockPos::containing(pos.x, pos.y, pos.z), body_pos)
                                <= too_far_distance
                        {
                            break pos;
                        }
                        towards_target_pos = default_random_pos_towards(
                            body,
                            STEP_HORIZONTAL_DISTANCE,
                            STEP_VERTICAL_DISTANCE,
                            target_pos.pos.get_bottom_center(),
                            QUARTER_TURN_F32_RADIANS,
                        );
                        tries += 1;
                        if tries == MAX_TRIES {
                            return give_up();
                        }
                    };
                    walk_target.set(
                        brain,
                        WalkTarget::to_position(
                            towards_target_pos,
                            speed_modifier,
                            close_enough_dist,
                        ),
                    );
                } else if distance > close_enough_dist {
                    walk_target.set(
                        brain,
                        WalkTarget::to_block(target_pos.pos, speed_modifier, close_enough_dist),
                    );
                }
                true
            },
        )
    }
}

/// The Manhattan distance between two blocks, in blocks.
const fn dist_manhattan(a: BlockPos, b: BlockPos) -> i32 {
    (a.x() - b.x()).abs() + (a.y() - b.y()).abs() + (a.z() - b.z()).abs()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use glam::DVec3;
    use steel_utils::locks::SyncMutex;
    use steel_utils::{BlockPos, GlobalPos, Identifier};

    use super::super::poi_walk_test_fixture::{FLOOR_Y, Fixture, memories_only, on_floor};
    use super::SetWalkTargetFromBlockMemory;
    use crate::entity::ai::brain::BrainProvider;
    use crate::entity::ai::brain::behavior::BehaviorControl;
    use crate::entity::ai::brain::memory::{self, MemoryKey, MemoryModuleType};
    use crate::entity::entities::GoatEntity;
    use crate::entity::{Entity as _, LivingEntity as _};

    static MEMORIES: [MemoryKey; 3] = [
        memory::CANT_REACH_WALK_TARGET_SINCE.key(),
        memory::WALK_TARGET.key(),
        memory::HOME.key(),
    ];
    static PROVIDER: BrainProvider<GoatEntity> = memories_only(&MEMORIES);
    const SPEED: f32 = 0.7;
    const CLOSE_ENOUGH: i32 = 2;
    const TOO_FAR: i32 = 100;
    const TOO_LONG_UNREACHABLE: i32 = 1_200;

    /// Whether the remembered block was still remembered, per release.
    type Releases = Arc<SyncMutex<Vec<bool>>>;

    fn fixture(key: &'static str) -> Fixture {
        Fixture::new(key, &PROVIDER, 0..=1, on_floor(2.5, 8.5))
    }

    fn behavior(releases: &Releases) -> impl BehaviorControl<GoatEntity> + use<> {
        let releases = Arc::clone(releases);
        SetWalkTargetFromBlockMemory::create(
            &memory::HOME,
            SPEED,
            CLOSE_ENOUGH,
            TOO_FAR,
            TOO_LONG_UNREACHABLE,
            move |body: &GoatEntity, memory_type: &'static MemoryModuleType<GlobalPos>| {
                assert_eq!(memory_type.id(), memory::HOME.id());
                releases
                    .lock()
                    .push(body.living_base().brain().has_memory_value(memory_type));
            },
        )
    }

    fn walk_target_block(fixture: &Fixture) -> Option<BlockPos> {
        fixture
            .brain()
            .get_memory(&memory::WALK_TARGET)
            .map(|target| target.target().current_block_position())
    }

    /// Asserts the body gave the remembered block up just now.
    fn assert_gave_up(fixture: &Fixture, releases: &Releases) {
        assert_eq!(
            *releases.lock(),
            vec![true],
            "released once, before forgetting"
        );
        assert!(!fixture.brain().has_memory_value(&memory::HOME));
        assert_eq!(
            fixture
                .brain()
                .get_memory(&memory::CANT_REACH_WALK_TARGET_SINCE),
            Some(fixture.game_time())
        );
        assert!(!fixture.brain().has_memory_value(&memory::WALK_TARGET));
    }

    #[test]
    fn walks_to_a_remembered_block_out_of_reach() {
        let fixture = fixture("block_memory_walks");
        let home = BlockPos::new(12, FLOOR_Y + 1, 8);
        fixture
            .brain()
            .set_memory(&memory::HOME, fixture.here(home));
        let releases = Releases::default();

        assert!(fixture.try_start(&mut behavior(&releases)));

        let walk_target = fixture
            .brain()
            .get_memory(&memory::WALK_TARGET)
            .expect("a walk target");
        assert_eq!(walk_target.target().current_block_position(), home);
        assert!((walk_target.speed_modifier() - SPEED).abs() < f32::EPSILON);
        assert_eq!(walk_target.close_enough_dist(), CLOSE_ENOUGH);
        assert!(releases.lock().is_empty());
    }

    #[test]
    fn stays_put_when_close_enough() {
        let fixture = fixture("block_memory_close");
        let home = fixture.goat.block_position().offset(1, 0, 1);
        fixture
            .brain()
            .set_memory(&memory::HOME, fixture.here(home));

        assert!(fixture.try_start(&mut behavior(&Releases::default())));

        assert_eq!(walk_target_block(&fixture), None);
        assert!(fixture.brain().has_memory_value(&memory::HOME));
    }

    #[test]
    fn gives_up_on_a_block_unreachable_for_too_long() {
        let fixture = fixture("block_memory_unreachable");
        let home = BlockPos::new(12, FLOOR_Y + 1, 8);
        fixture
            .brain()
            .set_memory(&memory::HOME, fixture.here(home));
        let releases = Releases::default();
        let mut behavior = behavior(&releases);
        let next_tick = fixture.game_time() + 1;
        fixture.brain().set_memory(
            &memory::CANT_REACH_WALK_TARGET_SINCE,
            next_tick - i64::from(TOO_LONG_UNREACHABLE),
        );
        assert!(fixture.try_start(&mut behavior));
        assert_eq!(walk_target_block(&fixture), Some(home), "not too long yet");
        fixture.brain().erase_memory(&memory::WALK_TARGET);

        assert!(fixture.try_start(&mut behavior));

        assert_gave_up(&fixture, &releases);
    }

    #[test]
    fn gives_up_on_a_block_in_another_dimension() {
        let fixture = fixture("block_memory_dimension");
        let home = BlockPos::new(12, FLOOR_Y + 1, 8);
        fixture.brain().set_memory(
            &memory::HOME,
            GlobalPos::new(Identifier::vanilla_static("the_nether"), home),
        );
        let releases = Releases::default();

        assert!(fixture.try_start(&mut behavior(&releases)));

        assert_gave_up(&fixture, &releases);
    }

    #[test]
    fn steps_towards_a_block_too_far_to_path_to() {
        let fixture = fixture("block_memory_far");
        let start = fixture.goat.block_position();
        let home = start.offset(TOO_FAR + 50, 0, 0);
        fixture
            .brain()
            .set_memory(&memory::HOME, fixture.here(home));
        let mut behavior = behavior(&Releases::default());

        for _ in 0..10 {
            assert!(fixture.try_start(&mut behavior));
            let step = walk_target_block(&fixture).expect("a step towards the block");
            assert!(step.x() >= start.x(), "{step:?} heads east from {start:?}");
            fixture.brain().erase_memory(&memory::WALK_TARGET);
        }
    }

    #[test]
    fn gives_up_when_no_step_towards_a_far_block_is_found() {
        let fixture = fixture("block_memory_no_step");
        // Floating above the floor, no random step lands on a stable block.
        fixture
            .goat
            .teleport_to(on_floor(2.5, 8.5) + DVec3::new(0.0, 20.0, 0.0))
            .expect("the goat floats above the floor");
        let home = fixture.goat.block_position().offset(TOO_FAR + 50, 0, 0);
        fixture
            .brain()
            .set_memory(&memory::HOME, fixture.here(home));
        let releases = Releases::default();

        assert!(fixture.try_start(&mut behavior(&releases)));

        assert_gave_up(&fixture, &releases);
    }
}
