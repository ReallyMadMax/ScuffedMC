//! Off-tick LOD builds for requests and pushed updates.
//!
//! A request first reads only its chunks' last-modified times (live chunk, else region header and
//! sidecar), so "unchanged" and "missing" are answered without decoding anything. Only a section
//! that needs sending is decoded and built, on a blocking thread.

use std::io;
use std::num::NonZeroUsize;
use std::sync::Arc;
use std::thread;

use steel_core::chunk::Chunk;
use steel_core::chunk::last_modified::unix_millis_now;
use steel_core::chunk::status::ChunkStatus;
use steel_core::chunk_saver::ChunkSnapshot;
use steel_core::world::World;
use steel_utils::ChunkPos;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio::task;
use uuid::Uuid;

use super::requests::{Classified, classify};
use super::{DhService, ValidatedRequest, queue};
use crate::config::ColumnMode;
use crate::lod::SectionPos;
use crate::lod::column::build_chunk_columns;
use crate::lod::data_point::SectionColumns;
use crate::lod::dto::encode_dto;
use crate::lod::mapping::IdMapping;
use crate::lod::section_pos::CHUNKS_PER_SECTION;
use crate::protocol::messages::{DhExceptionKind, FullDataPayload, ServerMessage};
use crate::session::outgoing::RequestSlot;

/// Accumulates a section's columns chunk by chunk.
pub(crate) struct SectionBuilder {
    mode: ColumnMode,
    mapping: IdMapping,
    columns: SectionColumns,
}

impl SectionBuilder {
    pub(crate) fn new(mode: ColumnMode) -> Self {
        Self {
            mode,
            mapping: IdMapping::default(),
            columns: SectionColumns::default(),
        }
    }

    /// Adds one chunk's columns; chunks never added stay empty.
    pub(crate) fn add_chunk(&mut self, chunk: &Chunk) -> io::Result<()> {
        build_chunk_columns(chunk, self.mode, &mut self.mapping, &mut self.columns)
    }

    #[cfg(test)]
    pub(crate) const fn columns(&self) -> &SectionColumns {
        &self.columns
    }

    fn encode(
        &self,
        section: SectionPos,
        last_modified_ms: u64,
        apply_to_parent: bool,
    ) -> io::Result<Vec<u8>> {
        let to_i64 = |millis: u64| i64::try_from(millis).unwrap_or(i64::MAX);
        encode_dto(
            section,
            &self.columns,
            &self.mapping,
            to_i64(last_modified_ms),
            to_i64(unix_millis_now()),
            apply_to_parent,
        )
    }
}

/// Where a chunk's data comes from.
enum ChunkSource {
    /// Loaded at Full; read through the chunk map when building.
    Live,
    /// Stored at Full and decoded read-only.
    Snapshot(Box<ChunkSnapshot>),
    /// Not stored at Full.
    Missing,
}

/// A loaded Full chunk's last-modified time (unknown reads as now), or `None` when not loaded.
fn live_time(world: &World, pos: ChunkPos) -> Option<u64> {
    world.chunk_map.with_full_chunk(pos, |full| {
        full.chunk()
            .last_modified_ms()
            .unwrap_or_else(unix_millis_now)
    })
}

/// Last-modified times of a section's chunks, without decoding any of them: live chunks from
/// memory, the rest from one batched read of their region's header and sidecar.
pub(crate) async fn section_times(
    world: &World,
    section: SectionPos,
) -> io::Result<[Option<u64>; CHUNKS_PER_SECTION]> {
    let positions = section.chunk_positions();
    let mut times = positions.map(|pos| live_time(world, pos));
    let stored: Vec<ChunkPos> = positions
        .iter()
        .zip(&times)
        .filter(|(_, time)| time.is_none())
        .map(|(&pos, _)| pos)
        .collect();
    let metadata = world
        .chunk_map
        .storage
        .read_chunk_metadata_many(&stored)
        .await?;
    let mut metadata = metadata.into_iter();
    for time in times.iter_mut().filter(|time| time.is_none()) {
        *time = metadata
            .next()
            .flatten()
            .filter(|metadata| metadata.status == ChunkStatus::Full)
            .map(|metadata| metadata.last_modified_ms);
    }
    Ok(times)
}

