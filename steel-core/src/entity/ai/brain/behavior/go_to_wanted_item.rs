//! Vanilla `GoToWantedItem`.

use std::sync::Arc;

use super::{
    BehaviorBuilder, BehaviorContext, BehaviorControl, EntityTracker, MemoryCondition, present,
    registered,
};
use crate::entity::ai::brain::Brain;
use crate::entity::ai::brain::memory::{self, MemoryKey, MemoryStatus, WalkTarget};
use crate::entity::{Entity as _, LivingEntity, Mob};

/// The wanted item is walked onto exactly.
const ITEM_CLOSE_ENOUGH_DISTANCE: i32 = 0;

/// Walks to the closest wanted item in sight (vanilla `GoToWantedItem`).
pub struct GoToWantedItem;

impl GoToWantedItem {
    /// Walks at `speed_modifier` to a wanted item closer than `max_dist_to_walk` blocks,
    /// replacing an ongoing walk only if `interrupt_ongoing_walk`.
    pub fn create<E: LivingEntity>(
        speed_modifier: f32,
        interrupt_ongoing_walk: bool,
        max_dist_to_walk: i32,
    ) -> impl BehaviorControl<E> {
        Self::create_if(
            |_: &E| true,
            speed_modifier,
            interrupt_ongoing_walk,
            max_dist_to_walk,
        )
    }

    /// Like [`Self::create`], only while `predicate` holds for the body.
    pub fn create_if<E: LivingEntity>(
        predicate: impl Fn(&E) -> bool + Send + Sync,
        speed_modifier: f32,
        interrupt_ongoing_walk: bool,
        max_dist_to_walk: i32,
    ) -> impl BehaviorControl<E> {
        let max_dist_to_walk = f64::from(max_dist_to_walk);
        BehaviorBuilder::create(
            (
                registered(&memory::LOOK_TARGET),
                WalkCondition {
                    interrupt_ongoing_walk,
                },
                present(&memory::NEAREST_VISIBLE_WANTED_ITEM),
                registered(&memory::ITEM_PICKUP_COOLDOWN_TICKS),
            ),
            move |ctx: &BehaviorContext<'_, E>, (look_target, (), wanted_item, cooldown)| {
                let body = ctx.body;
                let Some(item) = wanted_item.get().item() else {
                    return false;
                };
                if cooldown.try_get().is_some()
                    || !predicate(body)
                    || item.distance_to_sqr(body.position()) >= max_dist_to_walk * max_dist_to_walk
                    || !ctx
                        .world
                        .is_block_within_world_border(item.block_position())
                    || !body.as_mob().is_some_and(Mob::can_pick_up_loot)
                {
                    return false;
                }

                let brain = ctx.brain();
                let entity = Arc::clone(wanted_item.get().entity());
                let target = WalkTarget::to_entity(
                    Arc::clone(&entity),
                    speed_modifier,
                    ITEM_CLOSE_ENOUGH_DISTANCE,
                );
                look_target.set(brain, EntityTracker::new(entity, true).into());
                brain.set_memory(&memory::WALK_TARGET, target);
                true
            },
        )
    }
}

/// Vanilla's walk condition: `registered(WALK_TARGET)` when interrupting ongoing walks,
/// otherwise `absent(WALK_TARGET)`. Its accessor is unused, as the trigger sets the
/// walk target through the brain either way.
struct WalkCondition {
    interrupt_ongoing_walk: bool,
}

impl MemoryCondition for WalkCondition {
    type Accessor = ();

    fn memory(&self) -> MemoryKey {
        memory::WALK_TARGET.key()
    }

    fn status(&self) -> MemoryStatus {
        if self.interrupt_ongoing_walk {
            MemoryStatus::Registered
        } else {
            MemoryStatus::ValueAbsent
        }
    }

