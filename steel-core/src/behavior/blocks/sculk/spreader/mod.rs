//! Vanilla `SculkSpreader` and its `ChargeCursor`s.

mod charge_map;
mod nbt;
#[cfg(test)]
mod tests;

use std::mem;

use rustc_hash::FxHashMap;
use steel_registry::vanilla_block_tags::BlockTag;
use steel_registry::{level_events, sound_events};
use steel_utils::random::Random;
use steel_utils::{BlockPos, BlockStateId, ChunkPos, Direction, Identifier, axis::Axis};

use self::charge_map::ChargeMap;
use super::behaviour::{DefaultSculkBehaviour, SculkBehaviour, SculkSpreadLevel};
use crate::behavior::blocks::{MultifaceBlock, SculkVeinBlock};

/// Data of the charge particle event for a cursor that ran out of charge.
const DISCHARGED_PARTICLE_DATA: i32 = 0;
/// Divisor of `ln(1 + charge)` giving the charge particle count.
const PARTICLE_COUNT_LOG_DIVISOR: f32 = 2.3;
/// Bit offset of the particle count in the charge particle data; the faces sit below.
const PARTICLE_COUNT_SHIFT: i32 = 6;
const SPREAD_SOUND_VOLUME: f32 = 1.0;
const SPREAD_SOUND_PITCH: f32 = 1.0;

/// Spreads sculk charge from an origin through charge cursors.
///
/// Sculk catalysts use [`Self::create_level_spreader`] and sculk patch features use
/// [`Self::create_world_gen_spreader`].
pub struct SculkSpreader {
    is_world_generation: bool,
    replaceable_blocks: Identifier,
    growth_spawn_cost: i32,
    no_growth_radius: i32,
    charge_decay_rate: i32,
    additional_decay_rate: i32,
    cursors: Vec<ChargeCursor>,
}

impl SculkSpreader {
    /// Distance from the origin at which sculk charge decays fastest.
    pub const MAX_GROWTH_RATE_RADIUS: i32 = 24;
    /// Most charge a single cursor holds.
    pub const MAX_CHARGE: i32 = 1000;
    /// Largest share of its charge a sculk block takes from a cursor at once.
    pub const MAX_DECAY_FACTOR: f32 = 0.5;
    const MAX_CURSORS: usize = 32;
    /// One in this many sculk growths is a shrieker rather than a sensor.
    pub const SHRIEKER_PLACEMENT_RATE: i32 = 11;
    /// Chessboard distance from the origin beyond which a cursor is dropped.
    pub const MAX_CURSOR_DISTANCE: i32 = 1024;

    /// The spreader of a sculk catalyst.
    #[must_use]
    pub const fn create_level_spreader() -> Self {
        Self {
            is_world_generation: false,
            replaceable_blocks: BlockTag::SCULK_REPLACEABLE,
            growth_spawn_cost: 10,
            no_growth_radius: 4,
            charge_decay_rate: 10,
            additional_decay_rate: 5,
            cursors: Vec::new(),
        }
    }

    /// The spreader of the sculk patch feature.
    #[must_use]
    pub const fn create_world_gen_spreader() -> Self {
        Self {
            is_world_generation: true,
            replaceable_blocks: BlockTag::SCULK_REPLACEABLE_WORLD_GEN,
            growth_spawn_cost: 50,
            no_growth_radius: 1,
            charge_decay_rate: 5,
            additional_decay_rate: 10,
            cursors: Vec::new(),
        }
    }

    /// Block tag sculk veins turn into sculk.
    #[must_use]
    pub const fn replaceable_blocks(&self) -> &Identifier {
        &self.replaceable_blocks
    }

    /// Charge a sculk sensor or shrieker growth costs.
    #[must_use]
    pub const fn growth_spawn_cost(&self) -> i32 {
        self.growth_spawn_cost
    }

    /// Radius around the origin in which sculk grows nothing.
    #[must_use]
    pub const fn no_growth_radius(&self) -> i32 {
        self.no_growth_radius
    }

    /// One in this many updates on sculk spends charge.
    #[must_use]
    pub const fn charge_decay_rate(&self) -> i32 {
        self.charge_decay_rate
    }

    /// One in this many spending updates without a growth decays the charge.
    #[must_use]
    pub const fn additional_decay_rate(&self) -> i32 {
        self.additional_decay_rate
    }

