use super::{BrainFixture, Recording, TestBrainMob, record, take_events};
use crate::entity::ai::brain::behavior::{
    Behavior, BehaviorBuilder, BehaviorContext, BehaviorControl, BehaviorHooks, GateBehavior,
    absent, present, registered,
};
use crate::entity::ai::brain::memory::{self, MemoryStatus};
use crate::entity::ai::brain::{Activity, ActivityData, BrainProvider};

/// Starts like [`Recording`] but gives up on its first tick.
struct GivesUp(&'static str);

impl BehaviorHooks<TestBrainMob> for GivesUp {
    fn start(&mut self, ctx: &BehaviorContext<'_, TestBrainMob>) {
        record(format!("start {} @{}", self.0, ctx.game_time));
    }

    fn stop(&mut self, ctx: &BehaviorContext<'_, TestBrainMob>) {
        record(format!("stop {} @{}", self.0, ctx.game_time));
    }
}

fn boxed(
    behavior: impl BehaviorControl<TestBrainMob> + 'static,
) -> Box<dyn BehaviorControl<TestBrainMob>> {
    Box::new(behavior)
}

fn lifecycle_activities() -> Vec<ActivityData<TestBrainMob>> {
    vec![
        ActivityData::create(
            Activity::CORE,
            1,
            vec![
                boxed(Behavior::with_duration(Vec::new(), 1, Recording("timed"))),
                boxed(Behavior::new(
                    vec![(memory::IS_PANICKING.key(), MemoryStatus::ValuePresent)],
                    Recording("gated"),
                )),
            ],
        ),
        ActivityData::create(
            Activity::IDLE,
            0,
            vec![boxed(Behavior::new(Vec::new(), GivesUp("quitter")))],
        ),
    ]
}

static LIFECYCLE_PROVIDER: BrainProvider<TestBrainMob> =
    BrainProvider::new(&[], lifecycle_activities);

#[test]
fn behaviors_start_by_priority_then_running_ones_tick() {
    let fixture = BrainFixture::new("brain_behavior_order", &LIFECYCLE_PROVIDER);

    fixture.tick();

    assert_eq!(
        take_events(),
        vec![
            "start quitter @1",
            "start timed @1",
            "stop quitter @1",
            "tick timed @1"
        ]
    );
}

#[test]
fn behaviors_stop_once_their_time_limit_passes() {
    let fixture = BrainFixture::new("brain_behavior_time_limit", &LIFECYCLE_PROVIDER);
    fixture.tick();
    take_events();

    fixture.tick();
    fixture.tick();
    fixture.tick();

    let timed: Vec<String> = take_events()
        .into_iter()
        .filter(|event| event.contains("timed"))
        .collect();
    assert_eq!(
        timed,
        vec![
            "tick timed @2",
            "stop timed @3",
            "start timed @4",
            "tick timed @4"
        ]
    );
}

#[test]
fn entry_conditions_gate_starting() {
    let fixture = BrainFixture::new("brain_behavior_entry_conditions", &LIFECYCLE_PROVIDER);
    fixture.tick();
    assert!(!take_events().iter().any(|event| event.contains("gated")));

    fixture.brain().set_memory(&memory::IS_PANICKING, true);
    fixture.tick();

    assert!(take_events().contains(&"start gated @2".to_owned()));
}

fn one_shot_activities() -> Vec<ActivityData<TestBrainMob>> {
    vec![ActivityData::create(
        Activity::CORE,
        0,
        vec![boxed(BehaviorBuilder::create(
            (
                present(&memory::IS_PANICKING),
                absent(&memory::ATTACK_COOLING_DOWN),
                registered(&memory::ANGRY_AT),
            ),
            |ctx: &BehaviorContext<'_, TestBrainMob>, (panicking, cooling_down, angry_at)| {
                let brain = ctx.brain();
                panicking.erase(brain);
                record(format!(
                    "trigger panicking={} angry={} @{}",
                    panicking.get(),
                    angry_at.try_get().is_some(),
                    ctx.game_time
                ));
                cooling_down.set_with_expiry(brain, true, 1);
                true
            },
        ))],
    )]
}

static ONE_SHOT_PROVIDER: BrainProvider<TestBrainMob> =
    BrainProvider::new(&[], one_shot_activities);

#[test]
fn one_shot_triggers_while_its_memory_conditions_hold() {
    let fixture = BrainFixture::new("brain_behavior_one_shot", &ONE_SHOT_PROVIDER);
    let brain = fixture.brain();

    fixture.tick();
    assert!(take_events().is_empty(), "present memory is missing");

    brain.set_memory(&memory::IS_PANICKING, true);
    fixture.tick();
    assert_eq!(
        take_events(),
        vec!["trigger panicking=true angry=false @2"],
        "the accessor keeps the value it was bound with"
    );
    assert!(!brain.has_memory_value(&memory::IS_PANICKING));

    brain.set_memory(&memory::IS_PANICKING, true);
    fixture.tick();
    assert!(take_events().is_empty(), "absent memory is cooling down");

    fixture.tick();
    assert_eq!(take_events(), vec!["trigger panicking=true angry=false @4"]);
}

