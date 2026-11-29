//! Builds DH columns from a chunk, mirroring DH's own server builder
//! (`LodDataBuilder.createFromChunk` in DH 3.3.4).
//!
//! Each column starts with an air point from the world top down to the surface, then one point
//! per run of identical (biome, block state), top to bottom. A point's light is the light of the
//! block directly above it.
//!
//! The column walk follows DH's `LodDataBuilder` closely. That code is part of the Distant
//! Horizons mod, Copyright (C) 2020 James Seibel, licensed under the GNU LGPL version 3 only;
//! this file is therefore kept under version 3 of the GNU licenses, not "or later".

use std::io;

use steel_core::chunk::Chunk;
use steel_core::chunk::heightmap::HeightmapType;
use steel_core::chunk::light::LightLayer;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::vanilla_blocks;
use steel_utils::{BlockPos, BlockStateId};

use super::data_point::{DataPoint, GEN_STEP_LIGHT, MAX_DATA_POINT_HEIGHT, SectionColumns};
use super::mapping::IdMapping;
use super::section_pos::CHUNKS_PER_SECTION_SIDE;
use crate::config::ColumnMode;

/// Blocks along one side of a chunk.
const CHUNK_WIDTH: usize = 16;
/// Blocks along one side of a biome cell.
const BIOME_CELL_SIZE: usize = 4;
/// Biome cells along one side of a section.
const BIOME_CELLS_PER_SIDE: usize = CHUNK_WIDTH / BIOME_CELL_SIZE;
/// Biome cells in one section.
const BIOME_CELLS_PER_SECTION: usize =
    BIOME_CELLS_PER_SIDE * BIOME_CELLS_PER_SIDE * BIOME_CELLS_PER_SIDE;
/// Light DH assumes above the world: no block light, full sky light.
const LIGHT_ABOVE_WORLD: (u8, u8) = (0, 15);

/// Writes the chunk's 16×16 columns into its place in the detail-6 section and marks them lit.
///
/// # Errors
/// Returns `InvalidData` when the chunk lacks its final heightmaps, a biome or block is not
/// registered, or the world is taller than a data point can describe.
pub fn build_chunk_columns(
    chunk: &Chunk,
    mode: ColumnMode,
    mapping: &mut IdMapping,
    columns: &mut SectionColumns,
) -> io::Result<()> {
    let geometry = ColumnGeometry::of(chunk)?;
    let biomes = chunk.sections().read_all_biomes();
    let pos = chunk.pos();
    let offset_x = section_offset(pos.0.x);
    let offset_z = section_offset(pos.0.y);
    let mut blocks = Vec::new();
    let mut light = Vec::new();

    for local_x in 0..CHUNK_WIDTH {
        for local_z in 0..CHUNK_WIDTH {
            chunk
                .sections()
                .read_column_into(local_x, local_z, &mut blocks);
            copy_column_light(chunk, local_x, local_z, &mut light);
            let top = surface_height(chunk, local_x, local_z)?;
            let source = ColumnSource {
                geometry,
                blocks: &blocks,
                biomes: &biomes,
                local_x,
                local_z,
                light: &light,
            };
            let rel_x = offset_x + local_x;
            let rel_z = offset_z + local_z;
            let column = columns.column_mut(rel_x, rel_z);
            column.clear();
            source.build(top, mode, mapping, column)?;
            columns.set_gen_step(rel_x, rel_z, GEN_STEP_LIGHT);
        }
    }
    Ok(())
}

/// Copies one column's `(block, sky)` light, indexed by `y - min_y`, holding the chunk's light
/// lock only for this column so tick-side light updates never wait on a whole chunk build.
fn copy_column_light(chunk: &Chunk, local_x: usize, local_z: usize, out: &mut Vec<(u8, u8)>) {
    let pos = chunk.pos();
    let world_x = pos.0.x * CHUNK_WIDTH as i32 + local_x as i32;
    let world_z = pos.0.y * CHUNK_WIDTH as i32 + local_z as i32;
    let min_y = chunk.min_y();
    let max_y = min_y + chunk.height();
    out.clear();
    let light = chunk.light();
    out.extend((min_y..max_y).map(|y| {
        let block_pos = BlockPos::new(world_x, y, world_z);
        (
            light.get_light_value(LightLayer::Block, block_pos),
            light.get_light_value(LightLayer::Sky, block_pos),
        )
    }));
}

