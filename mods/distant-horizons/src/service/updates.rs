//! Real-time updates: changed and newly generated chunks are batched per detail-6 section and
//! pushed to nearby DH players after a short delay.

use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use rustc_hash::FxHashMap;
use steel_core::world::{World, WorldListener};
use steel_utils::locks::SyncMutex;
use steel_utils::{BlockPos, ChunkPos, Identifier};

use super::DhService;
use super::build::{build_dto, section_times};
use super::level_key::level_key;
use super::requests::{Classified, chunk_distance_to_section, classify};
use crate::lod::SectionPos;
use crate::protocol::messages::{FullDataPayload, ServerMessage};
use crate::session::DhSession;

/// Blocks along one side of a chunk, as a shift.
const CHUNK_SHIFT: i32 = 4;
/// Most section updates started per tick; the rest wait for later ticks.
const MAX_UPDATE_BUILDS_PER_POLL: usize = 8;
/// A session with this many unsent payload bytes gets no further pushed updates; it catches up
/// through sync-on-load instead.
pub(crate) const MAX_UPDATE_BACKLOG_BYTES: usize = 4 * 1024 * 1024;

/// The detail-6 section containing a block.
#[must_use]
pub(crate) const fn section_of_block(pos: BlockPos) -> SectionPos {
    SectionPos::from_chunk(ChunkPos::new(
        pos.0.x >> CHUNK_SHIFT,
        pos.0.z >> CHUNK_SHIFT,
    ))
}

/// One world's changed sections and when each was first marked.
struct WorldDirty {
    world: Weak<World>,
    sections: FxHashMap<SectionPos, Instant>,
}

/// Sections changed since they were last pushed, per world.
#[derive(Default)]
pub(crate) struct DirtySections(SyncMutex<FxHashMap<Identifier, WorldDirty>>);

impl DirtySections {
    /// Marks a section changed, keeping the first time it was marked.
    pub(crate) fn mark(
        &self,
        world_key: &Identifier,
        world: &Weak<World>,
        section: SectionPos,
        now: Instant,
    ) {
        let mut worlds = self.0.lock();
        if let Some(dirty) = worlds.get_mut(world_key) {
            dirty.sections.entry(section).or_insert(now);
            return;
        }
        let mut sections = FxHashMap::default();
        sections.insert(section, now);
        worlds.insert(
            world_key.clone(),
            WorldDirty {
                world: Weak::clone(world),
                sections,
            },
        );
    }

    /// Takes up to `limit` sections first marked at least `delay` before `now`.
    pub(crate) fn take_due(
        &self,
        now: Instant,
        delay: Duration,
        limit: usize,
    ) -> Vec<(Weak<World>, SectionPos)> {
        let mut due = Vec::new();
        let mut worlds = self.0.lock();
        for dirty in worlds.values_mut() {
            dirty.sections.retain(|&section, &mut marked| {
                let ready = due.len() < limit && now.saturating_duration_since(marked) >= delay;
                if ready {
                    due.push((Weak::clone(&dirty.world), section));
                }
                !ready
            });
        }
        worlds.retain(|_, dirty| !dirty.sections.is_empty());
        due
    }
}

/// Whether a session should receive a pushed update for `section` of `world_key`.
pub(crate) fn is_update_recipient(
    session: &DhSession,
    player_world: &Identifier,
    player_chunk: ChunkPos,
    world_key: &Identifier,
    section: SectionPos,
) -> bool {
    let Some(merged) = session.merged.filter(|_| session.is_ready()) else {
        return false;
    };
    merged.real_time_updates_enabled
        && session.outgoing.queued_payload_bytes() < MAX_UPDATE_BACKLOG_BYTES
        && player_world == world_key
        && chunk_distance_to_section(player_chunk, section)
            <= i64::from(merged.real_time_update_distance)
}

impl DhService {
    /// Records that a section changed, when real-time updates are on.
    pub(crate) fn note_change(
        &self,
        world_key: &Identifier,
        world: &Weak<World>,
        section: SectionPos,
        now: Instant,
    ) {
        // Nothing is tracked while no DH client wants updates, so no backlog builds up.
        if self.config.real_time_updates.enabled && self.sessions.any_real_time_ready() {
            self.dirty.mark(world_key, world, section, now);
        }
    }

    /// Starts builds for every section whose batch delay has passed.
    pub(crate) fn push_due_updates(self: &Arc<Self>, now: Instant) {
        let delay = Duration::from_millis(self.config.update_batch_delay_ms);
        for (world, section) in self.dirty.take_due(now, delay, MAX_UPDATE_BUILDS_PER_POLL) {
            let Some(world) = world.upgrade() else {
                continue;
            };
            if self.has_update_recipient(&world.key, section) {
                spawn_update(Arc::clone(self), world, section);
            }
        }
    }

