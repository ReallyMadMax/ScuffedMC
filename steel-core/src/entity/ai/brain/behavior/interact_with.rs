//! Vanilla `InteractWith`.

use std::sync::Arc;

use steel_registry::entity_type::EntityTypeRef;

use super::{
    BehaviorBuilder, BehaviorContext, BehaviorControl, EntityTracker, absent, present, registered,
};
use crate::entity::LivingEntity;
use crate::entity::ai::brain::memory::{self, LivingEntityHandle, MemoryModuleType, WalkTarget};

/// Picks the closest visible mob of a type to interact with, then looks and walks at it
/// (vanilla `InteractWith`).
///
/// Vanilla is generic over the target class `T`; Steel checks the entity type and hands
/// the target filter the living entity instead.
pub struct InteractWith;

impl InteractWith {
    /// Interacts with any visible mob of `entity_type`, see [`Self::of_filtered`].
    pub fn of<E: LivingEntity>(
        entity_type: EntityTypeRef,
        interaction_range: i32,
        interaction_target: &'static MemoryModuleType<LivingEntityHandle>,
        speed_modifier: f32,
        stop_distance: i32,
    ) -> impl BehaviorControl<E> {
        Self::of_filtered(
            entity_type,
            interaction_range,
            |_: &E| true,
            |_: &dyn LivingEntity| true,
            interaction_target,
            speed_modifier,
            stop_distance,
        )
    }

