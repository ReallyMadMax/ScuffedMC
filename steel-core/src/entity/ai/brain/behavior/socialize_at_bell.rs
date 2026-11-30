//! Vanilla `SocializeAtBell`.

use std::sync::Arc;

use glam::DVec3;
use steel_registry::vanilla_entities;

use super::{
    BehaviorBuilder, BehaviorContext, BehaviorControl, EntityTracker, absent, present, registered,
};
use crate::entity::LivingEntity;
use crate::entity::ai::brain::memory::{self, LivingEntityHandle, WalkTarget};

/// Vanilla `SocializeAtBell.SPEED_MODIFIER`.
const SPEED_MODIFIER: f32 = 0.3;
/// One try in this many looks for a villager to chat with.
const SOCIALIZE_CHANCE: u32 = 100;
/// The body socializes closer than this to the meeting point's center, in blocks.
const MAX_DISTANCE_FROM_MEETING_POINT: f64 = 4.0;
/// Villagers at most this squared distance away are walked to.
const MAX_PARTNER_DISTANCE_SQR: f64 = 32.0;
/// The partner is walked to until this many blocks away.
const CLOSE_ENOUGH: i32 = 1;

/// Now and then walks over to a villager while at the meeting point (vanilla
/// `SocializeAtBell`).
pub struct SocializeAtBell;

impl SocializeAtBell {
    /// On one try in a hundred near the meeting point, picks the closest visible villager
    /// as the interaction target and walks to it.
    pub fn create<E: LivingEntity>() -> impl BehaviorControl<E> {
        BehaviorBuilder::create(
            (
                registered(&memory::WALK_TARGET),
                registered(&memory::LOOK_TARGET),
                present(&memory::MEETING_POINT),
                present(&memory::NEAREST_VISIBLE_LIVING_ENTITIES),
                absent(&memory::INTERACTION_TARGET),
            ),
            |ctx: &BehaviorContext<'_, E>,
             (walk_target, look_target, meeting_point, nearest_entities, interaction_target)| {
                let body = ctx.body;
                let meeting_point = meeting_point.get();
                let visible_entities = nearest_entities.get();
                if rand::random_range(0..SOCIALIZE_CHANCE) != 0
                    || ctx.world.key != meeting_point.dimension
                    || !meeting_point
                        .pos
                        .closer_to_center_than(body.position(), MAX_DISTANCE_FROM_MEETING_POINT)
                    || !visible_entities.contains_matching(body, Self::is_villager)
                {
                    return false;
                }

                let position = body.position();
                let partner = visible_entities
                    .find_closest(body, |mob| Self::is_villager_close_to(mob, position));
                if let Some(mob) = partner {
                    let brain = ctx.brain();
                    let entity = Arc::clone(mob.entity());
                    let walk =
                        WalkTarget::to_entity(Arc::clone(&entity), SPEED_MODIFIER, CLOSE_ENOUGH);
                    interaction_target.set(brain, mob);
                    look_target.set(brain, EntityTracker::new(entity, true).into());
                    walk_target.set(brain, walk);
                }
                true
            },
        )
    }

    fn is_villager(mob: &LivingEntityHandle) -> bool {
        mob.entity_type() == &vanilla_entities::VILLAGER
    }