/// Where each of a section's chunks comes from; stored chunks are decoded in one batch.
async fn load_sources(world: &World, section: SectionPos) -> io::Result<Vec<ChunkSource>> {
    let positions = section.chunk_positions();
    let live: Vec<bool> = positions
        .iter()
        .map(|&pos| world.chunk_map.with_full_chunk(pos, |_| ()).is_some())
        .collect();
    let stored: Vec<ChunkPos> = positions
        .iter()
        .zip(&live)
        .filter(|(_, is_live)| !**is_live)
        .map(|(&pos, _)| pos)
        .collect();
    let snapshots = world
        .chunk_map
        .storage
        .read_chunk_snapshots_many(
            &stored,
            world.get_min_y(),
            world.get_height(),
            &world.chunk_map.generation_pool,
        )
        .await?;
    let mut snapshots = snapshots.into_iter();
    Ok(live
        .into_iter()
        .map(|is_live| {
            if is_live {
                return ChunkSource::Live;
            }
            snapshots
                .next()
                .flatten()
                .map_or(ChunkSource::Missing, |snapshot| {
                    ChunkSource::Snapshot(Box::new(snapshot))
                })
        })
        .collect())
}

fn build_section(
    world: &World,
    section: SectionPos,
    sources: &[ChunkSource],
    mode: ColumnMode,
    last_modified_ms: u64,
    apply_to_parent: bool,
) -> io::Result<Vec<u8>> {
    let mut builder = SectionBuilder::new(mode);
    for (pos, source) in section.chunk_positions().into_iter().zip(sources) {
        match source {
            ChunkSource::Live => {
                // A chunk unloaded since `load_sources` simply stays empty.
                if let Some(result) = world
                    .chunk_map
                    .with_full_chunk(pos, |full| builder.add_chunk(full.chunk()))
                {
                    result?;
                }
            }
            ChunkSource::Snapshot(snapshot) => builder.add_chunk(snapshot.chunk())?,
            ChunkSource::Missing => {}
        }
    }
    builder.encode(section, last_modified_ms, apply_to_parent)
}

/// Caps how many sections are decoded and built at once, so DH traffic cannot starve
/// worldgen, chunk I/O or the tick of the shared pools it runs on.
pub(crate) struct BuildGate {
    semaphore: Arc<Semaphore>,
}

impl BuildGate {
    /// A gate allowing `permits` concurrent builds (at least one).
    pub(crate) fn new(permits: usize) -> Self {
        Self {
            semaphore: Arc::new(Semaphore::new(permits.max(1))),
        }
    }

    /// A gate allowing half of this machine's hardware threads.
    pub(crate) fn for_this_machine() -> Self {
        let threads = thread::available_parallelism().map_or(1, NonZeroUsize::get);
        Self::new(threads / 2)
    }

    /// Build slots free right now.
    #[cfg(test)]
    pub(crate) fn permits(&self) -> usize {
        self.semaphore.available_permits()
    }

    /// Waits for a build slot.
    pub(crate) async fn acquire(&self) -> io::Result<OwnedSemaphorePermit> {
        Arc::clone(&self.semaphore)
            .acquire_owned()
            .await
            .map_err(io::Error::other)
    }
}

/// Loads and builds a section's DTO, decoding on a blocking thread, once a build slot is free.
pub(crate) async fn build_dto(
    gate: &BuildGate,
    world: Arc<World>,
    section: SectionPos,
    mode: ColumnMode,
    last_modified_ms: u64,
    apply_to_parent: bool,
) -> io::Result<Vec<u8>> {
    let _permit = gate.acquire().await?;
    let sources = load_sources(&world, section).await?;
    task::spawn_blocking(move || {
        build_section(
            &world,
            section,
            &sources,
            mode,
            last_modified_ms,
            apply_to_parent,
        )
    })
    .await
    .map_err(io::Error::other)?
}

