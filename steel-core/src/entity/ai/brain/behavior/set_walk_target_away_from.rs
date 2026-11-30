//! Vanilla `SetWalkTargetAwayFrom`.

use glam::DVec3;
use steel_utils::BlockPos;

use super::{BehaviorBuilder, BehaviorContext, BehaviorControl, present, registered};
use crate::entity::PathfinderMob;
use crate::entity::ai::brain::memory::{
    self, EntityMemoryValue, MemoryModuleType, MemoryValue, WalkTarget,
};
use crate::entity::ai::goal::random_pos::land_random_pos_away;

/// Random flight positions drawn before giving up (vanilla's literal `10`).
const FLEE_ATTEMPTS: usize = 10;
/// Horizontal reach, in blocks, of each flight position.
const FLEE_HORIZONTAL_DISTANCE: i32 = 16;
/// Vertical reach, in blocks, of each flight position.
const FLEE_VERTICAL_DISTANCE: i32 = 7;
/// The walk ends exactly on the chosen block.
const WALK_TARGET_CLOSE_ENOUGH_DIST: i32 = 0;

/// Flees from a remembered position or entity (vanilla `SetWalkTargetAwayFrom`).
pub struct SetWalkTargetAwayFrom;

impl SetWalkTargetAwayFrom {
    /// Flees at `speed_modifier` from the bottom center of the block `memory` remembers
    /// while closer than `desired_distance` blocks, replacing a current walk only when
    /// `interrupt_current_walk`.
    pub fn pos<E: PathfinderMob>(
        memory: &'static MemoryModuleType<BlockPos>,
        speed_modifier: f32,
        desired_distance: i32,
        interrupt_current_walk: bool,
    ) -> impl BehaviorControl<E> {
        Self::create(
            memory,
            speed_modifier,
            desired_distance,
            interrupt_current_walk,
            BlockPos::get_bottom_center,
        )
    }

    /// Like [`Self::pos`], fleeing from the entity `memory` remembers.
    pub fn entity<E: PathfinderMob, T: EntityMemoryValue>(
        memory: &'static MemoryModuleType<T>,
        speed_modifier: f32,
        desired_distance: i32,
        interrupt_current_walk: bool,
    ) -> impl BehaviorControl<E> {
        Self::create(
            memory,
            speed_modifier,
            desired_distance,
            interrupt_current_walk,
            |entity: &T| entity.shared_entity().position(),
        )
    }

    fn create<E: PathfinderMob, T: MemoryValue>(
        walk_away_from_memory: &'static MemoryModuleType<T>,
        speed_modifier: f32,
        desired_distance: i32,
        interrupt_current_walk: bool,
        to_position: impl Fn(&T) -> DVec3 + Send + Sync,
    ) -> impl BehaviorControl<E> {
        BehaviorBuilder::create(
            (
                registered(&memory::WALK_TARGET),
                present(walk_away_from_memory),
            ),
            move |ctx: &BehaviorContext<'_, E>, (walk_target, walk_away_from)| {
                let target = walk_target.try_get();
                if target.is_some() && !interrupt_current_walk {
                    return false;
                }

                let body_position = ctx.body.position();
                let avoid_position = to_position(walk_away_from.get());
                let desired_distance = f64::from(desired_distance);
                if body_position.distance_squared(avoid_position)
                    >= desired_distance * desired_distance
                {
                    return false;
                }

                if let Some(target) = target {
                    #[expect(
                        clippy::float_cmp,
                        reason = "vanilla compares the speed modifiers exactly"
                    )]
                    let same_speed = target.speed_modifier() == speed_modifier;
                    if same_speed {
                        let current_direction = target.target().current_position() - body_position;
                        let avoid_direction = avoid_position - body_position;
                        if current_direction.dot(avoid_direction) < 0.0 {
                            return false;
                        }
                    }
                }

                for _ in 0..FLEE_ATTEMPTS {
                    if let Some(flee_to_pos) = land_random_pos_away(
                        ctx.body,
                        FLEE_HORIZONTAL_DISTANCE,
                        FLEE_VERTICAL_DISTANCE,
                        avoid_position,
                    ) {
                        walk_target.set(
                            ctx.brain(),
                            WalkTarget::to_position(
                                flee_to_pos,
                                speed_modifier,
                                WALK_TARGET_CLOSE_ENOUGH_DIST,
                            ),
                        );
                        break;
                    }
                }
                true
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use steel_registry::vanilla_entities;
    use steel_utils::BlockPos;

    use super::super::poi_walk_test_fixture::{FLOOR_Y, Fixture, memories_only, on_floor};
    use super::SetWalkTargetAwayFrom;
    use crate::entity::ai::brain::BrainProvider;
    use crate::entity::ai::brain::behavior::BehaviorControl;
    use crate::entity::ai::brain::memory::{self, LivingEntityHandle, MemoryKey, WalkTarget};
    use crate::entity::entities::GoatEntity;
    use crate::entity::{Entity as _, SharedEntity, next_entity_id};

