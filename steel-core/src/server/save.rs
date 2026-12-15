//! Vanilla `MinecraftServer.saveEverything` and `autoSave`.
//!
//! A save is snapshotted at the tick safe point, like vanilla's main-thread copy, and
//! written in the background. Guards keep a newer save of the same chunk or player from
//! landing before an older one.

use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};

use rustc_hash::FxHashMap;
use steel_utils::locks::SyncMutex;
use tokio::sync::{Notify, oneshot};
use tokio_util::task::TaskTracker;

use super::{Arc, GlobalPlayerData, PersistentPlayerData, Server, Uuid, World};
use crate::world::WorldSave;

/// Server-wide save state.
pub(crate) struct ServerSaves {
    /// Players whose snapshot a save still has to write.
    players: Arc<PlayerSaveGuards>,
    /// Vanilla `isSaving`: a save is still writing.
    saving: Arc<AtomicBool>,
    /// The background writes, so shutdown can wait for them before its own save.
    tasks: TaskTracker,
    /// Vanilla `ticksUntilAutosave`.
    ticks_until_autosave: AtomicI32,
}

impl ServerSaves {
    pub(crate) fn new() -> Self {
        Self {
            players: Arc::new(PlayerSaveGuards::default()),
            saving: Arc::new(AtomicBool::new(false)),
            tasks: TaskTracker::new(),
            ticks_until_autosave: AtomicI32::new(INITIAL_TICKS_UNTIL_AUTOSAVE),
        }
    }

    /// Waits until no save still has to write `uuid`'s snapshot, so a newer snapshot of the
    /// player written after this lands last.
    pub(crate) async fn wait_for_player(&self, uuid: Uuid) {
        self.players.wait_for(uuid).await;
    }
}

/// Players with a snapshot still waiting to be written, each with the notify that wakes
/// writers of newer snapshots once it has landed.
#[derive(Default)]
struct PlayerSaveGuards {
    in_flight: SyncMutex<FxHashMap<Uuid, Arc<Notify>>>,
}

/// A claim on writing one player's snapshot. Dropping it lets newer snapshots write.
struct PlayerSaveClaim {
    guards: Arc<PlayerSaveGuards>,
    uuid: Uuid,
    done: Arc<Notify>,
}

impl PlayerSaveGuards {
    /// Claims `uuid`, or `None` while an earlier snapshot of the player is still in flight.
    fn try_claim(self: &Arc<Self>, uuid: Uuid) -> Option<PlayerSaveClaim> {
        let mut in_flight = self.in_flight.lock();
        if in_flight.contains_key(&uuid) {
            return None;
        }
        let done = Arc::new(Notify::new());
        in_flight.insert(uuid, Arc::clone(&done));
        Some(PlayerSaveClaim {
            guards: Arc::clone(self),
            uuid,
            done,
        })
    }

    async fn wait_for(&self, uuid: Uuid) {
        let Some(done) = self.in_flight.lock().get(&uuid).cloned() else {
            return;
        };
        let released = done.notified();
        tokio::pin!(released);
        released.as_mut().enable();
        // The claim may have been released between the lookup and enabling the waiter.
        let still_claimed = self
            .in_flight
            .lock()
            .get(&uuid)
            .is_some_and(|current| Arc::ptr_eq(current, &done));
        if still_claimed {
            released.await;
        }
    }
}

impl Drop for PlayerSaveClaim {
    fn drop(&mut self) {
        self.guards.in_flight.lock().remove(&self.uuid);
        self.done.notify_waiters();
    }
}

/// One player's data, snapshotted for a save.
struct PlayerSave {
    uuid: Uuid,
    domain: String,
    data: PersistentPlayerData,
    _claim: PlayerSaveClaim,
}

/// Everything one `saveEverything` writes, snapshotted at the tick safe point.
pub(crate) struct ServerSave {
    players: Vec<PlayerSave>,
    worlds: Vec<(Arc<World>, WorldSave)>,
}

impl Server {
    /// Snapshots every online player and loaded world. Call at the tick safe point.
    ///
    /// Vanilla `PlayerList.saveAll` saves every listed player. Steel skips players in a
    /// join, relocation or disconnect transition, which saves them itself, and players an
    /// earlier save is still writing. Each snapshot claims its player until written, so
    /// a disconnect or domain switch snapshotted later writes after it.
    pub(crate) fn prepare_save_everything(self: &Arc<Self>) -> ServerSave {
        let mut players = Vec::new();
        self.online_players.iter_players(|uuid, player| {
            if self.player_admissions.lock().contains_key(uuid) {
                return true;
            }
            if let Some(claim) = self.saves.players.try_claim(*uuid) {
                players.push(PlayerSave {
                    uuid: *uuid,
                    domain: player.get_world().domain().to_owned(),
                    data: PersistentPlayerData::from_player(player),
                    _claim: claim,
                });
            }
            true
        });
        let worlds = self
            .worlds
            .values()
            .map(|world| (Arc::clone(world), world.prepare_save()))
            .collect();
        ServerSave { players, worlds }
    }

    async fn write_player_save(&self, save: PlayerSave) -> bool {
        let PlayerSave {
            uuid,
            domain,
            data,
            _claim,
        } = save;
        let mut success = true;
        if let Err(error) = self
            .player_data_storage
            .save_domain_data(&domain, uuid, &data)
            .await
        {
            log::error!("Failed to save player {uuid} domain data: {error}");
            success = false;
        }
        if let Err(error) = self
            .player_data_storage
            .save_global(
                uuid,
                &GlobalPlayerData {
                    last_active_domain: domain,
                },
            )
            .await
        {
            log::error!("Failed to save player {uuid} global data: {error}");
            success = false;
        }
        success
    }
}