    fn is_villager_close_to(mob: &LivingEntityHandle, position: DVec3) -> bool {
        Self::is_villager(mob) && mob.distance_to_sqr(position) <= MAX_PARTNER_DISTANCE_SQR
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use glam::DVec3;
    use steel_registry::entity_type::EntityTypeRef;
    use steel_registry::{init_vanilla_registry, vanilla_entities};
    use steel_utils::{BlockPos, ChunkPos, GlobalPos, Identifier};

    use super::{SPEED_MODIFIER, SocializeAtBell};
    use crate::entity::ai::brain::behavior::{BehaviorContext, BehaviorControl, PositionTracker};
    use crate::entity::ai::brain::memory::{
        self, LivingEntityHandle, LivingEntityList, NearestVisibleLivingEntities,
    };
    use crate::entity::ai::brain::{Activity, ActivityData, BrainProvider};
    use crate::entity::entities::CowEntity;
    use crate::entity::{LivingEntity as _, SharedEntity, next_entity_id};
    use crate::test_support::{TestWorld, fresh_test_world, insert_ready_full_chunk};

    const BELL: BlockPos = BlockPos::new(8, 64, 8);
    const BODY_POSITION: DVec3 = DVec3::new(10.5, 64.0, 8.5);
    /// More than four blocks from the body.
    const FAR_BELL: BlockPos = BlockPos::new(2, 64, 8);
    /// Far more tries than the one-in-a-hundred roll needs to come up.
    const MAX_TRIES: usize = 5_000;

    fn activities() -> Vec<ActivityData<CowEntity>> {
        vec![ActivityData::create(
            Activity::MEET,
            0,
            vec![Box::new(SocializeAtBell::create())],
        )]
    }

    static PROVIDER: BrainProvider<CowEntity> = BrainProvider::new(&[], activities);

    struct Square {
        fixture: TestWorld,
        body: Arc<CowEntity>,
        entity: SharedEntity,
    }

    impl Square {
        /// A villager by the meeting point at [`BELL`].
        fn new(key: &'static str) -> Self {
            init_vanilla_registry();
            let fixture = fresh_test_world(key);
            let world = &fixture.world;
            insert_ready_full_chunk(world, ChunkPos::new(0, 0));
            insert_ready_full_chunk(world, ChunkPos::new(1, 0));
            let body = Arc::new(CowEntity::new(
                &vanilla_entities::VILLAGER,
                next_entity_id(),
                BODY_POSITION,
                Arc::downgrade(world),
            ));
            PROVIDER.make_brain(body.living_base().brain());
            body.living_base().brain().set_memory(
                &memory::MEETING_POINT,
                GlobalPos::new(world.key.clone(), BELL),
            );
            let entity: SharedEntity = Arc::<CowEntity>::clone(&body);
            Self {
                fixture,
                body,
                entity,
            }
        }

        fn ctx(&self) -> BehaviorContext<'_, CowEntity> {
            BehaviorContext {
                world: &self.fixture.world,
                body: &self.body,
                entity: &self.entity,
                game_time: self.fixture.world.game_time(),
            }
        }

        /// A cow body standing in for a mob of `entity_type`, `distance` blocks east.
        fn spawn(&self, entity_type: EntityTypeRef, distance: f64) -> SharedEntity {
            let world = &self.fixture.world;
            let mob = Arc::new(CowEntity::new(
                entity_type,
                next_entity_id(),
                BODY_POSITION + DVec3::new(distance, 0.0, 0.0),
                Arc::downgrade(world),
            ));
            world
                .try_add_entity(Arc::<CowEntity>::clone(&mob))
                .expect("the mob attaches to the loaded chunk");
            mob
        }

        fn see(&self, entities: &[&SharedEntity]) {
            self.body.living_base().brain().set_memory(
                &memory::NEAREST_VISIBLE_LIVING_ENTITIES,
                NearestVisibleLivingEntities::new(LivingEntityList::new(
                    entities
                        .iter()
                        .map(|entity| {
                            LivingEntityHandle::new(Arc::clone(entity)).expect("cows are living")
                        })
                        .collect(),
                )),
            );
        }

        /// Tries the behavior until its random roll lets it run.
        fn run_until_started(&self, behavior: &mut impl BehaviorControl<CowEntity>) -> bool {
            (0..MAX_TRIES).any(|_| behavior.try_start(&self.ctx()))
        }
    }

    #[test]
    fn now_and_then_the_body_walks_over_to_a_villager_near_the_bell() {
        let square = Square::new("socialize_at_bell_walks_over");
        let cow = square.spawn(&vanilla_entities::COW, 1.0);
        let villager = square.spawn(&vanilla_entities::VILLAGER, 5.0);
        square.see(&[&cow, &villager]);
        let mut behavior = SocializeAtBell::create();

        assert!(square.run_until_started(&mut behavior));

        let brain = square.body.living_base().brain();
        assert!(
            brain.is_memory_value(&memory::INTERACTION_TARGET, |target| target
                .is(villager.as_ref())),
            "villagers within 32 squared blocks are chosen"
        );
        let walk = brain
            .get_memory(&memory::WALK_TARGET)
            .expect("walks to the villager");
        assert!(matches!(
            walk.target(),
            PositionTracker::Entity(tracker) if tracker.entity().id() == villager.id()
        ));
        assert_eq!(walk.speed_modifier(), SPEED_MODIFIER);
        assert_eq!(walk.close_enough_dist(), 1);
        assert!(matches!(
            brain.get_memory(&memory::LOOK_TARGET),
            Some(PositionTracker::Entity(tracker)) if tracker.entity().id() == villager.id()
        ));

        assert!(
            !square.run_until_started(&mut behavior),
            "a body already interacting keeps its partner"
        );
    }

    #[test]
    fn a_villager_too_far_is_seen_but_not_chosen() {
        let square = Square::new("socialize_at_bell_too_far");
        let villager = square.spawn(&vanilla_entities::VILLAGER, 6.0);
        square.see(&[&villager]);
        let mut behavior = SocializeAtBell::create();

        assert!(square.run_until_started(&mut behavior));

        assert!(
            !square
                .body
                .living_base()
                .brain()
                .has_memory_value(&memory::INTERACTION_TARGET),
            "36 squared blocks is more than 32"
        );
    }

    #[test]
    fn no_villager_or_a_meeting_point_elsewhere_keeps_the_body_put() {
        let square = Square::new("socialize_at_bell_refuses");
        let cow = square.spawn(&vanilla_entities::COW, 1.0);
        square.see(&[&cow]);
        let mut behavior = SocializeAtBell::create();
        assert!(!square.run_until_started(&mut behavior), "only cows around");

        let villager = square.spawn(&vanilla_entities::VILLAGER, 1.0);
        square.see(&[&villager]);
        let brain = square.body.living_base().brain();
        brain.set_memory(
            &memory::MEETING_POINT,
            GlobalPos::new(Identifier::vanilla_static("the_nether"), BELL),
        );
        assert!(
            !square.run_until_started(&mut behavior),
            "another dimension"
        );

        brain.set_memory(
            &memory::MEETING_POINT,
            GlobalPos::new(square.fixture.world.key.clone(), FAR_BELL),
        );
        assert!(
            !square.run_until_started(&mut behavior),
            "the body is not within 4 blocks of the bell"
        );
    }
}
