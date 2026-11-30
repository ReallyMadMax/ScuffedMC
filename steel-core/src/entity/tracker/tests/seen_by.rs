use super::*;
use crate::bootstrap::init_globals;
use crate::entity::next_entity_id;
use crate::test_support::{TestPlayerBuilder, TestWorld, fresh_test_world};

/// Records the tracker's `startSeenByPlayer`/`stopSeenByPlayer` calls.
struct SeenByRecorder {
    base: EntityBase,
    events: SyncMutex<Vec<(i32, bool)>>,
}

crate::entity::impl_test_downcast_type!(SeenByRecorder);

impl SeenByRecorder {
    fn shared() -> Arc<Self> {
        Arc::new(Self {
            base: EntityBase::new(
                next_entity_id(),
                DVec3::ZERO,
                vanilla_entities::PIG.dimensions,
                Weak::new(),
            ),
            events: SyncMutex::new(Vec::new()),
        })
    }
}

impl Entity for SeenByRecorder {
    fn base(&self) -> &EntityBase {
        &self.base
    }

    fn entity_type(&self) -> EntityTypeRef {
        &vanilla_entities::PIG
    }

    fn start_seen_by_player(&self, player: &Player) {
        self.events.lock().push((player.id(), true));
    }

    fn stop_seen_by_player(&self, player: &Player) {
        self.events.lock().push((player.id(), false));
    }
}

fn watched(key: &'static str) -> (TestWorld, Arc<Player>, EntityTracker, Arc<SeenByRecorder>) {
    init_globals();
    let fixture = fresh_test_world(key);
    let player =
        TestPlayerBuilder::new(Arc::clone(&fixture.world), "Watcher", next_entity_id()).build();
    let tracker = EntityTracker::new();
    let recorder = SeenByRecorder::shared();
    let entity: SharedEntity = Arc::<SeenByRecorder>::clone(&recorder);
    let player_id = player.id();
    tracker.add(
        &entity,
        |_| vec![player_id],
        |id| (id == player_id).then(|| Arc::clone(&player)),
    );
    (fixture, player, tracker, recorder)
}

#[test]
fn pairing_and_removal_tell_the_entity() {
    let (_fixture, player, tracker, recorder) = watched("tracker_seen_by_removal");
    assert_eq!(*recorder.events.lock(), vec![(player.id(), true)]);

    let player_id = player.id();
    tracker.remove(recorder.id(), |id| {
        (id == player_id).then(|| Arc::clone(&player))
    });

    assert_eq!(
        *recorder.events.lock(),
        vec![(player.id(), true), (player.id(), false)]
    );
}

#[test]
fn a_leaving_player_stops_seeing_the_entity() {
    let (_fixture, player, tracker, recorder) = watched("tracker_seen_by_leave");

    tracker.on_player_leave(&player);

    assert_eq!(
        *recorder.events.lock(),
        vec![(player.id(), true), (player.id(), false)]
    );
}