/// The result of serving one request.
pub(crate) enum RequestOutcome {
    /// No chunk of the section is stored at Full.
    Missing,
    /// The client's copy is current.
    Unchanged,
    /// The encoded DTO.
    Built(Vec<u8>),
    /// Reading or building failed.
    Failed(io::Error),
}

async fn request_outcome(
    gate: &BuildGate,
    world: Arc<World>,
    request: &ValidatedRequest,
    mode: ColumnMode,
) -> RequestOutcome {
    let times = match section_times(&world, request.section).await {
        Ok(times) => times,
        Err(error) => return RequestOutcome::Failed(error),
    };
    match classify(&times, request.client_timestamp_ms) {
        Classified::Missing => RequestOutcome::Missing,
        Classified::Unchanged => RequestOutcome::Unchanged,
        Classified::Build { last_modified_ms } => {
            match build_dto(gate, world, request.section, mode, last_modified_ms, false).await {
                Ok(dto) => RequestOutcome::Built(dto),
                Err(error) => RequestOutcome::Failed(error),
            }
        }
    }
}

/// Queues a request's single reply (none when it was cancelled) and frees its rate-limit slot.
pub(crate) fn finish_request(
    service: &DhService,
    player_uuid: Uuid,
    request: &ValidatedRequest,
    outcome: RequestOutcome,
) {
    if let RequestOutcome::Failed(error) = &outcome {
        log::warn!(
            "Distant Horizons request for section {:?} failed: {error}",
            request.section
        );
    }
    let slot = if request.is_sync {
        RequestSlot::Sync
    } else {
        RequestSlot::Fetch
    };
    service.sessions.with_session(player_uuid, |session| {
        session.in_flight.remove(&request.request_id);
        if session.cancelled.remove(&request.request_id) {
            session.release(slot);
            return;
        }
        let rejected = ServerMessage::Exception {
            request_id: request.request_id,
            kind: DhExceptionKind::RequestRejected,
            message: String::new(),
        };
        match outcome {
            RequestOutcome::Missing | RequestOutcome::Failed(_) => {
                queue(session, &rejected);
                session.release(slot);
            }
            RequestOutcome::Unchanged => {
                queue(
                    session,
                    &ServerMessage::FullDataSourceResponse {
                        request_id: request.request_id,
                        payload: None,
                    },
                );
                session.release(slot);
            }
            RequestOutcome::Built(dto) => {
                let buffer_id = session.take_buffer_id();
                let response = ServerMessage::FullDataSourceResponse {
                    request_id: request.request_id,
                    payload: Some(FullDataPayload {
                        dto_buffer_id: buffer_id,
                    }),
                };
                // The slot is freed when the response is sent, so requests cannot outrun the
                // bandwidth limit.
                if let Err(error) =
                    session
                        .outgoing
                        .push_payload(buffer_id, dto, &response, Some(slot))
                {
                    log::warn!("Dropping unencodable Distant Horizons payload: {error}");
                    queue(session, &rejected);
                    session.release(slot);
                }
            }
        }
    });
}

/// Serves a validated request on the chunk runtime; the tick never waits on it.
pub(crate) fn spawn_request(
    service: Arc<DhService>,
    world: Arc<World>,
    player_uuid: Uuid,
    request: ValidatedRequest,
) {
    let runtime = Arc::clone(&world.chunk_map.chunk_runtime);
    let mode = service.config.column_mode;
    runtime.spawn(async move {
        let outcome = request_outcome(&service.build_gate, world, &request, mode).await;
        finish_request(&service, player_uuid, &request, outcome);
    });
}

#[cfg(test)]
mod tests {
    use std::io;
    use std::sync::Weak;
    use std::time::{Duration, Instant};

