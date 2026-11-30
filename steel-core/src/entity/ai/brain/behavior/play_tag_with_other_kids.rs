//! Vanilla `PlayTagWithOtherKids`.

use std::sync::Arc;

use steel_utils::BlockPos;

use super::declarative::{AbsentMemory, RegisteredMemory};
use super::{
    BehaviorBuilder, BehaviorContext, BehaviorControl, EntityTracker, PositionTracker, absent,
    present, registered,
};
use crate::entity::ai::brain::Brain;
use crate::entity::ai::brain::memory::{self, LivingEntityHandle, WalkTarget};
use crate::entity::ai::goal::random_pos::land_random_pos;
use crate::entity::{Entity, PathfinderMob};

/// Vanilla `PlayTagWithOtherKids.MAX_FLEE_XZ_DIST` and `MAX_FLEE_Y_DIST`, in blocks.
const MAX_FLEE_XZ_DIST: i32 = 20;
const MAX_FLEE_Y_DIST: i32 = 8;
/// Vanilla `PlayTagWithOtherKids.FLEE_SPEED_MODIFIER`.
const FLEE_SPEED_MODIFIER: f32 = 0.6;
/// Vanilla `PlayTagWithOtherKids.CHASE_SPEED_MODIFIER`.
const CHASE_SPEED_MODIFIER: f32 = 0.6;
/// Vanilla `PlayTagWithOtherKids.MAX_CHASERS_PER_TARGET`.
const MAX_CHASERS_PER_TARGET: usize = 5;
/// Vanilla `PlayTagWithOtherKids.AVERAGE_WAIT_TIME_BETWEEN_RUNS`: one try in this many
/// plays.
const AVERAGE_WAIT_TIME_BETWEEN_RUNS: u32 = 10;
/// A fleeing child tries this many random spots to find one in the village.
const FLEE_ATTEMPTS: usize = 10;
/// A fleeing child runs onto its spot exactly.
const FLEE_CLOSE_ENOUGH_DISTANCE: i32 = 0;
/// A chasing child runs until this many blocks from its target.
const CHASE_CLOSE_ENOUGH_DISTANCE: i32 = 1;

/// Lets village children chase each other (vanilla `PlayTagWithOtherKids`).
pub struct PlayTagWithOtherKids;

impl PlayTagWithOtherKids {
    /// On one try in ten, flees from a visible child chasing the body, or else chases a
    /// child someone already chases, or else any visible child.
    pub fn create<E: PathfinderMob>() -> impl BehaviorControl<E> {
        BehaviorBuilder::create(
            (
                present(&memory::VISIBLE_VILLAGER_BABIES),
                absent(&memory::WALK_TARGET),
                registered(&memory::LOOK_TARGET),
                registered(&memory::INTERACTION_TARGET),
            ),
            |ctx: &BehaviorContext<'_, E>,
             (babies, walk_target, look_target, interaction_target)| {
                if rand::random_range(0..AVERAGE_WAIT_TIME_BETWEEN_RUNS) != 0 {
                    return false;
                }

                let me = ctx.body;
                let brain = ctx.brain();
                let friends_nearby = babies.get();
                let other_kid_chasing_me = friends_nearby
                    .iter()
                    .any(|friend| Self::is_friend_chasing_me(me, friend));
                if !other_kid_chasing_me {
                    let kid_to_chase = Self::find_someone_being_chased(friends_nearby)
                        .or_else(|| friends_nearby.first().cloned());
                    if let Some(kid_to_chase) = kid_to_chase {
                        Self::chase_kid(
                            brain,
                            &interaction_target,
                            &look_target,
                            &walk_target,
                            kid_to_chase,
                        );
                    }
                    return true;
                }

                for _ in 0..FLEE_ATTEMPTS {
                    let Some(pos) = land_random_pos(me, MAX_FLEE_XZ_DIST, MAX_FLEE_Y_DIST) else {
                        continue;
                    };
                    if ctx
                        .world
                        .is_village(BlockPos::containing(pos.x, pos.y, pos.z))
                    {
                        walk_target.set(
                            brain,
                            WalkTarget::to_position(
                                pos,
                                FLEE_SPEED_MODIFIER,
                                FLEE_CLOSE_ENOUGH_DISTANCE,
                            ),
                        );
                        break;
                    }
                }
                true
            },
        )
    }

