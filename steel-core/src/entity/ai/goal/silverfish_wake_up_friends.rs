//! Vanilla `Silverfish.SilverfishWakeUpFriendsGoal`: after a hurt silverfish's
//! countdown runs out, it breaks nearby infested blocks to release more silverfish.

use std::iter;

use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::vanilla_game_rules::MOB_GRIEFING;
use steel_utils::Downcast as _;
use steel_utils::types::UpdateFlags;

use super::reduced_tick_delay;
use super::selector::{Goal, GoalControls};
use crate::behavior::BLOCK_BEHAVIORS;
use crate::entity::entities::SilverfishEntity;
use crate::entity::{PathfinderMob, SharedEntity};

/// Goal ticks between the hurt notification and the infested-block search
/// (vanilla `adjustedTickDelay(20)`; the goal does not tick every game tick).
pub(crate) const LOOK_FOR_FRIENDS_DELAY: i32 = reduced_tick_delay(20);
/// Horizontal search radius around the silverfish, in blocks.
const SEARCH_HORIZONTAL_RANGE: i32 = 10;
/// Vertical search radius around the silverfish, in blocks.
const SEARCH_VERTICAL_RANGE: i32 = 5;

/// Wakes infested blocks around a silverfish once its hurt countdown expires.
///
/// Vanilla keeps the `lookForFriends` countdown on the goal and lets the silverfish
/// call `notifyHurt` through a goal reference. Steel's goal selector owns boxed goals
/// the entity cannot reach, so the countdown lives on [`SilverfishEntity`] and this
/// goal reaches it through keyed downcasting.
pub(crate) struct SilverfishWakeUpFriendsGoal;

impl SilverfishWakeUpFriendsGoal {
    /// Creates the goal.
    #[must_use]
    pub(crate) const fn new() -> Self {
        Self
    }
}

impl Goal for SilverfishWakeUpFriendsGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::EMPTY
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        mob.downcast_ref::<SilverfishEntity>()
            .is_some_and(|silverfish| silverfish.look_for_friends() > 0)
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, _entity: &SharedEntity) {
        let Some(silverfish) = mob.downcast_ref::<SilverfishEntity>() else {
            return;
        };
        if silverfish.decrement_look_for_friends() > 0 {
            return;
        }
        let Some(world) = mob.level() else {
            return;
        };

        let base_pos = mob.block_position();
        for y_off in search_offsets(SEARCH_VERTICAL_RANGE) {
            for x_off in search_offsets(SEARCH_HORIZONTAL_RANGE) {
                for z_off in search_offsets(SEARCH_HORIZONTAL_RANGE) {
                    let test_pos = base_pos.offset(x_off, y_off, z_off);
                    let state = world.get_block_state(test_pos);
                    let Some(infested_block) = BLOCK_BEHAVIORS
                        .get_behavior(state.get_block())
                        .as_infested_block()
                    else {
                        continue;
                    };

                    if world.get_game_rule(&MOB_GRIEFING) {
                        world.destroy_block_by_entity(test_pos, true, mob.as_entity_event_source());
                    } else {
                        world.set_block(
                            test_pos,
                            infested_block.host_state_by_infested(world.get_block_state(test_pos)),
                            UpdateFlags::UPDATE_ALL,
                        );
                    }

                    if rand::random::<bool>() {
                        return;
                    }
                }
            }
        }
    }
}

