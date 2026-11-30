//! Vanilla `MapItem.update`: the terrain scan that paints a held map.

use std::sync::Arc;

use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::map_color::{MapColor, MapColorBrightness};
use steel_registry::steel_ticket_types::MAP_UPDATE_TIMEOUT;
use steel_registry::vanilla_blocks;
use steel_utils::{BlockPos, BlockStateId, ChunkPos, Direction, SectionPos};

use super::MapItem;
use crate::chunk::full_chunk::FullChunkRef;
use crate::chunk::heightmap::HeightmapType;
use crate::entity::Entity as _;
use crate::fluid::fluid_state_to_block;
use crate::map::{HALF_MAP_SIZE, MAP_SIZE, MapItemSavedData};
use crate::player::Player;
use crate::world::World;

/// Columns are rescanned every 16th step, so the whole map refreshes over 16 updates.
const SCAN_PHASE_MASK: i32 = 15;
// A requested chunk must stay loaded until the scan comes back to its column.
const _: () = assert!(MAP_UPDATE_TIMEOUT > SCAN_PHASE_MASK as i64);
/// Pixels inside this distance of the radius are dithered against the unexplored edge.
const DITHER_EDGE_PIXELS: i32 = 2;
/// Hash factors of vanilla's ceiling-dimension noise.
const CEILING_NOISE_Z_FACTOR: i32 = 231_871;
const CEILING_NOISE_SQUARE_FACTOR: i32 = 31_287_121;
const CEILING_NOISE_LINEAR_FACTOR: i32 = 11;
/// Bit of the ceiling noise choosing dirt over stone.
const CEILING_NOISE_BIT: u32 = 20;
/// Weights of the ceiling noise colors, so stone wins any tie-free count.
const CEILING_DIRT_WEIGHT: i32 = 10;
const CEILING_STONE_WEIGHT: i32 = 100;
/// Height vanilla reports for every ceiling-dimension pixel.
const CEILING_AREA_HEIGHT: f64 = 100.0;
/// Water depth shading: each block of depth darkens by this much.
const WATER_DEPTH_SHADE: f64 = 0.1;
/// Checkerboard offset added to water shading.
const WATER_CHECKER_SHADE: f64 = 0.2;
/// Water lighter than this is drawn bright.
const WATER_HIGH_THRESHOLD: f64 = 0.5;
/// Water darker than this is drawn dark.
const WATER_LOW_THRESHOLD: f64 = 0.9;
/// Slope shading: height difference is scaled by this over `scale + 4`.
const SLOPE_SHADE: f64 = 4.0;
const SLOPE_SCALE_OFFSET: i32 = 4;
/// Checkerboard offset added to slope shading.
const SLOPE_CHECKER_CENTER: f64 = 0.5;
const SLOPE_CHECKER_SHADE: f64 = 0.4;
/// Slopes past this are drawn bright or dark.
const SLOPE_THRESHOLD: f64 = 0.6;

/// The most common colors of one pixel's area and their heights.
struct AreaSample {
    color: MapColor,
    water_depth: i32,
    average_area_height: f64,
    /// Columns whose banners need checking, which reads block entities outside the chunk lock.
    banner_columns: Vec<(i32, i32)>,
}

/// Counts colors and keeps the first-added color on ties, like vanilla's
/// `LinkedHashMultiset` with `Multisets.copyHighestCountFirst`.
#[derive(Default)]
struct ColorCount {
    counts: Vec<(MapColor, i32)>,
}

impl ColorCount {
    fn add(&mut self, color: MapColor, occurrences: i32) {
        if let Some((_, count)) = self.counts.iter_mut().find(|(known, _)| *known == color) {
            *count += occurrences;
        } else {
            self.counts.push((color, occurrences));
        }
    }

    fn highest(&self) -> MapColor {
        let mut highest: Option<(MapColor, i32)> = None;
        for &(color, count) in &self.counts {
            if highest.is_none_or(|(_, best)| count > best) {
                highest = Some((color, count));
            }
        }
        highest.map_or(MapColor::NONE, |(color, _)| color)
    }
}