    /// Whether this spreader runs during world generation.
    #[must_use]
    pub const fn is_world_generation(&self) -> bool {
        self.is_world_generation
    }

    /// The charge cursors, in update order.
    #[must_use]
    pub fn cursors(&self) -> &[ChargeCursor] {
        &self.cursors
    }

    /// Removes every cursor.
    pub fn clear(&mut self) {
        self.cursors.clear();
    }

    /// Adds cursors at `start_pos` carrying `charge`, split into cursors of at most
    /// [`Self::MAX_CHARGE`].
    pub fn add_cursors(&mut self, start_pos: BlockPos, mut charge: i32) {
        while charge > 0 {
            let current_charge = charge.min(Self::MAX_CHARGE);
            self.add_cursor(ChargeCursor::new(start_pos, current_charge));
            charge -= current_charge;
        }
    }

    fn add_cursor(&mut self, cursor: ChargeCursor) {
        if self.cursors.len() < Self::MAX_CURSORS {
            self.cursors.push(cursor);
        }
    }

    /// Updates every cursor once, merging live cursors that meet on one block.
    pub fn update_cursors<L: SculkSpreadLevel, R: Random>(
        &mut self,
        level: &L,
        origin: BlockPos,
        random: &mut R,
        spread_veins: bool,
    ) {
        if self.cursors.is_empty() {
            return;
        }

        let level: &dyn SculkSpreadLevel = level;
        let mut processed: Vec<ChargeCursor> = Vec::new();
        // Indices into `processed` of the cursor others at the same position merge into.
        let mut mergeable: FxHashMap<BlockPos, usize> = FxHashMap::default();
        let mut charges = ChargeMap::new();

        for mut cursor in mem::take(&mut self.cursors) {
            if cursor.is_pos_unreasonable(origin) {
                continue;
            }

            cursor.update(level, origin, random, self, spread_veins);
            if cursor.charge <= 0 {
                Self::level_event(level, cursor.pos, DISCHARGED_PARTICLE_DATA);
                continue;
            }

            let pos = cursor.pos;
            charges.add(pos, cursor.charge);
            let Some(&existing) = mergeable.get(&pos) else {
                mergeable.insert(pos, processed.len());
                processed.push(cursor);
                continue;
            };
            if !self.is_world_generation
                && cursor.charge + processed[existing].charge <= Self::MAX_CHARGE
            {
                processed[existing].merge_with(&mut cursor);
            } else {
                if cursor.charge < processed[existing].charge {
                    mergeable.insert(pos, processed.len());
                }
                processed.push(cursor);
            }
        }

        for (pos, charge) in charges.iter() {
            let faces = mergeable
                .get(&pos)
                .and_then(|&index| processed[index].facing_data());
            if charge > 0
                && let Some(faces) = faces
            {
                let particle_count =
                    (f64::from(charge).ln_1p() / f64::from(PARTICLE_COUNT_LOG_DIVISOR)) as i32 + 1;
                let data = (particle_count << PARTICLE_COUNT_SHIFT) + Self::pack_faces(faces);
                Self::level_event(level, pos, data);
            }
        }

        self.cursors = processed;
    }

    fn level_event(level: &dyn SculkSpreadLevel, pos: BlockPos, data: i32) {
        if let Some(world) = level.server_level() {
            world.level_event(level_events::PARTICLES_SCULK_CHARGE, pos, data, None);
        }
    }

    /// Vanilla `MultifaceBlock.pack`: one bit per face, by direction ordinal.
    fn pack_faces(faces: &[Direction]) -> i32 {
        faces
            .iter()
            .fold(0, |packed, face| packed | 1 << face.get_3d_data_value())
    }
}

/// A packet of sculk charge moving between blocks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChargeCursor {
    pos: BlockPos,
    charge: i32,
    update_delay: i32,
    decay_delay: i32,
    /// Faces of the last sculk block the cursor stood on, in direction order.
    facings: Option<Vec<Direction>>,
}