/// Column offset of a chunk inside its detail-6 section.
const fn section_offset(chunk_coordinate: i32) -> usize {
    chunk_coordinate.rem_euclid(CHUNKS_PER_SECTION_SIDE) as usize * CHUNK_WIDTH
}

/// The first available Y above the surface: the higher of the motion-blocking and world-surface
/// heightmaps, as DH uses.
fn surface_height(chunk: &Chunk, local_x: usize, local_z: usize) -> io::Result<i32> {
    let height = |heightmap_type| {
        chunk
            .try_get_height(heightmap_type, local_x, local_z)
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("chunk is missing its {heightmap_type:?} heightmap"),
                )
            })
    };
    Ok(height(HeightmapType::MotionBlocking)?.max(height(HeightmapType::WorldSurface)?))
}

/// Vertical extent shared by every column of a chunk.
#[derive(Clone, Copy)]
struct ColumnGeometry {
    min_y: i32,
    /// Exclusive top of the world.
    max_y: i32,
    /// Bottom of the lowest non-empty section; nothing below it is described.
    lowest_y: i32,
}

impl ColumnGeometry {
    fn of(chunk: &Chunk) -> io::Result<Self> {
        let min_y = chunk.min_y();
        let max_y = min_y + chunk.height();
        if chunk.height() > i32::from(MAX_DATA_POINT_HEIGHT) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "world height {} exceeds what DH can describe",
                    chunk.height()
                ),
            ));
        }
        let lowest_y = chunk
            .sections()
            .lowest_filled_section_index()
            .map_or(max_y, |index| min_y + (index * CHUNK_WIDTH) as i32);
        Ok(Self {
            min_y,
            max_y,
            lowest_y,
        })
    }
}

/// One column's blocks, biomes and light.
struct ColumnSource<'a> {
    geometry: ColumnGeometry,
    /// Block states indexed by `y - min_y`.
    blocks: &'a [BlockStateId],
    /// Biome ids indexed as `Sections::read_all_biomes`.
    biomes: &'a [u16],
    local_x: usize,
    local_z: usize,
    /// `(block, sky)` light indexed by `y - min_y`.
    light: &'a [(u8, u8)],
}