    use tokio::time::timeout;

    use steel_core::behavior::init_behaviors;
    use steel_core::chunk::Chunk;
    use steel_core::chunk::section::{ChunkSection, Sections};
    use steel_registry::{init_vanilla_registry, vanilla_blocks};
    use steel_utils::ChunkPos;
    use uuid::Uuid;

    use super::{BuildGate, RequestOutcome, SectionBuilder, finish_request};
    use crate::config::{ColumnMode, DhConfig};
    use crate::lod::SectionPos;
    use crate::lod::data_point::{GEN_STEP_EMPTY, GEN_STEP_LIGHT, SectionColumns};
    use crate::protocol::messages::{DhExceptionKind, FullDataPayload, ServerMessage};
    use crate::protocol::session_config::SessionConfig;
    use crate::service::{DhService, ValidatedRequest};
    use crate::session::DhSession;
    use crate::session::limiter::RequestLimiter;

    const REQUEST_ID: i32 = 21;

    fn chunk(pos: ChunkPos) -> Chunk {
        init_vanilla_registry();
        init_behaviors();
        let chunk = Chunk::new(
            Sections::from_owned(vec![ChunkSection::new_empty()].into_boxed_slice()),
            pos,
            0,
            16,
            Weak::new(),
        );
        chunk
            .sections()
            .set_relative_block(0, 0, 0, vanilla_blocks::STONE.default_state());
        chunk.prime_final_heightmaps();
        chunk
    }

    fn request(is_sync: bool) -> ValidatedRequest {
        ValidatedRequest {
            request_id: REQUEST_ID,
            world: steel_utils::Identifier::vanilla_static("overworld"),
            section: SectionPos {
                detail: 6,
                x: 0,
                z: 0,
            },
            client_timestamp_ms: is_sync.then_some(1),
            is_sync,
        }
    }

    /// A service with one ready session whose fetch limiter allows a single request, already
    /// taken by the request under test.
    fn service_with_slot_taken(uuid: Uuid) -> DhService {
        let service = DhService::new(DhConfig::default());
        let mut session = DhSession::new(Weak::new());
        session.merged = Some(SessionConfig::from_config(&DhConfig::default()));
        session.fetch_limiter = RequestLimiter::new(1);
        assert!(session.fetch_limiter.try_acquire(Instant::now()));
        service.sessions.insert(uuid, session);
        service
    }

    /// Whether the in-flight slot was freed (checked after the one-second rate window).
    fn slot_released(service: &DhService, uuid: Uuid) -> bool {
        let after_window = Instant::now() + Duration::from_millis(1_001);
        service
            .sessions
            .with_session(uuid, |session| {
                session.fetch_limiter.try_acquire(after_window)
            })
            .unwrap_or(false)
    }

    fn replies(service: &DhService, uuid: Uuid) -> Vec<Box<[u8]>> {
        service
            .sessions
            .with_session(uuid, DhSession::drain)
            .unwrap_or_default()
    }

    fn encoded(message: &ServerMessage) -> Box<[u8]> {
        message.encode().unwrap_or_else(|error| panic!("{error}"))
    }

    #[tokio::test]
    async fn build_gate_limits_concurrent_builds() {
        const WAIT: Duration = Duration::from_millis(20);
        let gate = BuildGate::new(1);

        let first = gate
            .acquire()
            .await
            .unwrap_or_else(|error| panic!("{error}"));
        assert!(
            timeout(WAIT, gate.acquire()).await.is_err(),
            "a second build waits while the only permit is held"
        );

        drop(first);
        assert!(timeout(WAIT, gate.acquire()).await.is_ok());
    }

    #[test]
    fn default_gate_allows_at_least_one_build() {
        assert!(BuildGate::for_this_machine().permits() >= 1);
    }