impl ChargeCursor {
    /// Decay delay a cursor starts with and returns to on sculk.
    pub const MAX_CURSOR_DECAY_DELAY: i32 = 1;
    /// Ticks a cursor waits after updating on a sculk behaviour that keeps the default.
    pub(super) const SPREAD_DELAY_TICKS: i32 = 1;
    /// Horizontal reach of worldgen cursors from the origin.
    const MAX_WORLDGEN_SPREAD: i32 = 12;
    /// Offsets to the 18 neighbours sharing a face or an edge, in vanilla
    /// `BlockPos.betweenClosed` order.
    const NON_CORNER_NEIGHBOURS: [(i32, i32, i32); 18] = Self::non_corner_neighbours();

    /// Creates a cursor carrying `charge` at `pos`.
    #[must_use]
    pub const fn new(pos: BlockPos, charge: i32) -> Self {
        Self {
            pos,
            charge,
            update_delay: 0,
            decay_delay: Self::MAX_CURSOR_DECAY_DELAY,
            facings: None,
        }
    }

    /// The block this cursor stands on.
    #[must_use]
    pub const fn pos(&self) -> BlockPos {
        self.pos
    }

    /// The charge left in this cursor.
    #[must_use]
    pub const fn charge(&self) -> i32 {
        self.charge
    }

    /// Updates left before the cursor stops keeping its charge off sculk.
    #[must_use]
    pub const fn decay_delay(&self) -> i32 {
        self.decay_delay
    }

    /// Faces of the last sculk block this cursor stood on, if it stood on one.
    #[must_use]
    pub fn facing_data(&self) -> Option<&[Direction]> {
        self.facings.as_deref()
    }

    const fn non_corner_neighbours() -> [(i32, i32, i32); 18] {
        let mut offsets = [(0, 0, 0); 18];
        let mut index = 0;
        let mut z = -1;
        while z <= 1 {
            let mut y = -1;
            while y <= 1 {
                let mut x = -1;
                while x <= 1 {
                    if (x == 0 || y == 0 || z == 0) && !(x == 0 && y == 0 && z == 0) {
                        offsets[index] = (x, y, z);
                        index += 1;
                    }
                    x += 1;
                }
                y += 1;
            }
            z += 1;
        }
        offsets
    }

    fn is_pos_unreasonable(&self, origin: BlockPos) -> bool {
        let delta = (self.pos.0 - origin.0).abs();
        delta.max_element() > SculkSpreader::MAX_CURSOR_DISTANCE
    }

    /// Whether the cursor updates this tick; live cursors only update while the origin
    /// is block-ticking.
    fn should_update(
        &self,
        level: &dyn SculkSpreadLevel,
        origin: BlockPos,
        is_world_gen: bool,
    ) -> bool {
        if self.charge <= 0 {
            return false;
        }
        if is_world_gen {
            return true;
        }
        level.server_level().is_some_and(|world| {
            world
                .chunk_map
                .is_block_ticking_full_chunk_simulated(ChunkPos::from_block_pos(origin))
        })
    }

    fn update<R: Random>(
        &mut self,
        level: &dyn SculkSpreadLevel,
        origin: BlockPos,
        random: &mut R,
        spreader: &SculkSpreader,
        spread_veins: bool,
    ) {
        if !self.should_update(level, origin, spreader.is_world_generation) {
            return;
        }
        if self.update_delay > 0 {
            self.update_delay -= 1;
            return;
        }

        let mut current_state = level.get_block_state(self.pos);
        let mut behaviour = Self::get_block_behaviour(current_state);
        if spread_veins
            && behaviour.attempt_spread_vein(
                level,
                self.pos,
                current_state,
                self.facings.as_deref(),
                spreader.is_world_generation,
            )
        {
            if behaviour.can_change_block_state_on_spread() {
                current_state = level.get_block_state(self.pos);
                behaviour = Self::get_block_behaviour(current_state);
            }
            level.play_block_sound(
                &sound_events::BLOCK_SCULK_SPREAD,
                self.pos,
                SPREAD_SOUND_VOLUME,
                SPREAD_SOUND_PITCH,
                None,
            );
        }

        self.charge =
            behaviour.attempt_use_charge(self, level, origin, random, spreader, spread_veins);
        if self.charge <= 0 {
            behaviour.on_discharged(level, current_state, self.pos, random);
            return;
        }

        if let Some(transfer_pos) =
            Self::get_valid_movement_pos(level, self.pos, random, origin, spreader)
        {
            behaviour.on_discharged(level, current_state, self.pos, random);
            self.pos = transfer_pos;
            current_state = level.get_block_state(transfer_pos);
        } else if spreader.is_world_generation {
            behaviour.on_discharged(level, current_state, self.pos, random);
            self.charge = 0;
            return;
        }

        if <dyn SculkBehaviour>::of(current_state).is_some() {
            self.facings = Some(Self::available_faces(current_state));
        }
        self.decay_delay = behaviour.update_decay_delay(self.decay_delay);
        self.update_delay = behaviour.sculk_spread_delay();
    }