    fn chase_kid(
        brain: &Brain,
        interaction_target: &RegisteredMemory<LivingEntityHandle>,
        look_target: &RegisteredMemory<PositionTracker>,
        walk_target: &AbsentMemory<WalkTarget>,
        kid_to_chase: LivingEntityHandle,
    ) {
        let entity = Arc::clone(kid_to_chase.entity());
        interaction_target.set(brain, kid_to_chase);
        look_target.set(brain, EntityTracker::new(Arc::clone(&entity), true).into());
        walk_target.set(
            brain,
            WalkTarget::to_entity(entity, CHASE_SPEED_MODIFIER, CHASE_CLOSE_ENOUGH_DISTANCE),
        );
    }

    /// The child chased by the fewest chasers, as long as some but at most
    /// [`MAX_CHASERS_PER_TARGET`] chase it.
    ///
    /// Vanilla breaks ties in `HashMap` order; Steel in the order chasers were seen.
    fn find_someone_being_chased(
        friends_nearby: &[LivingEntityHandle],
    ) -> Option<LivingEntityHandle> {
        let mut chased_kids = Self::check_how_many_chasers_each_friend_has(friends_nearby);
        chased_kids.sort_by_key(|(_, count)| *count);
        chased_kids
            .into_iter()
            .find(|(_, count)| *count > 0 && *count <= MAX_CHASERS_PER_TARGET)
            .map(|(kid, _)| kid)
    }

    fn check_how_many_chasers_each_friend_has(
        friends_nearby: &[LivingEntityHandle],
    ) -> Vec<(LivingEntityHandle, usize)> {
        let mut chased_kids: Vec<(LivingEntityHandle, usize)> = Vec::new();
        for chased in friends_nearby.iter().filter_map(Self::who_are_you_chasing) {
            match chased_kids.iter_mut().find(|(kid, _)| *kid == chased) {
                Some((_, count)) => *count += 1,
                None => chased_kids.push((chased, 1)),
            }
        }
        chased_kids
    }

    fn who_are_you_chasing(friend: &LivingEntityHandle) -> Option<LivingEntityHandle> {
        friend
            .living()?
            .living_base()
            .brain()
            .get_memory(&memory::INTERACTION_TARGET)
    }

    fn is_friend_chasing_me(me: &dyn Entity, friend: &LivingEntityHandle) -> bool {
        Self::who_are_you_chasing(friend).is_some_and(|chased| chased.is(me))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use glam::DVec3;
    use steel_registry::{init_vanilla_registry, vanilla_entities};
    use steel_utils::ChunkPos;

    use super::PlayTagWithOtherKids;
    use crate::entity::ai::brain::behavior::{BehaviorContext, BehaviorControl};
    use crate::entity::ai::brain::memory::{self, LivingEntityHandle, LivingEntityList};
    use crate::entity::ai::brain::{Activity, ActivityData, BrainProvider};
    use crate::entity::entities::CowEntity;
    use crate::entity::{Entity as _, LivingEntity as _, Mob as _, SharedEntity, next_entity_id};
    use crate::test_support::{TestWorld, fresh_test_world, insert_ready_full_chunk};

    const BODY_POSITION: DVec3 = DVec3::new(8.5, 64.0, 8.5);
    /// Far more tries than the one-in-ten roll needs to come up.
    const MAX_TRIES: usize = 1_000;
    /// One more chaser than a chased child may have.
    const TOO_MANY_CHASERS: u32 = 6;

    fn activities() -> Vec<ActivityData<CowEntity>> {
        vec![ActivityData::create(
            Activity::PLAY,
            0,
            vec![Box::new(PlayTagWithOtherKids::create())],
        )]
    }

    static PROVIDER: BrainProvider<CowEntity> = BrainProvider::new(&[], activities);

    struct Playground {
        fixture: TestWorld,
        body: Arc<CowEntity>,
        entity: SharedEntity,
    }

    impl Playground {
        fn new(key: &'static str) -> Self {
            init_vanilla_registry();
            let fixture = fresh_test_world(key);
            insert_ready_full_chunk(&fixture.world, ChunkPos::new(0, 0));
            let body = Self::kid(&fixture, 0.0);
            let entity: SharedEntity = Arc::<CowEntity>::clone(&body);
            Self {
                fixture,
                body,
                entity,
            }
        }

        /// A child with a playing brain, `x` blocks east of the body's spot.
        fn kid(fixture: &TestWorld, x: f64) -> Arc<CowEntity> {
            let kid = Arc::new(CowEntity::new(
                &vanilla_entities::VILLAGER,
                next_entity_id(),
                BODY_POSITION + DVec3::new(x, 0.0, 0.0),
                Arc::downgrade(&fixture.world),
            ));
            kid.set_baby(true);
            PROVIDER.make_brain(kid.living_base().brain());
            kid
        }

        fn ctx(&self) -> BehaviorContext<'_, CowEntity> {
            BehaviorContext {
                world: &self.fixture.world,
                body: &self.body,
                entity: &self.entity,
                game_time: self.fixture.world.game_time(),
            }
        }

        /// Shows the body `friends`, then plays until the random roll lets it.
        fn play_with(&self, friends: &[&Arc<CowEntity>]) {
            let brain = self.body.living_base().brain();
            brain.erase_memory(&memory::WALK_TARGET);
            brain.erase_memory(&memory::INTERACTION_TARGET);
            brain.set_memory(
                &memory::VISIBLE_VILLAGER_BABIES,
                LivingEntityList::new(friends.iter().map(|friend| handle(friend)).collect()),
            );
            let mut behavior = PlayTagWithOtherKids::create();
            assert!((0..MAX_TRIES).any(|_| behavior.try_start(&self.ctx())));
        }

        fn chased(&self) -> Option<i32> {
            self.body
                .living_base()
                .brain()
                .get_memory(&memory::INTERACTION_TARGET)
                .map(|target| target.id())
        }
    }

