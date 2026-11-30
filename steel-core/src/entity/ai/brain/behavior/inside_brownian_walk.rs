//! Vanilla `InsideBrownianWalk`.

use std::sync::Arc;

use rand::seq::SliceRandom as _;
use steel_utils::{BlockPos, Direction};

use super::{BehaviorBuilder, BehaviorContext, BehaviorControl, absent};
use crate::entity::ai::brain::memory::{self, WalkTarget};
use crate::entity::{Entity, PathfinderMob};
use crate::physics::WorldCollisionProvider;
use crate::world::World;

/// The walk ends exactly on the chosen block.
const WALK_TARGET_CLOSE_ENOUGH_DIST: i32 = 0;

/// Shuffles about indoors, onto a neighboring block the body can stand on (vanilla
/// `InsideBrownianWalk`).
pub struct InsideBrownianWalk;

impl InsideBrownianWalk {
    /// While the body cannot see the sky, walks at `speed_modifier` to a random
    /// neighboring block, one of those within a block of the body, that it can stand on.
    pub fn create<E: PathfinderMob>(speed_modifier: f32) -> impl BehaviorControl<E> {
        BehaviorBuilder::create(
            (absent(&memory::WALK_TARGET),),
            move |ctx: &BehaviorContext<'_, E>, (walk_target,)| {
                let world = ctx.world;
                let body = ctx.body;
                let body_pos = body.block_position();
                if world.can_see_sky(body_pos) {
                    return false;
                }

                let mut poses: Vec<BlockPos> =
                    BlockPos::between_closed(body_pos.offset(-1, -1, -1), body_pos.offset(1, 1, 1))
                        .collect();
                poses.shuffle(&mut rand::rng());
                // Vanilla checks the body's own box, not the candidate's.
                let target = poses
                    .into_iter()
                    .filter(|&pos| !world.can_see_sky(pos))
                    .filter(|&pos| Self::loaded_and_entity_can_stand_on(world, pos, body))
                    .find(|_| Self::no_collision(world, body));
                if let Some(target) = target {
                    walk_target.set(
                        ctx.brain(),
                        WalkTarget::to_block(target, speed_modifier, WALK_TARGET_CLOSE_ENOUGH_DIST),
                    );
                }
                true
            },
        )
    }

    /// Vanilla `Level.loadedAndEntityCanStandOn`: `pos` is in a loaded chunk and its top
    /// face is full for `entity`.
    fn loaded_and_entity_can_stand_on(world: &World, pos: BlockPos, entity: &impl Entity) -> bool {
        world.loaded_and_entity_can_stand_on_face(
            pos,
            entity.as_entity_event_source(),
            Direction::Up,
        )
    }

    /// Vanilla `Level.noCollision(entity)`: nothing collides with `entity`'s box.
    fn no_collision(world: &Arc<World>, entity: &impl Entity) -> bool {
        !WorldCollisionProvider::for_entity(world, entity.as_entity_event_source())
            .has_entity_context_collision(
                entity.bounding_box(),
                entity.position().y,
                entity.is_descending(),
            )
    }
}

#[cfg(test)]
mod tests {
    use steel_registry::vanilla_blocks;
    use steel_utils::BlockPos;

    use super::super::poi_walk_test_fixture::{FLOOR_Y, Fixture, memories_only, on_floor};
    use super::InsideBrownianWalk;
    use crate::entity::Entity as _;
    use crate::entity::ai::brain::BrainProvider;
    use crate::entity::ai::brain::memory::{self, MemoryKey};
    use crate::entity::entities::GoatEntity;

    static MEMORIES: [MemoryKey; 1] = [memory::WALK_TARGET.key()];
    static PROVIDER: BrainProvider<GoatEntity> = memories_only(&MEMORIES);
    const SPEED: f32 = 0.5;
    const ROOF_Y: i32 = FLOOR_Y + 3;

    fn fixture(key: &'static str) -> Fixture {
        Fixture::new(key, &PROVIDER, 0..=0, on_floor(8.5, 8.5))
    }

    #[test]
    fn shuffles_onto_a_neighboring_floor_block_indoors() {
        let fixture = fixture("brownian_walk_indoors");
        let start = fixture.goat.block_position();
        for x in -1..=1 {
            for z in -1..=1 {
                fixture.set_block(
                    BlockPos::new(start.x() + x, ROOF_Y, start.z() + z),
                    vanilla_blocks::STONE.default_state(),
                );
            }
        }
        fixture.world().chunk_map.broadcast_changed_chunks();
        assert!(!fixture.world().can_see_sky(start));

        assert!(fixture.try_start(&mut InsideBrownianWalk::create(SPEED)));

        let walk_target = fixture
            .brain()
            .get_memory(&memory::WALK_TARGET)
            .expect("a walk target");
        let target = walk_target.target().current_block_position();
        assert_eq!(target.y(), FLOOR_Y, "the floor block is the target");
        assert!(
            (target.x() - start.x()).abs() <= 1 && (target.z() - start.z()).abs() <= 1,
            "{target:?} neighbors {start:?}"
        );
        assert_eq!(walk_target.close_enough_dist(), 0);
    }

    #[test]
    fn stays_put_under_the_open_sky() {
        let fixture = fixture("brownian_walk_outdoors");

        assert!(!fixture.try_start(&mut InsideBrownianWalk::create(SPEED)));
    }
}
