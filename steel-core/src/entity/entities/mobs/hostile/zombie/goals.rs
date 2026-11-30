//! Vanilla `Zombie.ZombieAttackTurtleEggGoal`'s sounds.

use steel_protocol::packets::game::SoundSource;
use steel_registry::sound_events;
use steel_utils::BlockPos;

use crate::entity::ai::goal::RemoveBlockSounds;
use crate::world::World;

const PROGRESS_VOLUME: f32 = 0.5;
const BREAK_VOLUME: f32 = 0.7;
/// Both sounds pitch between this and this plus [`PITCH_SPREAD`].
const MIN_PITCH: f32 = 0.9;
const PITCH_SPREAD: f32 = 0.2;

fn pitch() -> f32 {
    MIN_PITCH + rand::random::<f32>() * PITCH_SPREAD
}

pub(super) const TURTLE_EGG_SOUNDS: RemoveBlockSounds = RemoveBlockSounds {
    destroy_progress: |world: &World, pos: BlockPos| {
        world.play_sound_at(
            &sound_events::ENTITY_ZOMBIE_DESTROY_EGG,
            SoundSource::Hostile,
            pos.get_center(),
            PROGRESS_VOLUME,
            pitch(),
            None,
        );
    },
    break_block: |world: &World, pos: BlockPos| {
        world.play_sound_at(
            &sound_events::ENTITY_TURTLE_EGG_BREAK,
            SoundSource::Blocks,
            pos.get_center(),
            BREAK_VOLUME,
            pitch(),
            None,
        );
    },
};