impl ServerSave {
    /// Writes the snapshot, returning whether every write succeeded.
    pub(crate) async fn write(self, server: &Server) -> bool {
        let mut success = true;
        for player in self.players {
            success &= server.write_player_save(player).await;
        }
        success &= server.autosave_command_data().await;
        for (world, save) in self.worlds {
            let outcome = save.write(&world).await;
            tracing::debug!(world = %world.key, chunks = outcome.chunks, "World saved");
            success &= outcome.success;
        }
        success
    }
}

/// Vanilla `ticksUntilAutosave`'s starting value.
pub(crate) const INITIAL_TICKS_UNTIL_AUTOSAVE: i32 = 6000;
/// Vanilla `computeNextAutosaveInterval`'s intended interval in seconds.
const AUTOSAVE_INTERVAL_SECONDS: f32 = 300.0;
/// Vanilla `computeNextAutosaveInterval`'s floor, in ticks.
const MIN_AUTOSAVE_INTERVAL_TICKS: i32 = 100;
/// Nanoseconds in a second, as vanilla's `TimeUtil.NANOSECONDS_PER_SECOND`.
const NANOS_PER_SECOND: f32 = 1_000_000_000.0;

/// Vanilla `computeNextAutosaveInterval`: five minutes of ticks at the tick rate, or at the
/// rate the average tick time allows while sprinting, never under 100 ticks.
#[expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    reason = "vanilla computes the interval in float and truncates it to an int"
)]
pub(crate) fn next_autosave_interval(
    tick_rate: f32,
    sprinting: bool,
    average_tick_time_nanos: u64,
) -> i32 {
    let ticks_per_second = if sprinting {
        NANOS_PER_SECOND / average_tick_time_nanos.saturating_add(1) as f32
    } else {
        tick_rate
    };
    MIN_AUTOSAVE_INTERVAL_TICKS.max((ticks_per_second * AUTOSAVE_INTERVAL_SECONDS) as i32)
}

/// Clears vanilla's `isSaving` when a save task ends, however it ends.
struct SavingFlag(Arc<AtomicBool>);

impl Drop for SavingFlag {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

impl Server {
    /// Vanilla `isSaving`: whether a save is still writing.
    #[must_use]
    pub fn is_saving(&self) -> bool {
        self.saves.saving.load(Ordering::Acquire)
    }

    /// Starts vanilla `saveEverything`: snapshots every player and world now and writes them
    /// in the background. Call at the tick safe point.
    ///
    /// Returns `None` while another save is still writing. Otherwise the receiver yields
    /// whether every write succeeded once the last one has landed.
    pub(crate) fn start_save_everything(self: &Arc<Self>) -> Option<oneshot::Receiver<bool>> {
        if self.saves.saving.swap(true, Ordering::AcqRel) {
            return None;
        }
        let saving = SavingFlag(Arc::clone(&self.saves.saving));
        let save = self.prepare_save_everything();
        let (sender, receiver) = oneshot::channel();
        let server = Arc::clone(self);
        self.saves.tasks.spawn(async move {
            let success = save.write(&server).await;
            drop(saving);
            let _ = sender.send(success);
        });
        Some(receiver)
    }

    /// Vanilla `tickServer`'s autosave countdown. Call once per server tick, at the safe
    /// point after the worlds have ticked.
    pub(crate) fn tick_autosave(self: &Arc<Self>) {
        let remaining = self
            .saves
            .ticks_until_autosave
            .fetch_sub(1, Ordering::AcqRel)
            - 1;
        if remaining <= 0 {
            self.auto_save();
        }
    }

    /// Vanilla `autoSave`. Steel writes in the background, so an autosave due while the
    /// previous save still writes is skipped.
    fn auto_save(self: &Arc<Self>) {
        self.saves
            .ticks_until_autosave
            .store(self.next_autosave_interval(), Ordering::Release);
        tracing::debug!("Autosave started");
        if self.start_save_everything().is_none() {
            tracing::warn!("Skipping autosave while the previous save is still writing");
        }
    }

    fn next_autosave_interval(&self) -> i32 {
        let manager = self.tick_rate_manager.read();
        next_autosave_interval(
            manager.tick_rate(),
            manager.is_sprinting(),
            manager.get_average_tick_time_nanos(),
        )
    }

    /// Vanilla `onTickRateChanged`: a new tick rate or a finished sprint can only bring the
    /// next autosave closer. Call without holding the tick rate manager's lock.
    pub fn on_tick_rate_changed(&self) {
        let interval = self.next_autosave_interval();
        self.saves
            .ticks_until_autosave
            .fetch_min(interval, Ordering::AcqRel);
    }

    /// Waits for every running save to finish writing.
    pub(crate) async fn wait_for_saves(&self) {
        self.saves.tasks.close();
        self.saves.tasks.wait().await;
        self.saves.tasks.reopen();
    }

    /// Ticks left until the next autosave.
    #[cfg(test)]
    pub(crate) fn ticks_until_autosave(&self) -> i32 {
        self.saves.ticks_until_autosave.load(Ordering::Acquire)
    }
}
