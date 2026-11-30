//! Heading back to the village (vanilla `MoveBackToVillageGoal`).

use std::sync::Arc;

use steel_registry::{RegistryEntry as _, vanilla_entities, vanilla_poi_types};
use steel_utils::BlockPos;

use super::{field, is_target, on_floor, spawn_golem, spawn_player};
use crate::entity::ai::goal::{DefendVillageTargetGoal, Goal, MoveBackToVillageGoal};
use crate::entity::ai::gossip::GossipType;
use crate::entity::entities::VillagerEntity;
use crate::entity::{Entity, next_entity_id};
use crate::world::World;

/// Many times the stroll's one-in-five roll.
const MAX_ROLLS: usize = 200;
const STROLL_SPEED: f64 = 0.6;

/// A bed some villager has claimed.
fn claim_bed(world: &World, pos: BlockPos) {
    let home = &vanilla_poi_types::HOME;
    let mut storage = world.poi_storage.lock();
    storage.add(pos, home.id(), home.ticket_count);
    assert!(storage.reserve_ticket(pos));
}

#[test]
fn a_golem_away_from_the_village_strolls_towards_it() {
    let fixture = field("iron_golem_back_to_village");
    let world = &fixture.world;
    let golem = spawn_golem(world, on_floor(8.5, 8.5));
    let mut goal = MoveBackToVillageGoal::new(STROLL_SPEED, false);
    assert!(
        (0..MAX_ROLLS).all(|_| !goal.can_use(golem.as_ref())),
        "with no village around there is nowhere to go"
    );

    // Two sections east of the golem.
    claim_bed(world, BlockPos::new(40, 64, 8));
    assert!(!world.is_village(golem.block_position()));
    assert!((0..MAX_ROLLS).any(|_| goal.can_use(golem.as_ref())));
}

#[test]
fn a_golem_in_the_village_stays() {
    let fixture = field("iron_golem_in_village");
    let world = &fixture.world;
    let golem = spawn_golem(world, on_floor(8.5, 8.5));
    claim_bed(world, BlockPos::new(24, 64, 8));
    assert!(world.is_village(golem.block_position()));
    let mut goal = MoveBackToVillageGoal::new(STROLL_SPEED, false);

    assert!((0..MAX_ROLLS).all(|_| !goal.can_use(golem.as_ref())));
}

fn spawn_villager(world: &Arc<World>, x: f64, z: f64) -> Arc<VillagerEntity> {
    let villager = Arc::new(VillagerEntity::new(
        &vanilla_entities::VILLAGER,
        next_entity_id(),
        on_floor(x, z),
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<VillagerEntity>::clone(&villager))
        .expect("the villager attaches to the loaded chunk");
    villager
}

#[test]
fn a_golem_turns_on_a_player_the_villagers_hate() {
    let fixture = field("iron_golem_defend_village");
    let world = &fixture.world;
    let golem = spawn_golem(world, on_floor(8.5, 8.5));
    let villager = spawn_villager(world, 10.5, 8.5);
    let player = spawn_player(world, on_floor(12.5, 8.5));
    let mut goal = DefendVillageTargetGoal::new();

    // Nineteen major negatives weigh -95.
    villager.with_gossips(|gossips| gossips.add(player.uuid(), GossipType::MajorNegative, 19));
    assert!(!goal.can_use(golem.as_ref()), "-95 is not hated enough");

    villager.with_gossips(|gossips| gossips.add(player.uuid(), GossipType::MajorNegative, 1));
    assert!(goal.can_use(golem.as_ref()));
    goal.start(golem.as_ref());
    assert!(is_target(&golem, player.as_ref()));
}
