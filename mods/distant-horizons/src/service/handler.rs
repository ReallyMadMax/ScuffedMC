//! The `distant_horizons:msg` channel handler.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use steel_core::channel::{ChannelExecution, CustomPayloadHandler};
use steel_core::player::Player;
use steel_core::server::Server;

use super::build::spawn_request;
use super::job::DhServiceJob;
use super::level_key::level_key;
use super::{DhService, MessageContext};

/// Routes DH messages to the service. It never touches the world, so it runs player-local.
pub(crate) struct DhChannelHandler {
    service: Arc<DhService>,
    job_started: AtomicBool,
}

impl DhChannelHandler {
    pub(crate) const fn new(service: Arc<DhService>) -> Self {
        Self {
            service,
            job_started: AtomicBool::new(false),
        }
    }
}

impl CustomPayloadHandler for DhChannelHandler {
    fn execution(&self) -> ChannelExecution {
        ChannelExecution::PlayerLocal
    }

    fn handle(&self, player: &Arc<Player>, server: &Arc<Server>, payload: Box<[u8]>) {
        if !self.job_started.swap(true, Ordering::AcqRel) {
            server
                .jobs
                .spawn(DhServiceJob::new(Arc::clone(&self.service)));
        }
        let world = player.get_world();
        let ctx = MessageContext {
            player_uuid: player.gameprofile.id(),
            player: Arc::downgrade(player),
            player_world: world.key.clone(),
            player_chunk: *player.last_chunk_pos.lock(),
            level_key: level_key(&world),
        };
        if let Some(request) = self.service.process(&ctx, &payload) {
            spawn_request(Arc::clone(&self.service), world, ctx.player_uuid, request);
        }
    }
}
