//! Vanilla `PatrolSpawner`: now and then by day, a pillager patrol turns up near a player
//! who is away from any village.

use std::sync::Arc;

use glam::DVec3;
use steel_registry::{vanilla_entities, vanilla_game_rules};
use steel_utils::BlockPos;
use steel_utils::random::{Random as _, RandomSource};

use super::CustomSpawner;
use crate::chunk::heightmap::HeightmapType;
use crate::entity::entities::PillagerEntity;
use crate::entity::raid::check_patrolling_monster_spawn_rules;
use crate::entity::{ENTITIES, Entity as _, EntitySpawnReason, runtime_random};
use crate::fluid::get_fluid_state_from_block;
use crate::world::natural_spawner::NaturalSpawner;
use crate::world::{LevelReader as _, World};

/// Vanilla `nextTick += 12000 + random.nextInt(1200)`: ten to eleven minutes apart.
const TICK_DELAY: i32 = 12_000;
const TICK_DELAY_SPREAD: i32 = 1200;
/// Vanilla `random.nextInt(5) == 0`.
const SPAWN_ONE_IN: i32 = 5;
/// Vanilla `isCloseToVillage(player.blockPosition(), 2)`.
const VILLAGE_SECTION_DISTANCE: i32 = 2;
/// Vanilla `(24 + random.nextInt(24))` blocks out on each axis.
const MIN_OFFSET: i32 = 24;
const OFFSET_SPREAD: i32 = 24;
/// Vanilla `hasChunksAt(x - 10, z - 10, x + 10, z + 10)`.
const LOADED_MARGIN: i32 = 10;
/// Vanilla `random.nextInt(5) - random.nextInt(5)` between patrol members.
const MEMBER_SPREAD: i32 = 5;

/// Vanilla `PatrolSpawner`.
pub(crate) struct PatrolSpawner {
    next_tick: i32,
}

impl PatrolSpawner {
    pub(crate) const fn new() -> Self {
        Self { next_tick: 0 }
    }

    /// One spawner tick, rolling with `random` as vanilla rolls with the level's random.
    pub(crate) fn tick_with_random(
        &mut self,
        world: &Arc<World>,
        spawn_enemies: bool,
        random: &mut RandomSource,
    ) {
        if !spawn_enemies || !world.get_game_rule(&vanilla_game_rules::SPAWN_PATROLS) {
            return;
        }
        self.next_tick -= 1;
        if self.next_tick > 0 {
            return;
        }
        self.next_tick += TICK_DELAY + random.next_i32_bounded(TICK_DELAY_SPREAD);
        if !world.is_bright_outside() || random.next_i32_bounded(SPAWN_ONE_IN) != 0 {
            return;
        }
        let mut players = Vec::new();
        world.players.iter_players(|_, player| {
            players.push(Arc::clone(player));
            true
        });
        let Some(count) = i32::try_from(players.len())
            .ok()
            .filter(|&count| count >= 1)
        else {
            return;
        };
        let player = &players[random.next_i32_bounded(count) as usize];
        if player.is_spectator() {
            return;
        }
        let player_pos = player.block_position();
        if world.is_close_to_village(player_pos, VILLAGE_SECTION_DISTANCE) {
            return;
        }
        let x = (MIN_OFFSET + random.next_i32_bounded(OFFSET_SPREAD))
            * if random.next_bool() { -1 } else { 1 };
        let z = (MIN_OFFSET + random.next_i32_bounded(OFFSET_SPREAD))
            * if random.next_bool() { -1 } else { 1 };
        let mut spawn_pos = player_pos.offset(x, 0, z);
        if !world.has_chunks_at(
            spawn_pos.x() - LOADED_MARGIN,
            spawn_pos.z() - LOADED_MARGIN,
            spawn_pos.x() + LOADED_MARGIN,
            spawn_pos.z() + LOADED_MARGIN,
        ) {
            return;
        }
        if !world.can_pillager_patrol_spawn(spawn_pos.get_center()) {
            return;
        }
        let difficulty = world.get_current_difficulty_at(spawn_pos);
        let group_size = difficulty.effective_difficulty().ceil() as i32 + 1;
        for i in 0..group_size {
            let y = world
                .heightmap_pos(HeightmapType::MotionBlockingNoLeaves, spawn_pos)
                .y();
            spawn_pos = BlockPos::new(spawn_pos.x(), y, spawn_pos.z());
            if i == 0 {
                if !Self::spawn_patrol_member(world, spawn_pos, random, true) {
                    break;
                }
            } else {
                Self::spawn_patrol_member(world, spawn_pos, random, false);
            }
            let dx =
                random.next_i32_bounded(MEMBER_SPREAD) - random.next_i32_bounded(MEMBER_SPREAD);
            let dz =
                random.next_i32_bounded(MEMBER_SPREAD) - random.next_i32_bounded(MEMBER_SPREAD);
            spawn_pos = spawn_pos.offset(dx, 0, dz);
        }
    }

