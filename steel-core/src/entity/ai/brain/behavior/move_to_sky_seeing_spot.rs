//! Vanilla `MoveToSkySeeingSpot`.

use glam::DVec3;
use steel_utils::BlockPos;

use super::{BehaviorBuilder, BehaviorContext, BehaviorControl, absent};
use crate::chunk::heightmap::HeightmapType;
use crate::entity::LivingEntity;
use crate::entity::ai::brain::memory::{self, WalkTarget};
use crate::world::World;

/// Random spots tried per search (vanilla's literal `10`).
const OUTDOOR_POSITION_ATTEMPTS: usize = 10;
/// Spots are drawn this many blocks either way horizontally, the far edge excluded.
const OUTDOOR_HORIZONTAL_RADIUS: i32 = 10;
/// Spots are drawn this many blocks either way vertically, the top edge excluded.
const OUTDOOR_VERTICAL_RADIUS: i32 = 3;
/// The walk ends exactly on the chosen block.
const WALK_TARGET_CLOSE_ENOUGH_DIST: i32 = 0;

/// Heads outdoors from under a roof (vanilla `MoveToSkySeeingSpot`).
pub struct MoveToSkySeeingSpot;

impl MoveToSkySeeingSpot {
    /// While the body cannot see the sky, walks at `speed_modifier` to a random nearby
    /// spot that can.
    pub fn create<E: LivingEntity>(speed_modifier: f32) -> impl BehaviorControl<E> {
        BehaviorBuilder::create(
            (absent(&memory::WALK_TARGET),),
            move |ctx: &BehaviorContext<'_, E>, (walk_target,)| {
                if ctx.world.can_see_sky(ctx.body.block_position()) {
                    return false;
                }

                if let Some(pos) = Self::get_outdoor_position(ctx.world, ctx.body) {
                    walk_target.set(
                        ctx.brain(),
                        WalkTarget::to_position(pos, speed_modifier, WALK_TARGET_CLOSE_ENOUGH_DIST),
                    );
                }
                true
            },
        )
    }

    fn get_outdoor_position(world: &World, body: &impl LivingEntity) -> Option<DVec3> {
        let pos = body.block_position();
        (0..OUTDOOR_POSITION_ATTEMPTS)
            .map(|_| {
                pos.offset(
                    rand::random_range(-OUTDOOR_HORIZONTAL_RADIUS..OUTDOOR_HORIZONTAL_RADIUS),
                    rand::random_range(-OUTDOOR_VERTICAL_RADIUS..OUTDOOR_VERTICAL_RADIUS),
                    rand::random_range(-OUTDOOR_HORIZONTAL_RADIUS..OUTDOOR_HORIZONTAL_RADIUS),
                )
            })
            .find(|&random_pos| Self::has_no_blocks_above(world, body, random_pos))
            .map(|random_pos| random_pos.get_bottom_center())
    }

    /// Whether `target` sees the sky and nothing above it rises over `body`'s feet.
    #[must_use]
    pub fn has_no_blocks_above(
        world: &World,
        body: &(impl LivingEntity + ?Sized),
        target: BlockPos,
    ) -> bool {
        world.can_see_sky(target)
            && f64::from(
                world
                    .heightmap_pos(HeightmapType::MotionBlocking, target)
                    .y(),
            ) <= body.position().y
    }
}

#[cfg(test)]
mod tests {
    use steel_registry::vanilla_blocks;
    use steel_utils::BlockPos;

    use super::super::poi_walk_test_fixture::{
        FLOOR_Y, Fixture, TICK_LIMIT, memories_only, on_floor,
    };
    use super::MoveToSkySeeingSpot;
    use crate::entity::Entity as _;
    use crate::entity::ai::brain::BrainProvider;
    use crate::entity::ai::brain::memory::{self, MemoryKey};
    use crate::entity::entities::GoatEntity;

    static MEMORIES: [MemoryKey; 1] = [memory::WALK_TARGET.key()];
    static PROVIDER: BrainProvider<GoatEntity> = memories_only(&MEMORIES);
    const SPEED: f32 = 0.5;
    const ROOF_Y: i32 = FLOOR_Y + 3;

    fn fixture(key: &'static str) -> Fixture {
        Fixture::new(key, &PROVIDER, -1..=1, on_floor(8.5, 8.5))
    }

    #[test]
    fn heads_outdoors_from_under_a_roof() {
        let fixture = fixture("sky_seeing_spot_indoors");
        let start = fixture.goat.block_position();
        for x in -2..=2 {
            for z in -2..=2 {
                fixture.set_block(
                    BlockPos::new(start.x() + x, ROOF_Y, start.z() + z),
                    vanilla_blocks::STONE.default_state(),
                );
            }
        }
        fixture.world().chunk_map.broadcast_changed_chunks();
        let mut behavior = MoveToSkySeeingSpot::create(SPEED);

        let walk_target = (0..TICK_LIMIT)
            .find_map(|_| {
                assert!(fixture.try_start(&mut behavior));
                fixture.brain().get_memory(&memory::WALK_TARGET)
            })
            .expect("an outdoor spot");

        let target = walk_target.target().current_block_position();
        assert!(
            fixture.world().can_see_sky(target),
            "{target:?} is outdoors"
        );
        assert_eq!(walk_target.close_enough_dist(), 0);
    }

    #[test]
    fn stays_put_under_the_open_sky() {
        let fixture = fixture("sky_seeing_spot_outdoors");

        assert!(!fixture.try_start(&mut MoveToSkySeeingSpot::create(SPEED)));
    }
}