    fn bind(&self, brain: &Brain) -> Option<()> {
        brain
            .check_memory(&memory::WALK_TARGET, self.status())
            .then_some(())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use glam::DVec3;
    use steel_registry::item_stack::ItemStack;
    use steel_registry::{init_vanilla_registry, vanilla_entities, vanilla_items};
    use steel_utils::{BlockPos, ChunkPos};

    use super::GoToWantedItem;
    use crate::entity::ai::brain::behavior::{BehaviorContext, BehaviorControl, PositionTracker};
    use crate::entity::ai::brain::memory::{self, ItemEntityHandle, MemoryKey, WalkTarget};
    use crate::entity::ai::brain::{ActivityData, BrainProvider};
    use crate::entity::entities::{CowEntity, ItemEntity};
    use crate::entity::{Entity as _, LivingEntity as _, Mob as _, SharedEntity, next_entity_id};
    use crate::test_support::{TestWorld, fresh_test_world, insert_ready_full_chunk};

    const BODY_POSITION: DVec3 = DVec3::new(8.5, 64.0, 8.5);
    const ITEM_DISTANCE: f64 = 3.0;
    const SPEED_MODIFIER: f32 = 0.75;
    const MAX_DIST_TO_WALK: i32 = 4;

    static MEMORIES: [MemoryKey; 4] = [
        memory::LOOK_TARGET.key(),
        memory::WALK_TARGET.key(),
        memory::NEAREST_VISIBLE_WANTED_ITEM.key(),
        memory::ITEM_PICKUP_COOLDOWN_TICKS.key(),
    ];
    static PROVIDER: BrainProvider<CowEntity> =
        BrainProvider::with_memories(&MEMORIES, &[], Vec::<ActivityData<_>>::new);

    struct Field {
        fixture: TestWorld,
        body: Arc<CowEntity>,
        entity: SharedEntity,
        item: Arc<ItemEntity>,
    }

    impl Field {
        /// A body that may pick up loot, wanting an item [`ITEM_DISTANCE`] blocks away.
        fn new(key: &'static str) -> Self {
            init_vanilla_registry();
            let fixture = fresh_test_world(key);
            let world = &fixture.world;
            insert_ready_full_chunk(world, ChunkPos::new(0, 0));
            let body = Arc::new(CowEntity::new(
                &vanilla_entities::VILLAGER,
                next_entity_id(),
                BODY_POSITION,
                Arc::downgrade(world),
            ));
            body.set_can_pick_up_loot(true);
            PROVIDER.make_brain(body.living_base().brain());
            let item = Arc::new(ItemEntity::with_item_and_velocity(
                &vanilla_entities::ITEM,
                next_entity_id(),
                BODY_POSITION + DVec3::new(ITEM_DISTANCE, 0.0, 0.0),
                ItemStack::new(&vanilla_items::BREAD),
                DVec3::ZERO,
                Arc::downgrade(world),
            ));
            world
                .try_add_entity(Arc::<ItemEntity>::clone(&item))
                .expect("the item attaches to the loaded chunk");
            body.living_base().brain().set_memory(
                &memory::NEAREST_VISIBLE_WANTED_ITEM,
                ItemEntityHandle::new(Arc::<ItemEntity>::clone(&item))
                    .expect("item entities make item handles"),
            );
            let entity: SharedEntity = Arc::<CowEntity>::clone(&body);
            Self {
                fixture,
                body,
                entity,
                item,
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

        fn walk_target(&self) -> Option<WalkTarget> {
            self.body
                .living_base()
                .brain()
                .get_memory(&memory::WALK_TARGET)
        }
    }

    /// Whether `tracker` follows `item`'s eye height rather than its feet, if it follows
    /// `item` at all.
    fn tracks(tracker: &PositionTracker, item: &ItemEntity) -> Option<bool> {
        let PositionTracker::Entity(entity_tracker) = tracker else {
            return None;
        };
        (entity_tracker.entity().id() == item.id())
            .then(|| tracker.current_position().y > item.position().y)
    }

    #[test]
    fn the_body_walks_to_a_wanted_item_close_enough() {
        let field = Field::new("go_to_wanted_item_walks");
        let mut behavior = GoToWantedItem::create(SPEED_MODIFIER, false, MAX_DIST_TO_WALK);

        assert!(behavior.try_start(&field.ctx()));

        let walk = field.walk_target().expect("walks to the item");
        assert_eq!(
            tracks(walk.target(), &field.item),
            Some(false),
            "to its feet"
        );
        assert_eq!(walk.speed_modifier(), SPEED_MODIFIER);
        assert_eq!(walk.close_enough_dist(), 0);
        let look = field
            .body
            .living_base()
            .brain()
            .get_memory(&memory::LOOK_TARGET)
            .expect("looks at the item");
        assert_eq!(tracks(&look, &field.item), Some(true), "at its eye height");
    }

    #[test]
    fn distance_cooldown_loot_rules_and_the_predicate_hold_the_body_back() {
        let field = Field::new("go_to_wanted_item_refuses");
        let brain = field.body.living_base().brain();

        let mut too_short = GoToWantedItem::create(SPEED_MODIFIER, false, 3);
        assert!(
            !too_short.try_start(&field.ctx()),
            "the item must be strictly closer than the walking distance"
        );

        let mut refusing = GoToWantedItem::create_if(
            |_: &CowEntity| false,
            SPEED_MODIFIER,
            false,
            MAX_DIST_TO_WALK,
        );
        assert!(!refusing.try_start(&field.ctx()));

        let mut behavior = GoToWantedItem::create(SPEED_MODIFIER, false, MAX_DIST_TO_WALK);
        brain.set_memory(&memory::ITEM_PICKUP_COOLDOWN_TICKS, 1);
        assert!(
            !behavior.try_start(&field.ctx()),
            "picking up is cooling down"
        );
        brain.erase_memory(&memory::ITEM_PICKUP_COOLDOWN_TICKS);

        field.body.set_can_pick_up_loot(false);
        assert!(
            !behavior.try_start(&field.ctx()),
            "the body may not pick up loot"
        );
    }

    #[test]
    fn only_interrupting_variants_replace_an_ongoing_walk() {
        let field = Field::new("go_to_wanted_item_interrupts");
        let brain = field.body.living_base().brain();
        let elsewhere = WalkTarget::to_block(BlockPos::new(0, 64, 0), 1.0, 0);
        brain.set_memory(&memory::WALK_TARGET, elsewhere);

        let mut patient = GoToWantedItem::create(SPEED_MODIFIER, false, MAX_DIST_TO_WALK);
        assert!(!patient.try_start(&field.ctx()));

        let mut eager = GoToWantedItem::create(SPEED_MODIFIER, true, MAX_DIST_TO_WALK);
        assert!(eager.try_start(&field.ctx()));
        let walk = field.walk_target().expect("walks to the item");
        assert_eq!(tracks(walk.target(), &field.item), Some(false));
    }
}