impl MapItem {
    /// Repaints the part of `data` around `player`.
    ///
    /// Vanilla loads every chunk the scan touches before reading it, blocking the tick.
    /// Steel never blocks a tick on chunk loading: a pixel over a chunk that is not loaded
    /// keeps its color, and the chunk is asked for with a
    /// [`MAP_UPDATE`](steel_registry::steel_ticket_types::MAP_UPDATE) ticket. The ticket
    /// holds the chunk while it loads and until the scan comes back to the column, which
    /// paints it; then the chunk unloads unless something else holds it.
    pub fn update(world: &World, player: &Arc<Player>, data: &mut MapItemSavedData) {
        if world.key != *data.dimension() {
            return;
        }
        let scale = 1_i32 << data.scale();
        let center_x = data.center_x();
        let center_z = data.center_z();
        let position = player.position();
        let player_img_x =
            (position.x - f64::from(center_x)).floor() as i32 / scale + HALF_MAP_SIZE;
        let player_img_y =
            (position.z - f64::from(center_z)).floor() as i32 / scale + HALF_MAP_SIZE;
        let mut radius = MAP_SIZE / scale;
        let has_ceiling = world.dimension_type.has_ceiling;
        if has_ceiling {
            radius /= 2;
        }

        let holding_player = data.get_holding_player(player);
        holding_player.step = holding_player.step.wrapping_add(1);
        let step = holding_player.step;
        let mut found_consecutive_changes = false;

        for img_x in player_img_x - radius + 1..player_img_x + radius {
            if (img_x & SCAN_PHASE_MASK) != (step & SCAN_PHASE_MASK) && !found_consecutive_changes {
                continue;
            }
            found_consecutive_changes = false;
            let mut previous_average_area_height = 0.0;
            // A column meets its chunks in order, so only the last request can repeat.
            let mut requested_chunk = None;

            for img_y in player_img_y - radius - 1..player_img_y + radius {
                if !(img_x >= 0 && img_y >= -1 && img_x < MAP_SIZE && img_y < MAP_SIZE) {
                    continue;
                }
                let distance_to_player_sqr =
                    (img_x - player_img_x).pow(2) + (img_y - player_img_y).pow(2);
                let dither_black = distance_to_player_sqr
                    > (radius - DITHER_EDGE_PIXELS) * (radius - DITHER_EDGE_PIXELS);
                let area_min_x = (center_x / scale + img_x - HALF_MAP_SIZE) * scale;
                let area_min_z = (center_z / scale + img_y - HALF_MAP_SIZE) * scale;
                let chunk_pos = ChunkPos::new(
                    SectionPos::block_to_section_coord(area_min_x),
                    SectionPos::block_to_section_coord(area_min_z),
                );
                let Some(sample) = world.chunk_map.with_full_chunk(chunk_pos, |chunk| {
                    sample_area(world, chunk, area_min_x, area_min_z, scale, has_ceiling)
                }) else {
                    if requested_chunk.replace(chunk_pos) != Some(chunk_pos) {
                        world.chunk_map.place_map_update_ticket(chunk_pos);
                    }
                    continue;
                };
                for (x, z) in sample.banner_columns {
                    data.check_banners(world, x, z);
                }

                let checker = (img_x + img_y) & 1;
                let water_depth = sample.water_depth / (scale * scale);
                let brightness = if sample.color == MapColor::WATER {
                    let diff = f64::from(water_depth) * WATER_DEPTH_SHADE
                        + f64::from(checker) * WATER_CHECKER_SHADE;
                    if diff < WATER_HIGH_THRESHOLD {
                        MapColorBrightness::High
                    } else if diff > WATER_LOW_THRESHOLD {
                        MapColorBrightness::Low
                    } else {
                        MapColorBrightness::Normal
                    }
                } else {
                    let diff = (sample.average_area_height - previous_average_area_height)
                        * SLOPE_SHADE
                        / f64::from(scale + SLOPE_SCALE_OFFSET)
                        + (f64::from(checker) - SLOPE_CHECKER_CENTER) * SLOPE_CHECKER_SHADE;
                    if diff > SLOPE_THRESHOLD {
                        MapColorBrightness::High
                    } else if diff < -SLOPE_THRESHOLD {
                        MapColorBrightness::Low
                    } else {
                        MapColorBrightness::Normal
                    }
                };

                previous_average_area_height = sample.average_area_height;
                if img_y >= 0
                    && distance_to_player_sqr < radius * radius
                    && (!dither_black || checker != 0)
                {
                    found_consecutive_changes |=
                        data.update_color(img_x, img_y, sample.color.get_packed_id(brightness));
                }
            }
        }
    }
}

