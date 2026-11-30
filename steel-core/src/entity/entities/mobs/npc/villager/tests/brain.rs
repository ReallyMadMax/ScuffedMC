//! The villager brain inside real world ticks.

use std::panic;
use std::sync::Arc;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::Duration;

use glam::DVec3;
use steel_registry::item_stack::ItemStack;
use steel_registry::{
    vanilla_blocks, vanilla_entities, vanilla_items, vanilla_villager_professions,
};
use steel_utils::types::UpdateFlags;
use steel_utils::{BlockPos, GlobalPos};

use super::super::VillagerEntity;
use super::{FLOOR_Y, field, on_floor, spawn_player, spawn_villager};
use crate::entity::ai::brain::memory;
use crate::entity::entities::ItemEntity;
use crate::entity::entities::mobs::npc::AbstractVillager as _;
use crate::entity::{Entity as _, LivingEntity as _, next_entity_id};
use crate::inventory::container::Container as _;
use crate::test_support::tick_test_world;
use crate::world::World;

/// Plenty of the villager's own ticks for its brain to run `ResetProfession`.
const RESET_TICKS: i32 = 200;
/// Plenty of the villager's own ticks to find, walk to and claim a job site.
const CLAIM_TICKS: i32 = 2_400;
/// Plenty of the villager's own ticks to notice, walk to and pick up an item.
const PICK_UP_TICKS: i32 = 1_200;
/// The stone pen around the farmer, walls included: every spot inside is within
/// vanilla's four-block walk to the wanted item.
const PEN_MIN_X: i32 = 6;
const PEN_MAX_X: i32 = 11;
const PEN_MIN_Z: i32 = 6;
const PEN_MAX_Z: i32 = 10;
/// Caps the world ticks while the chunk map makes the villager's chunk entity-ticking,
/// which other work in the process can hold up.
const MAX_WORLD_TICKS: u64 = 1_000_000;
/// How long one test's world ticks may take before the test calls them hung.
const DEADLINE: Duration = Duration::from_secs(120);

/// Runs `test` on its own thread, failing when it has not finished by [`DEADLINE`].
fn within_deadline(test: impl FnOnce() + Send + 'static) {
    let (done, finished) = mpsc::channel();
    let handle = thread::spawn(move || {
        test();
        let _ = done.send(());
    });
    match finished.recv_timeout(DEADLINE) {
        Ok(()) => {}
        Err(RecvTimeoutError::Timeout) => panic!("the world ticks hung for {DEADLINE:?}"),
        Err(RecvTimeoutError::Disconnected) => {
            if let Err(failure) = handle.join() {
                panic::resume_unwind(failure);
            }
        }
    }
}

/// Ticks the world until `done` holds or the villager itself has ticked
/// `villager_ticks` times, returning whether `done` held. The world skips the villager
/// until its chunk ticks, so only the villager's own ticks count.
fn tick_until(
    world: &Arc<World>,
    villager: &VillagerEntity,
    villager_ticks: i32,
    mut done: impl FnMut() -> bool,
) -> bool {
    let mut world_tick = 0;
    while villager.tick_count() < villager_ticks && world_tick < MAX_WORLD_TICKS {
        tick_test_world(world, world_tick, true);
        world_tick += 1;
        if done() {
            return true;
        }
        thread::yield_now();
    }
    false
}

fn is_farmer(villager: &VillagerEntity) -> bool {
    villager.villager_data().profession().key == vanilla_villager_professions::FARMER.key
}

