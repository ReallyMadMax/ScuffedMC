//! Data points (one vertical run of a column) and the 64×64 columns of a detail-6 section.

/// Columns along one side of a detail-6 section.
pub const SECTION_WIDTH: usize = 64;
/// Columns in a detail-6 section.
pub const SECTION_COLUMNS: usize = SECTION_WIDTH * SECTION_WIDTH;
/// Largest height or bottom Y a data point can carry (12 bits).
pub const MAX_DATA_POINT_HEIGHT: u16 = (1 << 12) - 1;
/// Generation step of a column with no data; the client retries it later.
pub const GEN_STEP_EMPTY: u8 = 0;
/// Generation step of a complete, lit column.
pub const GEN_STEP_LIGHT: u8 = 9;
/// Bits the block light occupies above the sky light in the packed light byte.
const BLOCK_LIGHT_SHIFT: u8 = 4;

/// One vertical run of identical (biome, block state) in a column.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DataPoint {
    /// Mapping id of the run's (biome, block state).
    pub id: u32,
    /// Run height in blocks.
    pub height: u16,
    /// Bottom of the run, in blocks above the level's minimum Y.
    pub bottom_y: u16,
    /// Sky light of the block above the run.
    pub sky_light: u8,
    /// Block light of the block above the run.
    pub block_light: u8,
}

impl DataPoint {
    /// Whether the point carries non-zero light.
    #[must_use]
    pub const fn has_light(self) -> bool {
        (self.block_light | self.sky_light) != 0
    }

    /// Block light in the high nibble, sky light in the low nibble.
    #[must_use]
    pub const fn packed_light(self) -> u8 {
        (self.block_light << BLOCK_LIGHT_SHIFT) | self.sky_light
    }
}

/// The 4096 columns of a detail-6 section, each ordered top to bottom.
#[derive(Clone, Debug)]
pub struct SectionColumns {
    columns: Vec<Vec<DataPoint>>,
    gen_steps: Box<[u8; SECTION_COLUMNS]>,
}

impl Default for SectionColumns {
    fn default() -> Self {
        Self {
            columns: vec![Vec::new(); SECTION_COLUMNS],
            gen_steps: Box::new([GEN_STEP_EMPTY; SECTION_COLUMNS]),
        }
    }
}

impl SectionColumns {
    /// Column index: x-major, `rel_x * 64 + rel_z`.
    #[must_use]
    pub const fn index(rel_x: usize, rel_z: usize) -> usize {
        rel_x * SECTION_WIDTH + rel_z
    }

    /// The points of a column, top to bottom.
    #[must_use]
    pub fn column(&self, rel_x: usize, rel_z: usize) -> &[DataPoint] {
        &self.columns[Self::index(rel_x, rel_z)]
    }

    /// The points of a column, for writing.
    pub fn column_mut(&mut self, rel_x: usize, rel_z: usize) -> &mut Vec<DataPoint> {
        &mut self.columns[Self::index(rel_x, rel_z)]
    }

    /// Sets a column's generation step.
    pub fn set_gen_step(&mut self, rel_x: usize, rel_z: usize, step: u8) {
        self.gen_steps[Self::index(rel_x, rel_z)] = step;
    }

    /// Generation steps of every column, by column index.
    #[must_use]
    pub fn gen_steps(&self) -> &[u8; SECTION_COLUMNS] {
        &self.gen_steps
    }
}

#[cfg(test)]
mod tests {
    use super::{DataPoint, GEN_STEP_EMPTY, GEN_STEP_LIGHT, SectionColumns};

    #[test]
    fn new_section_is_empty_everywhere() {
        let columns = SectionColumns::default();

        assert!(columns.column(0, 0).is_empty());
        assert!(
            columns
                .gen_steps()
                .iter()
                .all(|&step| step == GEN_STEP_EMPTY)
        );
    }

    #[test]
    fn columns_are_indexed_x_major() {
        let mut columns = SectionColumns::default();
        columns.column_mut(1, 2).push(DataPoint::default());
        columns.set_gen_step(1, 2, GEN_STEP_LIGHT);

        assert_eq!(SectionColumns::index(1, 2), 66);
        assert_eq!(columns.column(1, 2).len(), 1);
        assert!(columns.column(2, 1).is_empty());
        assert_eq!(columns.gen_steps()[66], GEN_STEP_LIGHT);
    }

    #[test]
    fn light_is_present_when_either_level_is_non_zero() {
        let dark = DataPoint::default();
        let lit = DataPoint {
            block_light: 3,
            sky_light: 15,
            ..DataPoint::default()
        };

        assert!(!dark.has_light());
        assert!(lit.has_light());
        assert_eq!(lit.packed_light(), 0x3F);
    }
}