/// Samples the `scale` by `scale` block area at (`area_min_x`, `area_min_z`).
fn sample_area(
    world: &World,
    chunk: FullChunkRef<'_>,
    area_min_x: i32,
    area_min_z: i32,
    scale: i32,
    has_ceiling: bool,
) -> AreaSample {
    let mut color_count = ColorCount::default();
    if has_ceiling {
        let mut ceiling_noise =
            area_min_x.wrapping_add(area_min_z.wrapping_mul(CEILING_NOISE_Z_FACTOR));
        ceiling_noise = ceiling_noise
            .wrapping_mul(ceiling_noise)
            .wrapping_mul(CEILING_NOISE_SQUARE_FACTOR)
            .wrapping_add(ceiling_noise.wrapping_mul(CEILING_NOISE_LINEAR_FACTOR));
        if (ceiling_noise >> CEILING_NOISE_BIT) & 1 == 0 {
            color_count.add(
                vanilla_blocks::DIRT.default_state().get_map_color(),
                CEILING_DIRT_WEIGHT,
            );
        } else {
            color_count.add(
                vanilla_blocks::STONE.default_state().get_map_color(),
                CEILING_STONE_WEIGHT,
            );
        }
        return AreaSample {
            color: color_count.highest(),
            water_depth: 0,
            average_area_height: CEILING_AREA_HEIGHT,
            banner_columns: Vec::new(),
        };
    }

    let min_y = world.get_min_y();
    let mut water_depth = 0;
    let mut average_area_height = 0.0;
    let mut banner_columns = Vec::new();
    for dx in 0..scale {
        for dz in 0..scale {
            let x = area_min_x + dx;
            let z = area_min_z + dz;
            let mut column_y = chunk.get_height(
                HeightmapType::WorldSurface,
                (x & 15) as usize,
                (z & 15) as usize,
            );
            let state = if column_y <= min_y {
                vanilla_blocks::BEDROCK.default_state()
            } else {
                let mut state;
                loop {
                    column_y -= 1;
                    state = chunk.get_block_state(BlockPos::new(x, column_y, z));
                    if state.get_map_color() != MapColor::NONE || column_y <= min_y {
                        break;
                    }
                }
                if column_y > min_y && !state.get_fluid_state().is_empty() {
                    let mut solid_y = column_y - 1;
                    loop {
                        let below = chunk.get_block_state(BlockPos::new(x, solid_y, z));
                        solid_y -= 1;
                        water_depth += 1;
                        if solid_y <= min_y || below.get_fluid_state().is_empty() {
                            break;
                        }
                    }
                    state = correct_state_for_fluid_block(state, BlockPos::new(x, column_y, z));
                }
                state
            };

            banner_columns.push((x, z));
            average_area_height += f64::from(column_y) / f64::from(scale * scale);
            color_count.add(state.get_map_color(), 1);
        }
    }

    AreaSample {
        color: color_count.highest(),
        water_depth,
        average_area_height,
        banner_columns,
    }
}

/// Vanilla `getCorrectStateForFluidBlock`: a fluid shows as its own block unless
/// the block holding it has a sturdy top.
fn correct_state_for_fluid_block(state: BlockStateId, pos: BlockPos) -> BlockStateId {
    let fluid_state = state.get_fluid_state();
    if !fluid_state.is_empty() && !state.is_face_sturdy_at(pos, Direction::Up) {
        fluid_state_to_block(fluid_state)
    } else {
        state
    }
}