impl ColumnSource<'_> {
    /// Light at a Y; above the world it is full sky light.
    fn light_at(&self, y: i32) -> (u8, u8) {
        usize::try_from(y - self.geometry.min_y)
            .ok()
            .and_then(|index| self.light.get(index).copied())
            .unwrap_or(LIGHT_ABOVE_WORLD)
    }

    fn block(&self, y: i32) -> BlockStateId {
        usize::try_from(y - self.geometry.min_y)
            .ok()
            .and_then(|index| self.blocks.get(index).copied())
            .unwrap_or_else(|| vanilla_blocks::AIR.default_state())
    }

    fn biome(&self, y: i32) -> u16 {
        let clamped = y.clamp(self.geometry.min_y, self.geometry.max_y - 1);
        let relative_y = (clamped - self.geometry.min_y) as usize;
        let section = relative_y / CHUNK_WIDTH;
        let cell_y = (relative_y % CHUNK_WIDTH) / BIOME_CELL_SIZE;
        let cell_x = self.local_x / BIOME_CELL_SIZE;
        let cell_z = self.local_z / BIOME_CELL_SIZE;
        let index = section * BIOME_CELLS_PER_SECTION
            + cell_y * BIOME_CELLS_PER_SIDE * BIOME_CELLS_PER_SIDE
            + cell_z * BIOME_CELLS_PER_SIDE
            + cell_x;
        self.biomes.get(index).copied().unwrap_or_default()
    }

    fn point(&self, id: u32, last_y: i32, y: i32, light: (u8, u8)) -> io::Result<DataPoint> {
        let narrow = |value: i32| {
            u16::try_from(value)
                .ok()
                .filter(|&value| value <= MAX_DATA_POINT_HEIGHT)
                .ok_or_else(|| {
                    io::Error::new(io::ErrorKind::InvalidData, "data point out of range")
                })
        };
        Ok(DataPoint {
            id,
            height: narrow(last_y - y)?,
            bottom_y: narrow(y + 1 - self.geometry.min_y)?,
            block_light: light.0,
            sky_light: light.1,
        })
    }

    /// Emits the column's points, top to bottom.
    fn build(
        &self,
        top: i32,
        mode: ColumnMode,
        mapping: &mut IdMapping,
        points: &mut Vec<DataPoint>,
    ) -> io::Result<()> {
        let geometry = self.geometry;
        let mut y = top.clamp(geometry.min_y, geometry.max_y);
        while y < geometry.max_y && !self.block(y).is_air() {
            y += 1;
        }

        let mut last_y = geometry.max_y;
        let mut current_biome = self.biome(last_y);
        let mut current_state = vanilla_blocks::AIR.default_state();
        let mut current_id = mapping.id_for(current_biome, current_state)?;
        let mut current_light = LIGHT_ABOVE_WORLD;
        let mut force_single = false;

        while y >= geometry.lowest_y {
            let biome = self.biome(y);
            let state = self.block(y);
            if biome != current_biome || state != current_state || force_single {
                force_single = colors_block_below(current_state);
                points.push(self.point(current_id, last_y, y, current_light)?);
                current_biome = biome;
                current_state = state;
                current_id = mapping.id_for(biome, state)?;
                current_light = self.light_at(y + 1);
                last_y = y;
                if mode == ColumnMode::Surface && is_surface_ground(state) {
                    // Extend the ground to the world bottom so nothing below it is described.
                    points.push(self.point(
                        current_id,
                        last_y,
                        geometry.min_y - 1,
                        current_light,
                    )?);
                    return Ok(());
                }
            }
            y -= 1;
        }
        points.push(self.point(current_id, last_y, y, current_light)?);
        Ok(())
    }
}

/// DH gives the block under a thin, see-through, non-solid block (flowers, fire, grass) its own
/// point so the thin block colors only the column top.
///
/// DH's test is `!air && !solid && !liquid && opacity != fully opaque`; for a state with no
/// collision and no fluid, DH's opacity is "not fully opaque" exactly when vanilla's
/// `propagatesSkylightDown` holds and the block cannot occlude, which for such states is
/// `light_dampening == 0 && !can_occlude` (vanilla's default `getLightDampening`; the two
/// overriding blocks, leaves and tinted glass, have collision).
fn colors_block_below(state: BlockStateId) -> bool {
    !state.is_air()
        && state.get_static_collision_shape().is_empty()
        && !state.has_fluid()
        && !state.get_block().config.can_occlude
        && state.get_light_dampening() == 0
}

/// The first block that stops a column in surface mode.
fn is_surface_ground(state: BlockStateId) -> bool {
    state.blocks_motion() && !state.has_fluid()
}

#[cfg(test)]
mod tests {
    use std::sync::Weak;

    use steel_core::behavior::init_behaviors;
    use steel_core::chunk::Chunk;
    use steel_core::chunk::section::{ChunkSection, Sections};
    use steel_registry::{init_vanilla_registry, vanilla_blocks};
    use steel_utils::{BlockStateId, ChunkPos};

    use super::{build_chunk_columns, copy_column_light};
    use crate::config::ColumnMode;
    use crate::lod::data_point::{DataPoint, GEN_STEP_EMPTY, GEN_STEP_LIGHT, SectionColumns};
    use crate::lod::mapping::IdMapping;

    struct Fixture {
        chunk: Chunk,
        min_y: i32,
    }

    impl Fixture {
        fn new(pos: ChunkPos, min_y: i32, height: i32) -> Self {
            init_vanilla_registry();
            init_behaviors();
            let sections = (0..height / 16)
                .map(|_| ChunkSection::new_empty())
                .collect::<Vec<_>>()
                .into_boxed_slice();
            let chunk = Chunk::new(
                Sections::from_owned(sections),
                pos,
                min_y,
                height,
                Weak::new(),
            );
            Self { chunk, min_y }
        }