    #[test]
    fn build_section_marks_missing_chunks_empty() {
        let mut builder = SectionBuilder::new(ColumnMode::Full);
        builder
            .add_chunk(&chunk(ChunkPos::new(1, 2)))
            .unwrap_or_else(|error| panic!("{error}"));

        let columns: &SectionColumns = builder.columns();
        let steps = columns.gen_steps();
        let lit: usize = steps
            .iter()
            .map(|&step| usize::from(step == GEN_STEP_LIGHT))
            .sum();
        assert_eq!(lit, 256);
        assert_eq!(steps[SectionColumns::index(16, 32)], GEN_STEP_LIGHT);
        assert_eq!(steps[SectionColumns::index(0, 0)], GEN_STEP_EMPTY);
    }

    #[test]
    fn unchanged_sync_sends_response_without_payload() {
        let uuid = Uuid::from_u128(1);
        let service = service_with_slot_taken(uuid);

        finish_request(&service, uuid, &request(false), RequestOutcome::Unchanged);

        assert_eq!(
            replies(&service, uuid),
            vec![encoded(&ServerMessage::FullDataSourceResponse {
                request_id: REQUEST_ID,
                payload: None,
            })]
        );
        assert!(slot_released(&service, uuid));
    }

    #[test]
    fn missing_section_sends_rejected_and_releases_slot() {
        let uuid = Uuid::from_u128(2);
        let service = service_with_slot_taken(uuid);

        finish_request(&service, uuid, &request(false), RequestOutcome::Missing);

        let replies = replies(&service, uuid);
        assert_eq!(replies.len(), 1);
        let expected = encoded(&ServerMessage::Exception {
            request_id: REQUEST_ID,
            kind: DhExceptionKind::RequestRejected,
            message: String::new(),
        });
        assert_eq!(&replies[0][..12], &expected[..12]);
        assert!(slot_released(&service, uuid));
    }

    #[test]
    fn failed_build_sends_rejected() {
        let uuid = Uuid::from_u128(3);
        let service = service_with_slot_taken(uuid);

        finish_request(
            &service,
            uuid,
            &request(false),
            RequestOutcome::Failed(io::Error::other("disk gone")),
        );

        assert_eq!(replies(&service, uuid).len(), 1);
        assert!(slot_released(&service, uuid));
    }

    #[test]
    fn built_section_sends_splits_then_response() {
        let uuid = Uuid::from_u128(4);
        let service = service_with_slot_taken(uuid);

        finish_request(
            &service,
            uuid,
            &request(false),
            RequestOutcome::Built(vec![1, 2, 3]),
        );

        assert!(
            !slot_released(&service, uuid),
            "the slot waits for the response to be sent"
        );
        let replies = replies(&service, uuid);
        assert!(slot_released(&service, uuid));
        assert_eq!(replies.len(), 2, "one split, then the response");
        assert_eq!(
            replies[1],
            encoded(&ServerMessage::FullDataSourceResponse {
                request_id: REQUEST_ID,
                payload: Some(FullDataPayload { dto_buffer_id: 0 }),
            })
        );
    }

    #[test]
    fn cancelled_request_sends_nothing_and_releases_slot() {
        let uuid = Uuid::from_u128(5);
        let service = service_with_slot_taken(uuid);
        service.sessions.with_session(uuid, |session| {
            session.in_flight.insert(REQUEST_ID);
            session.cancelled.insert(REQUEST_ID);
        });

        finish_request(
            &service,
            uuid,
            &request(false),
            RequestOutcome::Built(vec![1]),
        );

        assert!(replies(&service, uuid).is_empty());
        assert!(slot_released(&service, uuid));
        let still_cancelled = service
            .sessions
            .with_session(uuid, |session| session.cancelled.contains(&REQUEST_ID));
        assert_eq!(still_cancelled, Some(false));
    }

    #[test]
    fn finishing_for_a_gone_session_is_a_no_op() {
        let service = DhService::new(DhConfig::default());

        finish_request(
            &service,
            Uuid::from_u128(6),
            &request(true),
            RequestOutcome::Unchanged,
        );
    }
}