/// Vanilla's center-out search order: `0, 1, -1, 2, -2, ..., range, -range`.
fn search_offsets(range: i32) -> impl Iterator<Item = i32> {
    iter::once(0).chain((1..=range).flat_map(|offset| [offset, -offset]))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use glam::DVec3;
    use steel_registry::{
        init_vanilla_registry, vanilla_blocks, vanilla_damage_types, vanilla_entities,
        vanilla_game_rules,
    };
    use steel_utils::{BlockPos, ChunkPos, WorldAabb};

    use super::*;
    use crate::behavior::init_behaviors;
    use crate::entity::damage::DamageSource;
    use crate::entity::{LivingEntity as _, init_entities, next_entity_id};
    use crate::test_support::{TestWorld, fresh_test_world, insert_ready_full_chunk};
    use crate::world::World;

    const INFESTED_POS: BlockPos = BlockPos::new(10, 64, 8);

    fn hurt_silverfish_beside_infested_stone(
        name: &'static str,
    ) -> (TestWorld, Arc<SilverfishEntity>, SharedEntity) {
        init_vanilla_registry();
        init_behaviors();
        init_entities();
        let fixture = fresh_test_world(name);
        let world = &fixture.world;
        insert_ready_full_chunk(world, ChunkPos::new(0, 0));
        assert!(world.set_block(
            INFESTED_POS,
            vanilla_blocks::INFESTED_STONE_BRICKS.default_state(),
            UpdateFlags::UPDATE_ALL,
        ));

        let silverfish = Arc::new(SilverfishEntity::new(
            &vanilla_entities::SILVERFISH,
            next_entity_id(),
            DVec3::new(6.5, 64.0, 8.5),
            Arc::downgrade(world),
        ));
        let entity: SharedEntity = Arc::<SilverfishEntity>::clone(&silverfish);
        world
            .try_add_entity(Arc::clone(&entity))
            .expect("silverfish should attach to the loaded chunk");
        silverfish.hurt_server(
            world,
            &DamageSource::environment(&vanilla_damage_types::MAGIC),
            1.0,
        );
        (fixture, silverfish, entity)
    }

    fn silverfish_count(world: &World) -> usize {
        world
            .get_entities_in_aabb_matching(
                &WorldAabb::new(0.0, 60.0, 0.0, 16.0, 70.0, 16.0),
                |entity| entity.entity_type() == &vanilla_entities::SILVERFISH,
            )
            .len()
    }

    /// Runs the goal until the countdown expires, checking nothing happens before then.
    fn run_until_search(
        goal: &mut SilverfishWakeUpFriendsGoal,
        silverfish: &SilverfishEntity,
        entity: &SharedEntity,
        world: &World,
    ) {
        assert!(goal.can_use(silverfish));
        goal.start(silverfish);
        for _ in 1..LOOK_FOR_FRIENDS_DELAY {
            goal.tick(silverfish, entity);
        }
        assert_eq!(
            world.get_block_state(INFESTED_POS),
            vanilla_blocks::INFESTED_STONE_BRICKS.default_state(),
            "the search waits for the full countdown"
        );
        goal.tick(silverfish, entity);
        assert!(!goal.can_continue_to_use(silverfish));
    }

    #[test]
    fn expired_countdown_breaks_nearby_infested_blocks_into_silverfish() {
        let (fixture, silverfish, entity) =
            hurt_silverfish_beside_infested_stone("silverfish_wake_up_friends_griefing");
        let world = &fixture.world;
        let mut goal = SilverfishWakeUpFriendsGoal::new();

        run_until_search(&mut goal, &silverfish, &entity, world);

        assert!(world.get_block_state(INFESTED_POS).is_air());
        assert_eq!(silverfish_count(world), 2);
    }

    #[test]
    fn without_mob_griefing_infested_blocks_revert_to_their_host() {
        let (fixture, silverfish, entity) =
            hurt_silverfish_beside_infested_stone("silverfish_wake_up_friends_no_griefing");
        let world = &fixture.world;
        assert!(world.set_game_rule(&vanilla_game_rules::MOB_GRIEFING, false));
        let mut goal = SilverfishWakeUpFriendsGoal::new();

        run_until_search(&mut goal, &silverfish, &entity, world);

        assert_eq!(
            world.get_block_state(INFESTED_POS),
            vanilla_blocks::STONE_BRICKS.default_state()
        );
        assert_eq!(silverfish_count(world), 1);
    }

    #[test]
    fn search_runs_outward_from_the_center() {
        assert_eq!(search_offsets(2).collect::<Vec<_>>(), [0, 1, -1, 2, -2],);
    }
}