#[test]
fn losing_a_profession_mid_tick_rebuilds_the_brain_without_hanging() {
    within_deadline(|| {
        let fixture = field("villager_brain_reset_profession");
        let world = &fixture.world;
        let _player = spawn_player(world, on_floor(2.5, 2.5));
        let villager = spawn_villager(world, on_floor(8.5, 8.5));
        // A level-1 armorer with no experience and no job site gets fired
        // (vanilla `ResetProfession`), which refreshes the brain inside its tick.
        villager.set_villager_data(
            villager
                .villager_data()
                .with_profession(&vanilla_villager_professions::ARMORER),
        );
        // A memory that is never saved, so a rebuilt brain forgets it.
        let brain = villager.living_base().brain();
        brain.set_memory(
            &memory::HIDING_PLACE,
            GlobalPos::new(world.key.clone(), villager.block_position()),
        );

        let reset = tick_until(world, &villager, RESET_TICKS, || {
            villager.villager_data().profession().key == vanilla_villager_professions::NONE.key
        });

        assert!(
            reset,
            "the jobless armorer loses its profession (it ticked {} times)",
            villager.tick_count()
        );
        assert!(
            !brain.has_memory_value(&memory::HIDING_PLACE),
            "the brain is rebuilt once its tick returns"
        );
    });
}

#[test]
fn a_jobless_villager_claims_a_composter_and_becomes_a_farmer() {
    within_deadline(|| {
        let fixture = field("villager_claims_job_site");
        let world = &fixture.world;
        let _player = spawn_player(world, on_floor(2.5, 2.5));
        let villager = spawn_villager(world, on_floor(8.5, 8.5));
        let composter = BlockPos::new(12, FLOOR_Y + 1, 8);
        assert!(world.set_block(
            composter,
            vanilla_blocks::COMPOSTER.default_state(),
            UpdateFlags::UPDATE_ALL
        ));

        let hired = tick_until(world, &villager, CLAIM_TICKS, || is_farmer(&villager));

        assert!(
            hired,
            "the villager takes the composter's profession (it ticked {} times)",
            villager.tick_count()
        );
        assert_eq!(
            villager.living_base().brain().get_memory(&memory::JOB_SITE),
            Some(GlobalPos::new(world.key.clone(), composter))
        );
        assert!(
            !villager
                .living_base()
                .brain()
                .has_memory_value(&memory::POTENTIAL_JOB_SITE)
        );
    });
}

#[test]
fn a_farmer_walks_to_and_picks_up_the_bone_meal_it_requests() {
    within_deadline(|| {
        let fixture = field("villager_farmer_picks_up");
        let world = &fixture.world;
        let _player = spawn_player(world, on_floor(2.5, 2.5));
        // A pen keeps the strolling farmer within reach of the item it wants.
        for x in PEN_MIN_X..=PEN_MAX_X {
            for z in PEN_MIN_Z..=PEN_MAX_Z {
                if x == PEN_MIN_X || x == PEN_MAX_X || z == PEN_MIN_Z || z == PEN_MAX_Z {
                    for y in FLOOR_Y + 1..=FLOOR_Y + 2 {
                        assert!(world.set_block(
                            BlockPos::new(x, y, z),
                            vanilla_blocks::STONE.default_state(),
                            UpdateFlags::UPDATE_CLIENTS
                        ));
                    }
                }
            }
        }
        let villager = spawn_villager(world, on_floor(7.5, 8.5));
        villager.set_villager_data(
            villager
                .villager_data()
                .with_profession(&vanilla_villager_professions::FARMER),
        );
        // Some experience keeps the job-site-less farmer from being fired.
        villager.set_villager_xp(1);
        villager.refresh_brain(world);
        let bone_meal = Arc::new(ItemEntity::with_item_and_velocity(
            &vanilla_entities::ITEM,
            next_entity_id(),
            on_floor(10.5, 8.5),
            ItemStack::with_count(&vanilla_items::BONE_MEAL, 3),
            DVec3::ZERO,
            Arc::downgrade(world),
        ));
        world
            .try_add_entity(Arc::<ItemEntity>::clone(&bone_meal))
            .expect("the item attaches to the loaded chunk");
        let carried = || {
            villager
                .abstract_villager_base()
                .inventory()
                .lock()
                .items()
                .iter()
                .filter(|stack| stack.is(&vanilla_items::BONE_MEAL))
                .map(ItemStack::count)
                .sum::<i32>()
        };

        let picked_up = tick_until(world, &villager, PICK_UP_TICKS, || carried() == 3);

        assert!(
            picked_up,
            "the farmer carries the bone meal (it ticked {} times)",
            villager.tick_count()
        );
        assert!(bone_meal.is_removed());
    });
}