        fn set(&self, y: i32, state: BlockStateId) -> &Self {
            let relative_y = usize::try_from(y - self.min_y)
                .unwrap_or_else(|error| panic!("test block below the world: {error}"));
            self.chunk
                .sections()
                .set_relative_block(0, relative_y, 0, state);
            self
        }

        fn fill(&self, from_y: i32, to_y: i32, state: BlockStateId) -> &Self {
            for y in from_y..=to_y {
                self.set(y, state);
            }
            self
        }

        fn build(&self, mode: ColumnMode) -> (SectionColumns, IdMapping) {
            self.chunk.prime_final_heightmaps();
            let mut mapping = IdMapping::default();
            let mut columns = SectionColumns::default();
            build_chunk_columns(&self.chunk, mode, &mut mapping, &mut columns)
                .unwrap_or_else(|error| panic!("columns should build: {error}"));
            (columns, mapping)
        }

        /// Biome id new sections start with.
        fn biome(&self) -> u16 {
            self.chunk.sections().read_all_biomes()[0]
        }

        fn column(&self, mode: ColumnMode) -> (Vec<DataPoint>, IdMapping) {
            let (columns, mapping) = self.build(mode);
            (columns.column(0, 0).to_vec(), mapping)
        }
    }

    fn id(mapping: &mut IdMapping, biome: u16, state: BlockStateId) -> u32 {
        mapping
            .id_for(biome, state)
            .unwrap_or_else(|error| panic!("{error}"))
    }

    /// `(id, height, bottom_y)` of each point.
    fn shape(points: &[DataPoint]) -> Vec<(u32, u16, u16)> {
        points
            .iter()
            .map(|point| (point.id, point.height, point.bottom_y))
            .collect()
    }

    #[test]
    fn flat_column_is_air_grass_dirt_stone() {
        let fixture = Fixture::new(ChunkPos::new(0, 0), 0, 16);
        let grass = vanilla_blocks::GRASS_BLOCK.default_state();
        let dirt = vanilla_blocks::DIRT.default_state();
        let stone = vanilla_blocks::STONE.default_state();
        fixture.fill(0, 4, stone).fill(5, 6, dirt).set(7, grass);

        let (points, mut mapping) = fixture.column(ColumnMode::Full);

        let air = id(
            &mut mapping,
            fixture.biome(),
            vanilla_blocks::AIR.default_state(),
        );
        assert_eq!(
            shape(&points),
            vec![
                (air, 9, 8),
                (id(&mut mapping, fixture.biome(), grass), 1, 7),
                (id(&mut mapping, fixture.biome(), dirt), 2, 5),
                (id(&mut mapping, fixture.biome(), stone), 5, 0),
            ]
        );
    }

    #[test]
    fn block_under_flower_is_its_own_point() {
        let fixture = Fixture::new(ChunkPos::new(0, 0), 0, 16);
        let grass = vanilla_blocks::GRASS_BLOCK.default_state();
        let stone = vanilla_blocks::STONE.default_state();
        fixture
            .fill(0, 5, stone)
            .fill(6, 7, grass)
            .set(8, vanilla_blocks::POPPY.default_state());

        let (points, mut mapping) = fixture.column(ColumnMode::Full);

        let grass = id(&mut mapping, fixture.biome(), grass);
        assert_eq!(points[1].height, 1, "the poppy is one block");
        assert_eq!(
            shape(&points[2..4]),
            vec![(grass, 1, 7), (grass, 1, 6)],
            "the grass right under the poppy is forced into its own point"
        );
    }

    #[test]
    fn water_over_sand_keeps_water_point() {
        let fixture = Fixture::new(ChunkPos::new(0, 0), 0, 16);
        let water = vanilla_blocks::WATER.default_state();
        let sand = vanilla_blocks::SAND.default_state();
        fixture.fill(0, 4, sand).fill(5, 7, water);

        let (points, mut mapping) = fixture.column(ColumnMode::Surface);

        assert_eq!(
            shape(&points[1..]),
            vec![
                (id(&mut mapping, fixture.biome(), water), 3, 5),
                (id(&mut mapping, fixture.biome(), sand), 5, 0),
            ]
        );
    }