    static MEMORIES: [MemoryKey; 3] = [
        memory::WALK_TARGET.key(),
        memory::NEAREST_BED.key(),
        memory::HURT_BY_ENTITY.key(),
    ];
    static PROVIDER: BrainProvider<GoatEntity> = memories_only(&MEMORIES);
    const SPEED: f32 = 1.2;
    const DESIRED_DISTANCE: i32 = 8;
    /// Three blocks east of the goat.
    const THREAT: BlockPos = BlockPos::new(11, FLOOR_Y + 1, 8);
    /// Enough flights that a wrong direction would show.
    const FLIGHTS: usize = 20;

    fn fixture(key: &'static str) -> Fixture {
        Fixture::new(key, &PROVIDER, -1..=1, on_floor(8.5, 8.5))
    }

    fn away_from_pos(interrupt_current_walk: bool) -> impl BehaviorControl<GoatEntity> {
        SetWalkTargetAwayFrom::pos(
            &memory::NEAREST_BED,
            SPEED,
            DESIRED_DISTANCE,
            interrupt_current_walk,
        )
    }

    /// Sets a walk target to `pos` at `speed`.
    fn walk_to(fixture: &Fixture, pos: BlockPos, speed: f32) {
        fixture
            .brain()
            .set_memory(&memory::WALK_TARGET, WalkTarget::to_block(pos, speed, 0));
    }

    fn walk_target_block(fixture: &Fixture) -> Option<BlockPos> {
        fixture
            .brain()
            .get_memory(&memory::WALK_TARGET)
            .map(|target| target.target().current_block_position())
    }

    #[test]
    fn flees_westwards_from_a_threat_in_the_east() {
        let fixture = fixture("walk_away_flees");
        fixture.brain().set_memory(&memory::NEAREST_BED, THREAT);
        let start = fixture.goat.block_position();
        let mut behavior = away_from_pos(false);
        let mut fled = 0;

        for _ in 0..FLIGHTS {
            assert!(fixture.try_start(&mut behavior));
            let Some(target) = fixture.brain().get_memory(&memory::WALK_TARGET) else {
                continue;
            };
            fixture.brain().erase_memory(&memory::WALK_TARGET);
            fled += 1;
            let block = target.target().current_block_position();
            assert!(block.x() <= start.x(), "{block:?} is away from {THREAT:?}");
            assert!((target.speed_modifier() - SPEED).abs() < f32::EPSILON);
        }
        assert!(fled > 0);
    }

    #[test]
    fn a_threat_at_the_desired_distance_is_ignored() {
        let fixture = fixture("walk_away_far");
        let start = fixture.goat.block_position();
        fixture
            .brain()
            .set_memory(&memory::NEAREST_BED, start.offset(DESIRED_DISTANCE, 0, 0));

        assert!(!fixture.try_start(&mut away_from_pos(false)));
    }

    #[test]
    fn a_current_walk_is_only_interrupted_when_asked_to() {
        let fixture = fixture("walk_away_interrupt");
        fixture.brain().set_memory(&memory::NEAREST_BED, THREAT);
        let towards_threat = THREAT.offset(2, 0, 0);
        walk_to(&fixture, towards_threat, SPEED);
        assert!(!fixture.try_start(&mut away_from_pos(false)));

        let mut interrupting = away_from_pos(true);
        let replaced = (0..FLIGHTS).any(|_| {
            assert!(fixture.try_start(&mut interrupting));
            walk_target_block(&fixture) != Some(towards_threat)
        });
        assert!(replaced, "the walk towards the threat is replaced");
    }

    #[test]
    fn a_flight_at_the_same_speed_is_kept() {
        let fixture = fixture("walk_away_keeps_fleeing");
        fixture.brain().set_memory(&memory::NEAREST_BED, THREAT);
        let away = fixture.goat.block_position().offset(-6, 0, 0);
        walk_to(&fixture, away, SPEED);
        let mut behavior = away_from_pos(true);

        assert!(!fixture.try_start(&mut behavior), "already fleeing");
        assert_eq!(walk_target_block(&fixture), Some(away));

        walk_to(&fixture, away, SPEED / 2.0);
        assert!(
            fixture.try_start(&mut behavior),
            "walking away at another pace"
        );
    }

    #[test]
    fn flees_from_a_remembered_entity() {
        let fixture = fixture("walk_away_entity");
        let attacker: SharedEntity = Arc::new(GoatEntity::new(
            &vanilla_entities::GOAT,
            next_entity_id(),
            THREAT.get_bottom_center(),
            Arc::downgrade(fixture.world()),
        ));
        fixture.brain().set_memory(
            &memory::HURT_BY_ENTITY,
            LivingEntityHandle::new(attacker).expect("a goat is living"),
        );
        let start = fixture.goat.block_position();
        let mut behavior =
            SetWalkTargetAwayFrom::entity(&memory::HURT_BY_ENTITY, SPEED, DESIRED_DISTANCE, false);

        let target = (0..FLIGHTS)
            .find_map(|_| {
                assert!(fixture.try_start(&mut behavior));
                walk_target_block(&fixture)
            })
            .expect("somewhere to flee to");

        assert!(
            target.x() <= start.x(),
            "{target:?} is away from the attacker"
        );
    }
}