    fn merge_with(&mut self, other: &mut Self) {
        self.charge += other.charge;
        other.charge = 0;
        self.update_delay = self.update_delay.min(other.update_delay);
    }

    fn get_block_behaviour(state: BlockStateId) -> &'static dyn SculkBehaviour {
        <dyn SculkBehaviour>::of(state).unwrap_or(&DefaultSculkBehaviour)
    }

    /// Vanilla `MultifaceBlock.availableFaces`.
    ///
    /// Only read for sculk behaviour blocks, where the vein is the multiface block, so
    /// the face properties alone decide it.
    fn available_faces(state: BlockStateId) -> Vec<Direction> {
        Direction::ALL
            .into_iter()
            .filter(|&direction| MultifaceBlock::has_face(state, direction))
            .collect()
    }

    fn get_valid_movement_pos<R: Random>(
        level: &dyn SculkSpreadLevel,
        pos: BlockPos,
        random: &mut R,
        origin: BlockPos,
        spreader: &SculkSpreader,
    ) -> Option<BlockPos> {
        let mut offsets = Self::NON_CORNER_NEIGHBOURS;
        random.shuffle(&mut offsets);

        let mut sculk_position = pos;
        for (x, y, z) in offsets {
            let neighbour = pos.offset(x, y, z);
            if !Self::can_move_to_pos(origin, neighbour, spreader) {
                continue;
            }
            let transferee = level.get_block_state(neighbour);
            if <dyn SculkBehaviour>::of(transferee).is_none()
                || !Self::is_movement_unobstructed(level, pos, neighbour)
            {
                continue;
            }

            sculk_position = neighbour;
            if SculkVeinBlock::has_substrate_access(level, transferee, neighbour) {
                break;
            }
        }

        (sculk_position != pos).then_some(sculk_position)
    }

    const fn can_move_to_pos(origin: BlockPos, target: BlockPos, spreader: &SculkSpreader) -> bool {
        if !spreader.is_world_generation {
            return true;
        }

        let dx = origin.x() - target.x();
        let dz = origin.z() - target.z();
        dx * dx + dz * dz <= Self::MAX_WORLDGEN_SPREAD * Self::MAX_WORLDGEN_SPREAD
    }

    fn is_movement_unobstructed(
        level: &dyn SculkSpreadLevel,
        from: BlockPos,
        to: BlockPos,
    ) -> bool {
        let delta = to.0 - from.0;
        if delta.abs().element_sum() == 1 {
            return true;
        }

        let direction_x = Self::direction_toward(Axis::X, delta.x);
        let direction_y = Self::direction_toward(Axis::Y, delta.y);
        let direction_z = Self::direction_toward(Axis::Z, delta.z);
        if delta.x == 0 {
            Self::is_unobstructed(level, from, direction_y)
                || Self::is_unobstructed(level, from, direction_z)
        } else if delta.y == 0 {
            Self::is_unobstructed(level, from, direction_x)
                || Self::is_unobstructed(level, from, direction_z)
        } else {
            Self::is_unobstructed(level, from, direction_x)
                || Self::is_unobstructed(level, from, direction_y)
        }
    }

    /// Vanilla `Direction.fromAxisAndDirection`, negative only for a negative delta.
    const fn direction_toward(axis: Axis, delta: i32) -> Direction {
        match (axis, delta < 0) {
            (Axis::X, true) => Direction::West,
            (Axis::X, false) => Direction::East,
            (Axis::Y, true) => Direction::Down,
            (Axis::Y, false) => Direction::Up,
            (Axis::Z, true) => Direction::North,
            (Axis::Z, false) => Direction::South,
        }
    }

    fn is_unobstructed(level: &dyn SculkSpreadLevel, from: BlockPos, direction: Direction) -> bool {
        let test_pos = from.relative(direction);
        !level.is_face_sturdy(
            level.get_block_state(test_pos),
            test_pos,
            direction.opposite(),
        )
    }
}