    /// Whether any session would receive an update for `section` of `world_key` now.
    fn has_update_recipient(&self, world_key: &Identifier, section: SectionPos) -> bool {
        let mut found = false;
        self.sessions.for_each(|_, session| {
            if found {
                return;
            }
            let Some(player) = session.player.upgrade() else {
                return;
            };
            let player_chunk = *player.last_chunk_pos.lock();
            found = is_update_recipient(
                session,
                &player.get_world().key,
                player_chunk,
                world_key,
                section,
            );
        });
        found
    }

    /// Queues an update for a built section on every recipient's session.
    fn deliver_update(
        &self,
        world_key: &Identifier,
        level_key: &str,
        section: SectionPos,
        dto: &[u8],
    ) {
        self.sessions.for_each(|_, session| {
            let Some(player) = session.player.upgrade() else {
                return;
            };
            let player_world = player.get_world();
            let player_chunk = *player.last_chunk_pos.lock();
            if !is_update_recipient(session, &player_world.key, player_chunk, world_key, section) {
                return;
            }
            let buffer_id = session.take_buffer_id();
            let update = ServerMessage::FullDataPartialUpdate {
                level_name: level_key.to_owned(),
                payload: FullDataPayload {
                    dto_buffer_id: buffer_id,
                },
            };
            if let Err(error) =
                session
                    .outgoing
                    .push_payload(buffer_id, dto.to_vec(), &update, None)
            {
                log::warn!("Dropping unencodable Distant Horizons update: {error}");
            }
        });
    }
}

/// Builds a changed section on the chunk runtime and pushes it to nearby players.
fn spawn_update(service: Arc<DhService>, world: Arc<World>, section: SectionPos) {
    let runtime = Arc::clone(&world.chunk_map.chunk_runtime);
    let mode = service.config.column_mode;
    runtime.spawn(async move {
        let times = match section_times(&world, section).await {
            Ok(times) => times,
            Err(error) => {
                log::warn!("Distant Horizons update for {section:?} failed: {error}");
                return;
            }
        };
        let Classified::Build { last_modified_ms } = classify(&times, None) else {
            return;
        };
        let world_key = world.key.clone();
        let level_key = level_key(&world);
        match build_dto(
            &service.build_gate,
            world,
            section,
            mode,
            last_modified_ms,
            true,
        )
        .await
        {
            Ok(dto) => service.deliver_update(&world_key, &level_key, section, &dto),
            Err(error) => log::warn!("Distant Horizons update for {section:?} failed: {error}"),
        }
    });
}

/// Feeds world changes into the service's dirty sections. Only records and returns.
pub(crate) struct DhWorldListener(Arc<DhService>);

impl DhWorldListener {
    pub(crate) const fn new(service: Arc<DhService>) -> Self {
        Self(service)
    }
}

impl WorldListener for DhWorldListener {
    fn block_changed(&self, world: &Arc<World>, pos: BlockPos) {
        self.0.note_change(
            &world.key,
            &Arc::downgrade(world),
            section_of_block(pos),
            Instant::now(),
        );
    }

