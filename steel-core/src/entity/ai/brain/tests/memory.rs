use super::{BrainFixture, TestBrainMob};
use crate::entity::ai::brain::memory::{self, MemoryKey, MemoryStatus, PlayerList};
use crate::entity::ai::brain::{ActivityData, Brain, BrainProvider};

static PANICKING_MEMORIES: [MemoryKey; 2] =
    [memory::IS_PANICKING.key(), memory::NEAREST_PLAYERS.key()];
static PROVIDER: BrainProvider<TestBrainMob> =
    BrainProvider::with_memories(&PANICKING_MEMORIES, &[], Vec::<ActivityData<_>>::new);

#[test]
fn registered_memories_are_set_read_and_erased() {
    let fixture = BrainFixture::new("brain_memory_set_erase", &PROVIDER);
    let brain = fixture.brain();

    assert_eq!(brain.get_memory(&memory::IS_PANICKING), None);
    brain.set_memory(&memory::IS_PANICKING, true);
    assert_eq!(brain.get_memory(&memory::IS_PANICKING), Some(true));
    assert!(brain.has_memory_value(&memory::IS_PANICKING));

    brain.erase_memory(&memory::IS_PANICKING);
    assert_eq!(brain.get_memory(&memory::IS_PANICKING), None);
    assert!(brain.check_memory(&memory::IS_PANICKING, MemoryStatus::ValueAbsent));
}

#[test]
fn unregistered_memories_ignore_writes_and_fail_every_status() {
    let fixture = BrainFixture::new("brain_memory_unregistered", &PROVIDER);
    let brain = fixture.brain();

    brain.set_memory(&memory::ATTACK_COOLING_DOWN, true);

    assert_eq!(
        brain.get_memory_internal(&memory::ATTACK_COOLING_DOWN),
        None
    );
    for status in [
        MemoryStatus::Registered,
        MemoryStatus::ValuePresent,
        MemoryStatus::ValueAbsent,
    ] {
        assert!(!brain.check_memory(&memory::ATTACK_COOLING_DOWN, status));
    }
    assert!(brain.check_memory(&memory::IS_PANICKING, MemoryStatus::Registered));
}

#[test]
fn expiring_memory_lasts_its_time_to_live_in_brain_ticks() {
    let fixture = BrainFixture::new("brain_memory_expiry", &PROVIDER);
    let brain = fixture.brain();

    brain.set_memory_with_expiry(&memory::IS_PANICKING, true, 2);
    assert_eq!(brain.time_until_expiry(&memory::IS_PANICKING), Some(2));

    fixture.tick();
    assert_eq!(brain.time_until_expiry(&memory::IS_PANICKING), Some(1));
    fixture.tick();
    assert_eq!(brain.time_until_expiry(&memory::IS_PANICKING), Some(0));
    assert!(brain.has_memory_value(&memory::IS_PANICKING));

    fixture.tick();
    assert!(!brain.has_memory_value(&memory::IS_PANICKING));
    assert_eq!(
        brain.time_until_expiry(&memory::IS_PANICKING),
        Some(i64::MAX),
        "a cleared slot no longer expires"
    );
}

#[test]
fn memories_without_expiry_survive_brain_ticks() {
    let fixture = BrainFixture::new("brain_memory_no_expiry", &PROVIDER);
    let brain = fixture.brain();

    brain.set_memory(&memory::IS_PANICKING, false);
    for _ in 0..3 {
        fixture.tick();
    }

    assert_eq!(brain.get_memory(&memory::IS_PANICKING), Some(false));
}

#[test]
fn empty_collections_are_stored_as_absent() {
    let fixture = BrainFixture::new("brain_memory_empty_collection", &PROVIDER);
    let brain = fixture.brain();

    brain.set_memory(&memory::NEAREST_PLAYERS, PlayerList::new(Vec::new()));

    assert!(brain.check_memory(&memory::NEAREST_PLAYERS, MemoryStatus::ValueAbsent));
}

#[test]
fn clearing_memories_keeps_them_registered() {
    let fixture = BrainFixture::new("brain_memory_clear", &PROVIDER);
    let brain = fixture.brain();
    brain.set_memory(&memory::IS_PANICKING, true);

    brain.clear_memories();

    assert!(brain.check_memory(&memory::IS_PANICKING, MemoryStatus::ValueAbsent));
}

#[test]
fn only_brains_without_memories_sensors_or_behaviors_are_dead() {
    assert!(Brain::new().is_brain_dead());

    let fixture = BrainFixture::new("brain_memory_dead", &PROVIDER);
    assert!(!fixture.brain().is_brain_dead());
}