    #[test]
    fn surface_mode_hides_cave() {
        let fixture = Fixture::new(ChunkPos::new(0, 0), 0, 16);
        let stone = vanilla_blocks::STONE.default_state();
        let air = vanilla_blocks::AIR.default_state();
        fixture
            .fill(0, 10, stone)
            .fill(3, 5, air)
            .set(3, vanilla_blocks::CHEST.default_state());

        let (full, _) = fixture.column(ColumnMode::Full);
        let (surface, mut mapping) = fixture.column(ColumnMode::Surface);

        assert!(full.len() > 2, "full mode describes the cave");
        assert_eq!(
            shape(&surface),
            vec![
                (id(&mut mapping, fixture.biome(), air), 6, 11),
                (id(&mut mapping, fixture.biome(), stone), 11, 0)
            ]
        );
    }

    #[test]
    fn negative_min_y_bottom_is_relative() {
        const MIN_Y: i32 = -64;
        let fixture = Fixture::new(ChunkPos::new(0, 0), MIN_Y, 64);
        let stone = vanilla_blocks::STONE.default_state();
        let bedrock = vanilla_blocks::BEDROCK.default_state();
        fixture.set(MIN_Y, bedrock).set(-1, stone);

        let (points, mut mapping) = fixture.column(ColumnMode::Full);

        let air = id(
            &mut mapping,
            fixture.biome(),
            vanilla_blocks::AIR.default_state(),
        );
        assert_eq!(
            shape(&points),
            vec![
                (air, 1, 64),
                (id(&mut mapping, fixture.biome(), stone), 1, 63),
                (air, 62, 1),
                (id(&mut mapping, fixture.biome(), bedrock), 1, 0),
            ]
        );
        assert_eq!(
            (points[1].block_light, points[1].sky_light),
            (0, 15),
            "light above the world top is full sky light"
        );
    }

    #[test]
    fn biome_change_splits_run() {
        let fixture = Fixture::new(ChunkPos::new(0, 0), 0, 32);
        let stone = vanilla_blocks::STONE.default_state();
        let other_biome = fixture.biome() ^ 1;
        fixture.fill(0, 31, stone);
        {
            let mut upper = fixture.chunk.sections().sections[1].write();
            for qx in 0..4 {
                for qy in 0..4 {
                    for qz in 0..4 {
                        upper.biomes.set(qx, qy, qz, other_biome);
                    }
                }
            }
        }

        let (points, mut mapping) = fixture.column(ColumnMode::Full);

        assert_eq!(
            shape(&points[1..]),
            vec![
                (id(&mut mapping, other_biome, stone), 16, 16),
                (id(&mut mapping, fixture.biome(), stone), 16, 0),
            ]
        );
    }

    #[test]
    fn column_light_copy_releases_the_light_lock() {
        let fixture = Fixture::new(ChunkPos::new(0, 0), 0, 16);
        fixture.set(0, vanilla_blocks::STONE.default_state());
        let mut light = Vec::new();

        copy_column_light(&fixture.chunk, 0, 0, &mut light);

        assert_eq!(light.len(), 16, "one (block, sky) pair per Y");
        assert!(
            fixture.chunk.light.try_write().is_some(),
            "the tick can take the light lock between columns"
        );
    }

    #[test]
    fn chunk_offset_in_section() {
        let fixture = Fixture::new(ChunkPos::new(5, -3), 0, 16);
        fixture.set(0, vanilla_blocks::STONE.default_state());

        let (columns, _) = fixture.build(ColumnMode::Full);

        assert!(!columns.column(16, 16).is_empty());
        assert!(columns.column(0, 0).is_empty());
        assert_eq!(
            columns.gen_steps()[SectionColumns::index(16, 16)],
            GEN_STEP_LIGHT
        );
        assert_eq!(
            columns.gen_steps()[SectionColumns::index(0, 0)],
            GEN_STEP_EMPTY
        );
    }
}
