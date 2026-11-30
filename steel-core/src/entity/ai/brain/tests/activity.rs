use super::{BrainFixture, Recording, TestBrainMob, take_events};
use crate::entity::ai::brain::behavior::{Behavior, BehaviorControl};
use crate::entity::ai::brain::memory::{self, MemoryKey, MemoryStatus};
use crate::entity::ai::brain::{Activity, ActivityData, BrainProvider};

const PANIC: Activity = Activity::new("panic");

fn activities() -> Vec<ActivityData<TestBrainMob>> {
    vec![
        ActivityData::create(Activity::IDLE, 0, Vec::new()),
        ActivityData::with_conditions(
            Activity::FIGHT,
            0,
            vec![Box::new(Behavior::new(
                vec![(memory::ATTACK_COOLING_DOWN.key(), MemoryStatus::Registered)],
                Recording("fight"),
            ))],
            vec![(memory::IS_PANICKING.key(), MemoryStatus::ValuePresent)],
        ),
        ActivityData::with_erased_memory(
            PANIC,
            0,
            vec![Box::new(Behavior::new(
                vec![(memory::ANGRY_AT.key(), MemoryStatus::Registered)],
                Recording("panic"),
            ))],
            memory::ANGRY_AT.key(),
        ),
    ]
}

/// Activity requirements do not register memories, as in vanilla.
static REQUIREMENT_MEMORIES: [MemoryKey; 1] = [memory::IS_PANICKING.key()];
static PROVIDER: BrainProvider<TestBrainMob> =
    BrainProvider::with_memories(&REQUIREMENT_MEMORIES, &[], activities);

#[test]
fn a_fresh_brain_runs_core_and_the_default_activity() {
    let fixture = BrainFixture::new("brain_activity_default", &PROVIDER);

    assert_eq!(
        fixture.brain().active_activities(),
        vec![Activity::CORE, Activity::IDLE]
    );
    assert_eq!(
        fixture.brain().active_non_core_activity(),
        Some(Activity::IDLE)
    );
}

#[test]
fn the_first_activity_whose_memory_requirements_hold_is_chosen() {
    let fixture = BrainFixture::new("brain_activity_first_valid", &PROVIDER);
    let brain = fixture.brain();

    brain.set_active_activity_to_first_valid(&[Activity::FIGHT, Activity::IDLE]);
    assert!(brain.is_active(Activity::IDLE));

    brain.set_memory(&memory::IS_PANICKING, true);
    brain.set_active_activity_to_first_valid(&[Activity::FIGHT, Activity::IDLE]);
    assert!(brain.is_active(Activity::FIGHT));
    assert!(!brain.is_active(Activity::IDLE));
    assert!(brain.is_active(Activity::CORE));

    brain.erase_memory(&memory::IS_PANICKING);
    brain.set_active_activity_to_first_valid(&[Activity::FIGHT]);
    assert!(
        brain.is_active(Activity::FIGHT),
        "no valid activity leaves the current one active"
    );
}

#[test]
fn an_impossible_activity_falls_back_to_the_default() {
    let fixture = BrainFixture::new("brain_activity_if_possible", &PROVIDER);
    let brain = fixture.brain();
    brain.set_memory(&memory::IS_PANICKING, true);
    brain.set_active_activity_if_possible(Activity::FIGHT);
    assert!(brain.is_active(Activity::FIGHT));

    brain.erase_memory(&memory::IS_PANICKING);
    brain.set_active_activity_if_possible(Activity::FIGHT);

    assert!(brain.is_active(Activity::IDLE));
    assert!(
        !brain.check_memory(&memory::IS_PANICKING, MemoryStatus::ValuePresent),
        "the requirement memory stays absent"
    );
}

#[test]
fn activities_never_added_are_never_valid() {
    let fixture = BrainFixture::new("brain_activity_unknown", &PROVIDER);
    let brain = fixture.brain();

    brain.set_active_activity_to_first_valid(&[Activity::new("ride")]);

    assert!(brain.is_active(Activity::IDLE));
}

#[test]
fn leaving_an_activity_erases_its_memories() {
    let fixture = BrainFixture::new("brain_activity_erase_on_stop", &PROVIDER);
    let brain = fixture.brain();
    brain.set_memory(&memory::ANGRY_AT, uuid::Uuid::nil());
    brain.set_active_activity_to_first_valid(&[PANIC]);
    assert!(brain.is_active(PANIC));

    brain.use_default_activity();

    assert!(brain.is_active(Activity::IDLE));
    assert!(!brain.has_memory_value(&memory::ANGRY_AT));
}

#[test]
fn only_behaviors_of_active_activities_start() {
    let fixture = BrainFixture::new("brain_activity_behaviors", &PROVIDER);
    let brain = fixture.brain();

    fixture.tick();
    assert!(take_events().is_empty());

    brain.set_memory(&memory::IS_PANICKING, true);
    brain.set_active_activity_to_first_valid(&[Activity::FIGHT]);
    fixture.tick();

    assert_eq!(take_events(), vec!["start fight @2", "tick fight @2"]);
}

#[test]
fn running_behaviors_keep_ticking_after_their_activity_ends() {
    let fixture = BrainFixture::new("brain_activity_stale_running", &PROVIDER);
    let brain = fixture.brain();
    brain.set_memory(&memory::IS_PANICKING, true);
    brain.set_active_activity_to_first_valid(&[Activity::FIGHT]);
    fixture.tick();
    take_events();

    brain.use_default_activity();
    fixture.tick();

    assert_eq!(take_events(), vec!["tick fight @2"]);
}

fn same_priority_activities() -> Vec<ActivityData<TestBrainMob>> {
    let behavior = |name| -> Box<dyn BehaviorControl<TestBrainMob>> {
        Box::new(Behavior::new(Vec::new(), Recording(name)))
    };
    vec![
        ActivityData::create(Activity::FIGHT, 0, vec![behavior("fight")]),
        ActivityData::create(Activity::IDLE, 0, vec![behavior("idle")]),
    ]
}

static SAME_PRIORITY_PROVIDER: BrainProvider<TestBrainMob> =
    BrainProvider::new(&[], same_priority_activities);

#[test]
fn activities_sharing_a_priority_start_in_java_hash_map_order() {
    let fixture = BrainFixture::new("brain_activity_hash_order", &SAME_PRIORITY_PROVIDER);
    let brain = fixture.brain();
    brain.set_core_activities(&[Activity::FIGHT]);
    brain.set_default_activity(PANIC);
    brain.use_default_activity();
    brain.set_default_activity(Activity::IDLE);
    brain.use_default_activity();
    assert_eq!(
        brain.active_activities(),
        vec![Activity::FIGHT, Activity::IDLE]
    );

    fixture.tick();

    assert_eq!(
        take_events(),
        vec![
            "start idle @1",
            "start fight @1",
            "tick idle @1",
            "tick fight @1"
        ],
        "vanilla's HashMap visits idle (bucket 5) before fight (bucket 14)"
    );
}