    /// While `self_filter` holds for the body and a visible mob of `entity_type` passes
    /// `target_filter`, remembers the closest such mob within `interaction_range` blocks
    /// in `interaction_target`, then walks at `speed_modifier` until `stop_distance`
    /// blocks away (vanilla's `of` overload with `selfFilter` and `targetFilter`).
    pub fn of_filtered<E: LivingEntity>(
        entity_type: EntityTypeRef,
        interaction_range: i32,
        self_filter: impl Fn(&E) -> bool + Send + Sync,
        target_filter: impl Fn(&dyn LivingEntity) -> bool + Send + Sync,
        interaction_target: &'static MemoryModuleType<LivingEntityHandle>,
        speed_modifier: f32,
        stop_distance: i32,
    ) -> impl BehaviorControl<E> {
        let interaction_range_sqr = f64::from(interaction_range * interaction_range);
        let is_target_valid = move |mob: &LivingEntityHandle| {
            mob.entity_type() == entity_type && mob.living().is_some_and(&target_filter)
        };
        BehaviorBuilder::create(
            (
                registered(interaction_target),
                registered(&memory::LOOK_TARGET),
                absent(&memory::WALK_TARGET),
                present(&memory::NEAREST_VISIBLE_LIVING_ENTITIES),
            ),
            move |ctx: &BehaviorContext<'_, E>,
                  (target, look_target, walk_target, nearest_entities)| {
                let body = ctx.body;
                let entities = nearest_entities.get();
                if !self_filter(body) || !entities.contains_matching(body, &is_target_valid) {
                    return false;
                }

                let position = body.position();
                let closest = entities.find_closest(body, |mob| {
                    mob.distance_to_sqr(position) <= interaction_range_sqr && is_target_valid(mob)
                });
                if let Some(mob) = closest {
                    let brain = ctx.brain();
                    let entity = Arc::clone(mob.entity());
                    target.set(brain, mob);
                    look_target.set(brain, EntityTracker::new(Arc::clone(&entity), true).into());
                    walk_target.set(
                        brain,
                        WalkTarget::to_entity(entity, speed_modifier, stop_distance),
                    );
                }
                true
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use glam::DVec3;
    use steel_registry::entity_type::EntityTypeRef;
    use steel_registry::{init_vanilla_registry, vanilla_entities};
    use steel_utils::ChunkPos;

    use super::InteractWith;
    use crate::entity::ai::brain::behavior::{BehaviorContext, BehaviorControl, PositionTracker};
    use crate::entity::ai::brain::memory::{
        self, LivingEntityHandle, LivingEntityList, MemoryKey, NearestVisibleLivingEntities,
        WalkTarget,
    };
    use crate::entity::ai::brain::{Activity, ActivityData, BrainProvider};
    use crate::entity::entities::CowEntity;
    use crate::entity::{Entity as _, LivingEntity as _, Mob as _, SharedEntity, next_entity_id};
    use crate::test_support::{TestWorld, fresh_test_world, insert_ready_full_chunk};
    use crate::world::World;

    const BODY_POSITION: DVec3 = DVec3::new(1.5, 64.0, 8.5);
    const INTERACTION_RANGE: i32 = 8;
    const SPEED_MODIFIER: f32 = 0.5;
    const STOP_DISTANCE: i32 = 2;

    fn activities() -> Vec<ActivityData<CowEntity>> {
        vec![ActivityData::create(
            Activity::IDLE,
            0,
            vec![Box::new(InteractWith::of(
                &vanilla_entities::COW,
                INTERACTION_RANGE,
                &memory::INTERACTION_TARGET,
                SPEED_MODIFIER,
                STOP_DISTANCE,
            ))],
        )]
    }

    /// Vanilla villagers also register the breeding partner some interactions pick.
    static MEMORIES: [MemoryKey; 1] = [memory::BREED_TARGET.key()];
    static PROVIDER: BrainProvider<CowEntity> =
        BrainProvider::with_memories(&MEMORIES, &[], activities);

    struct Field {
        fixture: TestWorld,
        body: Arc<CowEntity>,
        entity: SharedEntity,
    }

    impl Field {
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

        /// A living mob of `entity_type` `distance` blocks east of the body.
        fn spawn(&self, entity_type: EntityTypeRef, distance: f64) -> Arc<CowEntity> {
            spawn_in(&self.fixture.world, entity_type, distance)
        }

        fn see(&self, entities: &[&Arc<CowEntity>]) {
            self.body.living_base().brain().set_memory(
                &memory::NEAREST_VISIBLE_LIVING_ENTITIES,
                NearestVisibleLivingEntities::new(LivingEntityList::new(
                    entities
                        .iter()
                        .map(|entity| {
                            LivingEntityHandle::new(Arc::<CowEntity>::clone(entity))
                                .expect("cows are living")
                        })
                        .collect(),
                )),
            );
        }

        fn interaction_target(&self) -> Option<i32> {
            self.body
                .living_base()
                .brain()
                .get_memory(&memory::INTERACTION_TARGET)
                .map(|target| target.id())
        }
    }

    /// A cow body stands in for mobs of any type: only the type is checked.
    fn spawn_in(world: &Arc<World>, entity_type: EntityTypeRef, distance: f64) -> Arc<CowEntity> {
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

    /// The tracked entity's id and whether its eyes rather than its feet are tracked.
    fn tracked_entity(tracker: &PositionTracker) -> Option<(i32, bool)> {
        let PositionTracker::Entity(entity_tracker) = tracker else {
            return None;
        };
        let entity = entity_tracker.entity();
        Some((
            entity.id(),
            tracker.current_position().y > entity.position().y,
        ))
    }

    #[test]
    fn the_closest_visible_mob_of_the_type_in_range_becomes_the_target() {
        let field = Field::new("interact_with_closest");
        let villager = field.spawn(&vanilla_entities::VILLAGER, 2.0);
        let cow = field.spawn(&vanilla_entities::COW, 3.0);
        let far_cow = field.spawn(&vanilla_entities::COW, 5.0);
        field.see(&[&villager, &cow, &far_cow]);
        let mut behavior = InteractWith::of(
            &vanilla_entities::COW,
            INTERACTION_RANGE,
            &memory::INTERACTION_TARGET,
            SPEED_MODIFIER,
            STOP_DISTANCE,
        );

        assert!(behavior.try_start(&field.ctx()));

        assert_eq!(field.interaction_target(), Some(cow.id()));
        let brain = field.body.living_base().brain();
        let look = brain
            .get_memory(&memory::LOOK_TARGET)
            .expect("looks at the cow");
        assert_eq!(tracked_entity(&look), Some((cow.id(), true)), "at its eyes");
        let walk: WalkTarget = brain.get_memory(&memory::WALK_TARGET).expect("walks over");
        assert_eq!(
            tracked_entity(walk.target()),
            Some((cow.id(), false)),
            "to its feet"
        );
        assert_eq!(walk.speed_modifier(), SPEED_MODIFIER);
        assert_eq!(walk.close_enough_dist(), STOP_DISTANCE);
    }

    #[test]
    fn a_visible_mob_out_of_range_still_runs_the_behavior_without_a_target() {
        let field = Field::new("interact_with_out_of_range");
        let mut behavior = InteractWith::of(
            &vanilla_entities::COW,
            INTERACTION_RANGE,
            &memory::INTERACTION_TARGET,
            SPEED_MODIFIER,
            STOP_DISTANCE,
        );
        let villager = field.spawn(&vanilla_entities::VILLAGER, 2.0);
        field.see(&[&villager]);
        assert!(!behavior.try_start(&field.ctx()), "no cow in sight");

        let far_cow = field.spawn(&vanilla_entities::COW, 8.5);
        field.see(&[&villager, &far_cow]);
        assert!(behavior.try_start(&field.ctx()));
        assert_eq!(field.interaction_target(), None);
        assert!(
            !field
                .body
                .living_base()
                .brain()
                .has_memory_value(&memory::WALK_TARGET)
        );
    }

    #[test]
    fn filters_and_an_ongoing_walk_hold_the_behavior_back() {
        let field = Field::new("interact_with_filters");
        let calf = field.spawn(&vanilla_entities::COW, 2.0);
        calf.set_baby(true);
        let cow = field.spawn(&vanilla_entities::COW, 3.0);
        field.see(&[&calf, &cow]);

        let mut refusing = InteractWith::of_filtered(
            &vanilla_entities::COW,
            INTERACTION_RANGE,
            |_: &CowEntity| false,
            |_| true,
            &memory::INTERACTION_TARGET,
            SPEED_MODIFIER,
            STOP_DISTANCE,
        );
        assert!(!refusing.try_start(&field.ctx()), "the body filter refuses");

        let mut adults_only = InteractWith::of_filtered(
            &vanilla_entities::COW,
            INTERACTION_RANGE,
            |_: &CowEntity| true,
            |target| !target.is_baby(),
            &memory::BREED_TARGET,
            SPEED_MODIFIER,
            STOP_DISTANCE,
        );
        assert!(adults_only.try_start(&field.ctx()));
        let brain = field.body.living_base().brain();
        assert!(
            brain.is_memory_value(&memory::BREED_TARGET, |target| target.is(cow.as_ref())),
            "the calf fails the target filter"
        );

        assert!(brain.has_memory_value(&memory::WALK_TARGET));
        let mut behavior = InteractWith::of(
            &vanilla_entities::COW,
            INTERACTION_RANGE,
            &memory::INTERACTION_TARGET,
            SPEED_MODIFIER,
            STOP_DISTANCE,
        );
        assert!(
            !behavior.try_start(&field.ctx()),
            "an ongoing walk is not interrupted"
        );
    }
}