#[test]
fn one_shot_registers_every_condition_memory() {
    let fixture = BrainFixture::new("brain_behavior_one_shot_memories", &ONE_SHOT_PROVIDER);

    for memory in [
        memory::IS_PANICKING.key(),
        memory::ATTACK_COOLING_DOWN.key(),
        memory::ANGRY_AT.key(),
    ] {
        assert!(
            fixture
                .brain()
                .check_memory(memory, MemoryStatus::Registered)
        );
    }
}

fn gate_activities() -> Vec<ActivityData<TestBrainMob>> {
    vec![ActivityData::create(
        Activity::CORE,
        0,
        vec![boxed(GateBehavior::run_one(vec![
            (
                boxed(Behavior::new(
                    vec![(memory::IS_PANICKING.key(), MemoryStatus::ValuePresent)],
                    Recording("blocked"),
                )),
                1,
            ),
            (
                boxed(Behavior::with_duration(Vec::new(), 0, Recording("first"))),
                1,
            ),
            (
                boxed(Behavior::with_duration(Vec::new(), 0, Recording("second"))),
                1,
            ),
        ]))],
    )]
}

static GATE_PROVIDER: BrainProvider<TestBrainMob> = BrainProvider::new(&[], gate_activities);

#[test]
fn run_one_starts_a_single_startable_child_and_stops_with_it() {
    let fixture = BrainFixture::new("brain_behavior_run_one", &GATE_PROVIDER);

    fixture.tick();
    let started = take_events();
    assert_eq!(started.len(), 2, "one child starts and ticks: {started:?}");
    assert!(started[0].starts_with("start "));
    assert!(!started[0].contains("blocked"));

    fixture.tick();
    let stopped = take_events();
    assert_eq!(stopped.len(), 1, "the child times out: {stopped:?}");
    assert!(stopped[0].starts_with("stop "));

    fixture.tick();
    assert_eq!(
        take_events().len(),
        2,
        "the gate stopped with its child and restarts"
    );
}

/// Records how each stop ended; keeps running while `IS_PANICKING` holds a value.
struct StopRecorder;

impl BehaviorHooks<TestBrainMob> for StopRecorder {
    fn can_still_use(&mut self, ctx: &BehaviorContext<'_, TestBrainMob>) -> bool {
        ctx.brain().has_memory_value(&memory::IS_PANICKING)
    }

    fn stop_with_timeout(&mut self, ctx: &BehaviorContext<'_, TestBrainMob>, timed_out: bool) {
        record(format!("stop timed_out={timed_out} @{}", ctx.game_time));
    }
}

const STOP_RECORDER_DURATION: i32 = 2;

fn stop_recorder_activities() -> Vec<ActivityData<TestBrainMob>> {
    vec![ActivityData::create(
        Activity::CORE,
        0,
        vec![boxed(Behavior::with_duration(
            vec![(memory::IS_PANICKING.key(), MemoryStatus::Registered)],
            STOP_RECORDER_DURATION,
            StopRecorder,
        ))],
    )]
}

static STOP_RECORDER_PROVIDER: BrainProvider<TestBrainMob> =
    BrainProvider::new(&[], stop_recorder_activities);

#[test]
fn stopping_tells_a_timed_out_run_from_one_that_gave_up() {
    let fixture = BrainFixture::new("brain_behavior_stop_timeout", &STOP_RECORDER_PROVIDER);
    fixture.brain().set_memory(&memory::IS_PANICKING, true);
    for _ in 0..=STOP_RECORDER_DURATION + 1 {
        fixture.tick();
    }
    assert_eq!(take_events(), vec!["stop timed_out=true @4"]);

    fixture.brain().erase_memory(&memory::IS_PANICKING);
    fixture.tick();
    assert_eq!(take_events(), vec!["stop timed_out=false @5"]);
}

fn before_start_activities() -> Vec<ActivityData<TestBrainMob>> {
    vec![ActivityData::create(
        Activity::CORE,
        0,
        vec![boxed(
            Behavior::with_duration(Vec::new(), 1, Recording("wrapped")).before_start(
                |ctx: &BehaviorContext<'_, TestBrainMob>| {
                    record(format!("before start @{}", ctx.game_time));
                },
            ),
        )],
    )]
}

static BEFORE_START_PROVIDER: BrainProvider<TestBrainMob> =
    BrainProvider::new(&[], before_start_activities);

#[test]
fn before_start_runs_its_hook_ahead_of_every_start_only() {
    let fixture = BrainFixture::new("brain_behavior_before_start", &BEFORE_START_PROVIDER);

    fixture.tick();
    fixture.tick();
    fixture.tick();

    assert_eq!(
        take_events(),
        vec![
            "before start @1",
            "start wrapped @1",
            "tick wrapped @1",
            "tick wrapped @2",
            "stop wrapped @3",
        ]
    );
}