    fn chunk_generated(&self, world: &Arc<World>, pos: ChunkPos) {
        self.0.note_change(
            &world.key,
            &Arc::downgrade(world),
            SectionPos::from_chunk(pos),
            Instant::now(),
        );
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Weak;
    use std::time::{Duration, Instant};

    use steel_utils::{BlockPos, ChunkPos, Identifier};

    use super::{DirtySections, MAX_UPDATE_BACKLOG_BYTES, is_update_recipient, section_of_block};
    use crate::config::DhConfig;
    use crate::lod::SectionPos;
    use crate::protocol::messages::ServerMessage;
    use crate::protocol::session_config::SessionConfig;
    use crate::service::DhService;
    use crate::session::DhSession;
    use uuid::Uuid;

    const DELAY: Duration = Duration::from_secs(2);

    fn overworld() -> Identifier {
        Identifier::vanilla_static("overworld")
    }

    fn section(x: i32, z: i32) -> SectionPos {
        SectionPos { detail: 6, x, z }
    }

    #[test]
    fn dirty_section_waits_for_delay() {
        let dirty = DirtySections::default();
        let start = Instant::now();
        dirty.mark(&overworld(), &Weak::new(), section(0, 0), start);

        assert!(
            dirty
                .take_due(start + Duration::from_millis(1_900), DELAY, usize::MAX)
                .is_empty()
        );
        let due = dirty.take_due(start + DELAY, DELAY, usize::MAX);
        assert_eq!(due.len(), 1);
        assert_eq!(due[0].1, section(0, 0));
        assert!(
            dirty.take_due(start + DELAY, DELAY, usize::MAX).is_empty(),
            "taken once"
        );
    }

    #[test]
    fn repeat_marks_keep_first_seen_time() {
        let dirty = DirtySections::default();
        let start = Instant::now();
        dirty.mark(&overworld(), &Weak::new(), section(1, 1), start);
        dirty.mark(
            &overworld(),
            &Weak::new(),
            section(1, 1),
            start + Duration::from_millis(1_500),
        );

        assert_eq!(dirty.take_due(start + DELAY, DELAY, usize::MAX).len(), 1);
    }

    #[test]
    fn listener_maps_block_to_detail6_section() {
        assert_eq!(section_of_block(BlockPos::new(-1, 64, -1)), section(-1, -1));
        assert_eq!(section_of_block(BlockPos::new(64, 0, 63)), section(1, 0));
    }

    #[test]
    fn disabled_realtime_marks_nothing() {
        let mut config = DhConfig::default();
        config.real_time_updates.enabled = false;
        let service = DhService::new(config);

        service.note_change(&overworld(), &Weak::new(), section(0, 0), Instant::now());

        assert!(
            service
                .dirty
                .take_due(Instant::now() + DELAY, Duration::ZERO, usize::MAX)
                .is_empty()
        );
    }

    fn ready_real_time_session() -> DhSession {
        let mut session = DhSession::new(Weak::new());
        session.merged = Some(SessionConfig::from_config(&DhConfig::default()));
        session
    }

    #[test]
    fn changes_are_not_tracked_without_real_time_sessions() {
        let service = DhService::new(DhConfig::default());

        service.note_change(&overworld(), &Weak::new(), section(0, 0), Instant::now());

        assert!(
            service
                .dirty
                .take_due(Instant::now() + DELAY, Duration::ZERO, usize::MAX)
                .is_empty()
        );
    }

    #[test]
    fn changes_are_tracked_with_a_ready_real_time_session() {
        let service = DhService::new(DhConfig::default());
        service
            .sessions
            .insert(Uuid::from_u128(1), ready_real_time_session());

        service.note_change(&overworld(), &Weak::new(), section(0, 0), Instant::now());

        assert_eq!(
            service
                .dirty
                .take_due(Instant::now() + DELAY, Duration::ZERO, usize::MAX)
                .len(),
            1
        );
    }

    #[test]
    fn take_due_caps_sections_per_poll() {
        const MARKED: i32 = 20;
        const LIMIT: usize = 8;
        let dirty = DirtySections::default();
        let start = Instant::now();
        for x in 0..MARKED {
            dirty.mark(&overworld(), &Weak::new(), section(x, 0), start);
        }

        let later = start + DELAY;
        assert_eq!(dirty.take_due(later, DELAY, LIMIT).len(), LIMIT);
        assert_eq!(dirty.take_due(later, DELAY, LIMIT).len(), LIMIT);
        assert_eq!(dirty.take_due(later, DELAY, LIMIT).len(), 4);
    }

    #[test]
    fn backlogged_session_skips_updates() {
        let mut session = ready_real_time_session();
        session
            .outgoing
            .push_payload(
                0,
                vec![0; MAX_UPDATE_BACKLOG_BYTES],
                &ServerMessage::CloseReason(String::new()),
                None,
            )
            .unwrap_or_else(|error| panic!("{error}"));
        let world = overworld();

        assert!(!is_update_recipient(
            &session,
            &world,
            ChunkPos::new(0, 0),
            &world,
            section(0, 0)
        ));
    }

    #[test]
    fn recipients_filter_world_distance_and_realtime_flag() {
        let ready = |real_time: bool| {
            let mut session = DhSession::new(Weak::new());
            session.merged = Some(SessionConfig {
                real_time_updates_enabled: real_time,
                real_time_update_distance: 10,
                ..SessionConfig::from_config(&DhConfig::default())
            });
            session
        };
        let world = overworld();
        let target = section(0, 0);
        let near = ChunkPos::new(5, 5);

        assert!(is_update_recipient(
            &ready(true),
            &world,
            near,
            &world,
            target
        ));
        assert!(
            !is_update_recipient(
                &ready(true),
                &Identifier::vanilla_static("the_nether"),
                near,
                &world,
                target
            ),
            "other world"
        );
        assert!(
            !is_update_recipient(&ready(true), &world, ChunkPos::new(20, 0), &world, target),
            "too far: 17 chunks from the section edge"
        );
        assert!(
            !is_update_recipient(&ready(false), &world, near, &world, target),
            "real-time off"
        );
        assert!(
            !is_update_recipient(&DhSession::new(Weak::new()), &world, near, &world, target),
            "not ready"
        );
    }
}