    fn handle(kid: &Arc<CowEntity>) -> LivingEntityHandle {
        LivingEntityHandle::new(Arc::<CowEntity>::clone(kid)).expect("cows are living")
    }

    fn chase(chaser: &CowEntity, target: &Arc<CowEntity>) {
        chaser
            .living_base()
            .brain()
            .set_memory(&memory::INTERACTION_TARGET, handle(target));
    }

    #[test]
    fn a_child_joins_a_chase_already_going_on() {
        let playground = Playground::new("play_tag_join_chase");
        let chaser = Playground::kid(&playground.fixture, 1.0);
        let runner = Playground::kid(&playground.fixture, 2.0);
        chase(&chaser, &runner);

        playground.play_with(&[&chaser, &runner]);

        assert_eq!(playground.chased(), Some(runner.id()));
        let walk = playground
            .body
            .living_base()
            .brain()
            .get_memory(&memory::WALK_TARGET)
            .expect("the body runs after the runner");
        assert_eq!(
            walk.target().current_block_position(),
            runner.block_position()
        );
    }

    #[test]
    fn without_a_chase_or_with_a_crowded_one_the_first_friend_is_chased() {
        let playground = Playground::new("play_tag_first_friend");
        let first = Playground::kid(&playground.fixture, 1.0);
        let second = Playground::kid(&playground.fixture, 2.0);
        playground.play_with(&[&first, &second]);
        assert_eq!(playground.chased(), Some(first.id()));

        let mut friends = vec![first, second];
        for x in 0..TOO_MANY_CHASERS {
            let chaser = Playground::kid(&playground.fixture, 3.0 + f64::from(x));
            chase(&chaser, &friends[1]);
            friends.push(chaser);
        }
        let friends: Vec<&Arc<CowEntity>> = friends.iter().collect();
        playground.play_with(&friends);
        assert_eq!(
            playground.chased(),
            Some(friends[0].id()),
            "six chasers are too many to join"
        );
    }

    #[test]
    fn a_chased_child_runs_away_instead_of_chasing() {
        let playground = Playground::new("play_tag_flee");
        let chaser = Playground::kid(&playground.fixture, 1.0);
        chase(&chaser, &playground.body);

        playground.play_with(&[&chaser]);

        assert_eq!(playground.chased(), None, "a fleeing child chases no one");
        assert!(
            !playground
                .body
                .living_base()
                .brain()
                .has_memory_value(&memory::WALK_TARGET),
            "with no village around there is nowhere to run to"
        );
    }
}
