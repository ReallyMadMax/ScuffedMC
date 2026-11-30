//! Slot selection by where a player clicks a block's front face.

use glam::DVec3;
use steel_registry::blocks::properties::Direction;

use crate::behavior::BlockHitResult;

/// Pixels along one block edge, the unit vanilla divides a face into.
pub(crate) const PIXELS_PER_BLOCK_EDGE: f32 = 16.0;

/// Vanilla `SelectableSlotContainer`: a block whose front face is a grid of
/// `ROWS` by `COLUMNS` slots.
pub(crate) trait SelectableSlotContainer {
    /// Slot rows on the face, counted from the top.
    const ROWS: i32;
    /// Slot columns on the face, counted from the viewer's left.
    const COLUMNS: i32;

    /// Vanilla `getHitSlot`: the slot under the hit, if the hit is on the front face.
    fn hit_slot(hit_result: &BlockHitResult, block_facing: Direction) -> Option<usize> {
        let (x, y) = relative_hit_coordinates_for_block_face(hit_result, block_facing)?;
        let row = section(1.0 - y, Self::ROWS);
        let column = section(x, Self::COLUMNS);
        Some(column + row * Self::COLUMNS as usize)
    }
}

/// Vanilla `getRelativeHitCoordinatesForBlockFace`, as its `Vec2` of floats.
fn relative_hit_coordinates_for_block_face(
    hit_result: &BlockHitResult,
    block_facing: Direction,
) -> Option<(f32, f32)> {
    let hit_direction = hit_result.direction;
    if block_facing != hit_direction {
        return None;
    }

    let hit_block_pos = hit_direction.relative(hit_result.block_pos);
    let relative_hit = hit_result.location
        - DVec3::new(
            f64::from(hit_block_pos.x()),
            f64::from(hit_block_pos.y()),
            f64::from(hit_block_pos.z()),
        );
    let horizontal = match hit_direction {
        Direction::North => 1.0 - relative_hit.x,
        Direction::South => relative_hit.x,
        Direction::West => relative_hit.z,
        Direction::East => 1.0 - relative_hit.z,
        Direction::Down | Direction::Up => return None,
    };
    Some((horizontal as f32, relative_hit.y as f32))
}

/// Vanilla `getSection`.
fn section(relative_coordinate: f32, max_sections: i32) -> usize {
    let targeted_pixel = relative_coordinate * PIXELS_PER_BLOCK_EDGE;
    let section_size = PIXELS_PER_BLOCK_EDGE / max_sections as f32;
    ((targeted_pixel / section_size).floor() as i32).clamp(0, max_sections - 1) as usize
}