    /// Vanilla `spawnPatrolMember`: a pillager on open ground in the dark, the first one
    /// leading.
    fn spawn_patrol_member(
        world: &Arc<World>,
        pos: BlockPos,
        random: &mut RandomSource,
        is_leader: bool,
    ) -> bool {
        let state = world.get_block_state(pos);
        if !NaturalSpawner::is_valid_empty_spawn_block(
            world.as_ref(),
            pos,
            state,
            get_fluid_state_from_block(state),
            &vanilla_entities::PILLAGER,
        ) {
            return false;
        }
        if !check_patrolling_monster_spawn_rules::<PillagerEntity>(
            &vanilla_entities::PILLAGER,
            world,
            EntitySpawnReason::Patrol,
            pos,
            random,
        ) {
            return false;
        }
        let position = DVec3::new(f64::from(pos.x()), f64::from(pos.y()), f64::from(pos.z()));
        let Some(entity) =
            ENTITIES.create(&vanilla_entities::PILLAGER, position, Arc::downgrade(world))
        else {
            return false;
        };
        let (Some(raider), Some(mob)) = (entity.as_raider(), entity.as_mob()) else {
            return false;
        };
        if is_leader {
            raider.set_patrol_leader(true);
            raider.find_patrol_target();
        }
        let _ = mob.finalize_spawn(
            world,
            world.get_current_difficulty_at(pos),
            EntitySpawnReason::Patrol,
            None,
        );
        world.try_add_fresh_entity_with_passengers(entity).is_ok()
    }
}

impl CustomSpawner for PatrolSpawner {
    fn tick(&mut self, world: &Arc<World>, spawn_enemies: bool) {
        self.tick_with_random(world, spawn_enemies, &mut runtime_random());
    }
}

#[cfg(test)]
mod tests {
    use steel_registry::{init_vanilla_registry, vanilla_blocks, vanilla_world_clocks};
    use steel_utils::types::{Difficulty, UpdateFlags};
    use steel_utils::{BlockPos, ChunkPos};

    use super::PatrolSpawner;
    use crate::behavior::init_behaviors;
    use crate::entity::raid::is_ominous_banner;
    use crate::entity::{init_entities, runtime_random};
    use crate::inventory::equipment::EquipmentSlot;
    use crate::test_support::{fresh_test_world, insert_ready_full_chunk};

    /// Vanilla's `early_game` timeline lets patrols spawn from this tick.
    const PATROLS_ALLOWED_TICK: i64 = 120_000;

    #[test]
    fn a_patrol_leader_spawns_with_a_banner_and_a_target() {
        init_vanilla_registry();
        init_behaviors();
        init_entities();
        let fixture = fresh_test_world("patrol_leader");
        let world = &fixture.world;
        insert_ready_full_chunk(world, ChunkPos::new(0, 0));
        world.set_difficulty(Difficulty::Normal);
        let pos = BlockPos::new(8, 64, 8);
        assert!(world.set_block(
            pos.below(),
            vanilla_blocks::STONE.default_state(),
            UpdateFlags::UPDATE_NONE,
        ));

        assert!(PatrolSpawner::spawn_patrol_member(
            world,
            pos,
            &mut runtime_random(),
            true
        ));

        let pillagers = world.get_entities_in_aabb_matching(
            &steel_utils::WorldAabb::new(0.0, 60.0, 0.0, 16.0, 70.0, 16.0),
            |entity| entity.as_raider().is_some(),
        );
        assert_eq!(pillagers.len(), 1);
        let pillager = pillagers[0].as_raider().expect("a pillager is a raider");
        assert!(pillager.is_patrol_leader());
        assert!(pillager.is_patrolling());
        assert!(pillager.has_patrol_target());
        assert!(is_ominous_banner(
            &pillager.equipment_in_slot(EquipmentSlot::Head)
        ));
    }

    #[test]
    fn the_early_game_holds_patrols_back() {
        init_vanilla_registry();
        let fixture = fresh_test_world("patrol_early_game");
        let world = &fixture.world;
        let pos = glam::DVec3::new(8.0, 64.0, 8.0);
        assert!(!world.can_pillager_patrol_spawn(pos));
        world.set_clock_total_ticks(&vanilla_world_clocks::OVERWORLD, PATROLS_ALLOWED_TICK);
        assert!(world.can_pillager_patrol_spawn(pos));
    }
}
