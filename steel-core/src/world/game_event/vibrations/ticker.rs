//! Vanilla `VibrationSystem.Ticker`: sends the chosen vibration and delivers it on arrival.
//!
//! The data lock is never held across user callbacks or game events, since a receiving
//! user emits game events that reach its own listener.

use std::sync::Arc;

use glam::DVec3;
use steel_registry::particle_type::{ParticleData, VibrationParticleOption};
use steel_registry::vanilla_particle_types;
use steel_utils::locks::SyncMutex;
use steel_utils::{BlockPos, ChunkPos};

use super::{VibrationData, VibrationInfo, VibrationListener, VibrationUser};
use crate::world::World;
use crate::world::game_event::PositionSourceExt as _;

/// One vibration particle, sent without spread or speed.
const VIBRATION_PARTICLE_COUNT: i32 = 1;
/// Chunks on each side of the listener's chunk that must tick for a vibration to arrive.
const ADJACENT_CHUNK_RADIUS: i32 = 1;

/// Advances `data` by one game tick for `user`.
pub fn tick(world: &Arc<World>, data: &SyncMutex<VibrationData>, user: &dyn VibrationUser) {
    if data.lock().current_vibration().is_none() {
        try_select_and_schedule_vibration(world, data, user);
    }

    let (has_changed, arrived) = {
        let mut data = data.lock();
        let Some(current_vibration) = data.current_vibration().cloned() else {
            return;
        };
        let has_changed = data.travel_time_in_ticks() > 0;
        try_reload_vibration_particle(world, &mut data, user, &current_vibration);
        data.decrement_travel_time();
        (
            has_changed,
            (data.travel_time_in_ticks() <= 0).then_some(current_vibration),
        )
    };

    let has_changed = match arrived {
        Some(current_vibration) => receive_vibration(world, data, user, &current_vibration),
        None => has_changed,
    };
    if has_changed {
        user.on_data_changed();
    }
}

fn try_select_and_schedule_vibration(
    world: &World,
    data: &SyncMutex<VibrationData>,
    user: &dyn VibrationUser,
) {
    let (origin, travel_time_in_ticks) = {
        let mut data = data.lock();
        let Some(vibration) = data
            .selection_strategy()
            .chosen_candidate(world.game_time())
            .cloned()
        else {
            return;
        };
        let origin = vibration.pos();
        let travel_time_in_ticks = user.calculate_travel_time_in_ticks(vibration.distance());
        data.set_current_vibration(Some(vibration));
        data.set_travel_time_in_ticks(travel_time_in_ticks);
        data.selection_strategy_mut().start_over();
        (origin, travel_time_in_ticks)
    };

    send_vibration_particle(world, user, origin, travel_time_in_ticks);
    user.on_data_changed();
}

fn send_vibration_particle(
    world: &World,
    user: &dyn VibrationUser,
    origin: DVec3,
    travel_time_in_ticks: i32,
) -> i32 {
    world.send_particles(
        ParticleData::new(
            &vanilla_particle_types::VIBRATION,
            VibrationParticleOption::new(user.position_source().clone(), travel_time_in_ticks),
        ),
        origin,
        VIBRATION_PARTICLE_COUNT,
        DVec3::ZERO,
        0.0,
    )
}

/// Resends the particle of a loaded vibration from where it has traveled to by now.
fn try_reload_vibration_particle(
    world: &World,
    data: &mut VibrationData,
    user: &dyn VibrationUser,
    current_vibration: &VibrationInfo,
) {
    if !data.should_reload_vibration_particle() {
        return;
    }

    let origin = current_vibration.pos();
    let destination = user.position_source().get_position(world).unwrap_or(origin);
    let travel_time_in_ticks = data.travel_time_in_ticks();
    let initial_travel_time = user.calculate_travel_time_in_ticks(current_vibration.distance());
    let alpha = 1.0 - f64::from(travel_time_in_ticks) / f64::from(initial_travel_time);
    let new_initial = DVec3::new(
        lerp(alpha, origin.x, destination.x),
        lerp(alpha, origin.y, destination.y),
        lerp(alpha, origin.z, destination.z),
    );
    if send_vibration_particle(world, user, new_initial, travel_time_in_ticks) > 0 {
        data.set_reload_vibration_particle(false);
    }
}

/// Vanilla `Mth.lerp`, whose operation order differs from `f64::lerp`.
fn lerp(alpha: f64, start: f64, end: f64) -> f64 {
    start + alpha * (end - start)
}

fn receive_vibration(
    world: &Arc<World>,
    data: &SyncMutex<VibrationData>,
    user: &dyn VibrationUser,
    current_vibration: &VibrationInfo,
) -> bool {
    let origin = BlockPos::from(current_vibration.pos());
    let destination = user
        .position_source()
        .get_position(world)
        .map_or(origin, BlockPos::from);
    if user.requires_adjacent_chunks_to_be_ticking()
        && !are_adjacent_chunks_ticking(world, destination)
    {
        return false;
    }

    let source_entity = current_vibration.get_entity(world);
    let projectile_owner = current_vibration.get_projectile_owner(world);
    user.on_receive_vibration(
        world,
        origin,
        current_vibration.game_event(),
        source_entity.as_deref(),
        projectile_owner.as_deref(),
        VibrationListener::distance_between_in_blocks(origin, destination),
    );
    data.lock().set_current_vibration(None);
    true
}

fn are_adjacent_chunks_ticking(world: &World, listener_pos: BlockPos) -> bool {
    let listener_chunk_pos = ChunkPos::from_block_pos(listener_pos);
    let center_x = listener_chunk_pos.0.x;
    let center_z = listener_chunk_pos.0.y;
    for x in center_x - ADJACENT_CHUNK_RADIUS..=center_x + ADJACENT_CHUNK_RADIUS {
        for z in center_z - ADJACENT_CHUNK_RADIUS..=center_z + ADJACENT_CHUNK_RADIUS {
            let chunk_pos = ChunkPos::new(x, z);
            if !world
                .chunk_map
                .is_block_ticking_full_chunk_simulated(chunk_pos)
                || !world.has_full_chunk(chunk_pos)
            {
                return false;
            }
        }
    }
    true
}
