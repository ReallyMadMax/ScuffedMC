//! Private mineral surveys. Only the server samples loaded ore blocks.
use super::{Arc, Cast, Entity, Mining, Player, PowerBook, SECOND, World, message, shared::report};
use crate::inventory::container::Container as _;
use glam::{DVec3, Vec3};
use rustc_hash::FxHashMap;
use std::{fmt::Write as _, sync::LazyLock};
use steel_registry::{
    REGISTRY, TaggedRegistryExt as _, blocks::block_state_ext::BlockStateExt,
    vanilla_block_tags::BlockTag, vanilla_blocks as b, vanilla_item_tags::ItemTag,
    vanilla_items as items,
};
use steel_utils::{BlockPos, Direction};

const R: i32 = 12;
static OFFSETS: LazyLock<Vec<(i32, i32, i32)>> = LazyLock::new(|| {
    let mut v = Vec::new();
    for x in -R..=R {
        for y in -R..=R {
            for z in -R..=R {
                if x * x + y * y + z * z <= R * R {
                    v.push((x, y, z));
                }
            }
        }
    }
    v.sort_unstable_by_key(|&(x, y, z)| (x * x + y * y + z * z, y, x, z));
    v
});

#[derive(Default)]
pub(super) struct Prospect {
    center: Option<BlockPos>,
    cursor: usize,
    hits: Vec<(BlockPos, u8)>,
    next: u64,
    face: Option<Direction>,
}

fn rock(w: &World, pos: BlockPos) -> bool {
    if !w.is_loaded(pos) {
        return false;
    }
    let block = w.get_block_state(pos).get_block();
    [
        &BlockTag::BASE_STONE_OVERWORLD,
        &BlockTag::BASE_STONE_NETHER,
        &BlockTag::C_STONES,
        &BlockTag::C_COBBLESTONES,
    ]
    .iter()
    .any(|tag| block.has_tag(tag))
}
fn mineral(w: &World, pos: BlockPos) -> Option<u8> {
    if !w.is_loaded(pos) {
        return None;
    }
    let block = w.get_block_state(pos).get_block();
    if !block.has_tag(&BlockTag::C_ORES) {
        return None;
    }
    Some(
        [
            &BlockTag::C_ORES_COAL,
            &BlockTag::C_ORES_IRON,
            &BlockTag::C_ORES_COPPER,
            &BlockTag::C_ORES_GOLD,
            &BlockTag::C_ORES_DIAMOND,
            &BlockTag::C_ORES_EMERALD,
            &BlockTag::C_ORES_LAPIS,
            &BlockTag::C_ORES_REDSTONE,
            &BlockTag::C_ORES_QUARTZ,
            &BlockTag::C_ORES_NETHERITE_SCRAP,
        ]
        .iter()
        .position(|tag| block.has_tag(tag))
        .unwrap_or(10) as u8,
    )
}
pub(super) fn pick(p: &Player) -> bool {
    REGISTRY.items.is_in_tag(
        p.inventory.lock().get_selected_item().item(),
        &ItemTag::PICKAXES,
    )
}
fn pitch(distance: f64) -> f64 {
    (2. - distance / 9.).clamp(0.5, 2.)
}

// Hits are already ordered by distance. A diagonal seam or a change from
// stone to deepslate doesn't split a deposit of the same mineral.
fn pins(hits: &[(BlockPos, u8)]) -> Vec<(BlockPos, u8)> {
    let mut pool: FxHashMap<_, _> = hits.iter().copied().collect();
    let mut out = Vec::new();
    for &(pos, kind) in hits {
        if pool.remove(&pos).is_none() {
            continue;
        }
        out.push((pos, kind));
        if out.len() == 3 {
            break;
        }
        let mut stack = vec![pos];
        while let Some(a) = stack.pop() {
            for x in -1..=1 {
                for y in -1..=1 {
                    for z in -1..=1 {
                        let n = a.offset(x, y, z);
                        if pool.get(&n) == Some(&kind) {
                            pool.remove(&n);
                            stack.push(n);
                        }
                    }
                }
            }
        }
    }
    out
}

impl PowerBook {
    pub(crate) fn tap_stone(&self, p: &Player, w: &Arc<World>, at: BlockPos) {
        let mut running = self.running.lock();
        if pick(p)
            && !p.has_infinite_materials()
            && (rock(w, at)
                || (w.is_loaded(at)
                    && w.get_block_state(at).get_block().has_tag(&BlockTag::C_ORES)))
            && let Some(c) = running.iter_mut().find(|c| {
                c.class == Mining
                    && c.id == 25
                    && c.owner.upgrade().is_some_and(|a| a.id() == p.id())
                    && c.level.upgrade().is_some_and(|a| Arc::ptr_eq(&a, w))
            })
        {
            c.tap_midas(p, w, at);
        }
        let Some(c) = running.iter_mut().find(|c| {
            c.class == Mining
                && c.id == 0
                && c.owner.upgrade().is_some_and(|a| a.id() == p.id())
                && c.level.upgrade().is_some_and(|a| Arc::ptr_eq(&a, w))
        }) else {
            return;
        };
        if !pick(p) || !rock(w, at) {
            return;
        }
        c.prospect = Prospect {
            center: Some(at),
            ..Prospect::default()
        };
    }
}

impl Cast {
    pub(super) fn prepare_survey(
        &mut self,
        p: &Player,
        w: &Arc<World>,
        pos: BlockPos,
        face: Direction,
        miss: bool,
    ) -> bool {
        match self.id {
            25 if !pick(p) || p.has_infinite_materials() => {
                report(p, "Midas Vein · cast with a pickaxe in Survival");
                return false;
            }
            31 => {
                if miss
                    || !w.is_loaded(pos)
                    || !p.is_within_block_interaction_range(pos)
                    || !p.may_interact(w, pos)
                    || p.has_infinite_materials()
                {
                    report(p, "Junction · aim at a nearby sign in Survival");
                    return false;
                }
                return self.junction(p, w, pos);
            }
            23 => {
                if miss
                    || !w.is_loaded(pos)
                    || !p.is_within_block_interaction_range(pos)
                    || !p.may_interact(w, pos)
                    || w.get_block_state(pos).get_block() != &b::BELL
                    || w.get_block_entity(pos).is_none()
                    || w.can_see_sky(pos.above())
                    || p.has_infinite_materials()
                    || !pick(p)
                {
                    report(
                        p,
                        "Heart of Gold · aim a pickaxe at a covered bell in Survival",
                    );
                    return false;
                }
                crate::behavior::blocks::BellBlock::ring(Some(p), w, pos, p.direction_yaw());
                report(
                    p,
                    "Heart of Gold · keep your pick out to collect exposed ore",
                );
            }
            0 => {
                report(p, "Stone Song · tap stone with a pickaxe");
            }
            8 => {
                if miss
                    || !face.is_horizontal()
                    || !p.is_within_block_interaction_range(pos)
                    || !pick(p)
                {
                    report(p, "Handholds · aim a pickaxe at a stone wall");
                    return false;
                }
                let normal = face.offset_vec().as_dvec3();
                let side = normal.cross(DVec3::Y);
                for dy in [0, -1, -2, 1, 2, 3, 4, 5] {
                    let at = pos.offset(0, dy, 0);
                    if !rock(w, at)
                        || !p.may_interact(w, at)
                        || !w.is_loaded(face.relative(at))
                        || !w.get_block_state(face.relative(at)).is_air()
                    {
                        continue;
                    }
                    let step = at.get_center() + normal * 0.54;
                    self.path.push(step);
                    let width = side.abs() * 0.38 + normal.abs() * 0.16 + DVec3::Y * 0.11;
                    for sign in [-1., 1.] {
                        let offset = side * 0.19 * sign + DVec3::Y * (sign * 0.23);
                        self.landmark.mounted(
                            w,
                            step + offset - width * 0.5,
                            &b::CHISELED_DEEPSLATE,
                            width.as_vec3(),
                            10,
                        );
                        let lip = width.with_y(0.035);
                        self.landmark.mounted(
                            w,
                            step + offset + 0.068 * DVec3::Y - lip * 0.5,
                            &b::SMOOTH_STONE,
                            lip.as_vec3(),
                            12,
                        );
                    }
                }
                if self.path.is_empty() {
                    report(p, "Handholds · find exposed stone");
                    return false;
                }
                self.prospect.face = Some(face);
                report(
                    p,
                    "Handholds · push against the grips or hold jump to climb",
                );
            }
            15 => {
                if miss
                    || !face.is_horizontal()
                    || !p.is_within_block_interaction_range(pos)
                    || !rock(w, pos)
                    || !p.may_interact(w, pos)
                {
                    report(p, "Crystal Lens · aim at a nearby stone wall");
                    return false;
                }
                if !p.has_infinite_materials() {
                    let mut inv = p.inventory.lock();
                    if inv.get_offhand_item().is(&items::AMETHYST_SHARD) {
                        inv.get_offhand_item_mut().shrink_one();
                    } else if let Some(slot) =
                        (0..36).find(|&i| inv.get_item(i).is(&items::AMETHYST_SHARD))
                    {
                        inv.remove_item(slot, 1);
                    } else {
                        drop(inv);
                        report(p, "Crystal Lens · carry one amethyst shard");
                        return false;
                    }
                }
                let normal = face.offset_vec().as_dvec3();
                let base = pos.get_center() + normal * 0.54;
                for (dy, size) in [(-0.12, 0.16), (0., 0.24), (0.12, 0.13)] {
                    self.landmark.mounted(
                        w,
                        base + DVec3::Y * dy - DVec3::splat(size / 2.),
                        &b::AMETHYST_BLOCK,
                        Vec3::splat(size as f32),
                        15,
                    );
                }
                self.prospect.center = Some(pos);
                report(p, "Crystal Lens · scanning stone");
            }
            16 => {
                let inv = p.inventory.lock();
                if !inv.get_selected_item().is(&items::COMPASS)
                    && !inv.get_offhand_item().is(&items::COMPASS)
                {
                    drop(inv);
                    report(p, "Surveyor · hold a compass in either hand");
                    return false;
                }
                self.prospect.center = Some(p.block_position());
            }
            _ => {}
        }
        true
    }

    pub(super) fn handholds(&self, w: &World) {
        let Some(face) = self.prospect.face else {
            return;
        };
        if !self.age.is_multiple_of(3) {
            return;
        }
        let normal = face.offset_vec().as_dvec3();
        for ally in super::allies(w, self.path[0], 10.) {
            if ally.is_passenger()
                || !(ally.last_client_input().jump() || ally.horizontal_collision())
            {
                continue;
            }
            if self.path.iter().any(|at| {
                let d = ally.position() - *at;
                let depth = d.dot(normal);
                (-1.7..0.65).contains(&d.y)
                    && (0.05..0.68).contains(&depth)
                    && (d.with_y(0.) - depth * normal).length_squared() < 0.45
                    && rock(w, BlockPos::from(*at - normal * 0.54))
            }) {
                ally.reset_fall_distance();
                super::push(ally.as_ref(), DVec3::Y * 0.38);
            }
        }
    }

    pub(super) fn prospect(&mut self, p: &Player, w: &World) {
        let scan = &mut self.prospect;
        let Some(center) = scan.center else {
            return;
        };
        let song = self.id == 0;
        if scan.cursor < OFFSETS.len() {
            let stop = (scan.cursor + 768).min(OFFSETS.len());
            for &(x, y, z) in &OFFSETS[scan.cursor..stop] {
                let at = center.offset(x, y, z);
                if let Some(kind) = mineral(w, at) {
                    scan.hits.push((at, kind));
                    if song {
                        break;
                    }
                }
            }
            scan.cursor = if song && !scan.hits.is_empty() {
                OFFSETS.len()
            } else {
                stop
            };
            if scan.cursor < OFFSETS.len() {
                return;
            }
            scan.hits.retain(|&(at, kind)| mineral(w, at) == Some(kind));
            if song && !scan.hits.is_empty() {
                report(p, "Stone Song · follow the chime");
            }
            if !song {
                let lens = self.id == 15;
                if !lens {
                    scan.hits = pins(&scan.hits);
                }
                p.send_packet(message(if lens { "lens" } else { "pins" }));
                for batch in scan.hits.chunks(96) {
                    let mut msg = String::from(if lens { "ore" } else { "pin" });
                    for &(at, kind) in batch {
                        let _ = write!(msg, " {} {} {} {kind}", at.x(), at.y(), at.z());
                    }
                    p.send_packet(message(&msg));
                }
                let count = scan.hits.len();
                report(
                    p,
                    &if lens {
                        format!("Crystal Lens · {count} ore blocks · 10s")
                    } else {
                        format!("Surveyor · {count} veins pinned")
                    },
                );
                if lens {
                    self.duration = self.age + 10 * SECOND;
                }
                scan.center = None;
                return;
            }
        }
        if self.age < scan.next {
            return;
        }
        let Some(&(at, kind)) = scan.hits.first() else {
            report(p, "Stone Song · no vein within 12 blocks");
            scan.center = None;
            return;
        };
        if mineral(w, at) != Some(kind) {
            scan.center = None;
            report(p, "Stone Song · vein gone, tap again");
            return;
        }
        let distance = p.position().distance(at.get_center());
        scan.next = self.age + 6 + distance.min(15.) as u64;
        if distance <= 16. && pick(p) {
            p.send_packet(message(&format!(
                "song {} {} {} {:.3}",
                at.x(),
                at.y(),
                at.z(),
                pitch(distance)
            )));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lens_requires_a_wall_and_a_shard_and_reveals_only_inside_the_sphere() {
        use crate::{
            behavior::init_behaviors,
            entity::{init_entities, next_entity_id},
            player::ResetReason,
            test_support::{TestPlayerBuilder, fresh_test_world, insert_ready_full_chunk},
        };
        use steel_registry::{init_vanilla_registry, item_stack::ItemStack};
        use steel_utils::{ChunkPos, types::UpdateFlags};
        init_vanilla_registry();
        init_behaviors();
        init_entities();
        let fixture = fresh_test_world("mining_lens");
        let w = &fixture.world;
        insert_ready_full_chunk(w, ChunkPos::new(0, 0));
        let p = TestPlayerBuilder::new(Arc::clone(w), "Prospector", next_entity_id()).build();
        assert!(w.add_player(Arc::clone(&p), ResetReason::InitialJoin));
        let _ = p.mark_joined_world();
        let wall = BlockPos::new(8, 65, 8);
        p.teleport_to(wall.get_center() + DVec3::Z * 3. - DVec3::Y)
            .unwrap();
        w.set_block(wall, b::STONE.default_state(), UpdateFlags::UPDATE_NONE);
        let mut cast = Cast::new(&p, w, Mining, 15, 220);
        assert!(!cast.prepare_survey(&p, w, wall, Direction::South, false));
        p.inventory
            .lock()
            .set_selected_item(ItemStack::with_count(&items::AMETHYST_SHARD, 2));
        assert!(!cast.prepare_survey(&p, w, wall, Direction::Up, false));
        assert_eq!(p.inventory.lock().get_selected_item().count(), 2);
        assert!(cast.prepare_survey(&p, w, wall, Direction::South, false));
        assert_eq!(p.inventory.lock().get_selected_item().count(), 1);
        let inside = wall.offset(0, 12, 0);
        w.set_block(
            inside,
            b::DIAMOND_ORE.default_state(),
            UpdateFlags::UPDATE_NONE,
        );
        w.set_block(
            inside.east(),
            b::IRON_ORE.default_state(),
            UpdateFlags::UPDATE_NONE,
        );
        for t in 0..10 {
            cast.age = t;
            cast.prospect(&p, w);
        }
        assert_eq!(cast.prospect.hits, [(inside, 4)]);
        assert_eq!(cast.duration - cast.age, 200);
        assert_eq!(w.get_block_state(wall), b::STONE.default_state());
    }

    #[test]
    fn nearest_first_and_bounded() {
        assert_eq!(OFFSETS[0], (0, 0, 0));
        assert_eq!(OFFSETS.len(), 7153);
        assert!(
            OFFSETS
                .iter()
                .map(|&(x, y, z)| x * x + y * y + z * z)
                .is_sorted()
        );
        assert!(pitch(2.) > pitch(7.) && pitch(7.) > pitch(12.));
    }
    #[test]
    fn pins_merge_diagonals_but_preserve_different_ores() {
        let at = BlockPos::new(0, 60, 0);
        let hits = [
            (at, 2),
            (at.offset(1, 1, 1), 2),
            (at.offset(2, 2, 2), 2),
            (at.east(), 4),
            (at.offset(5, 0, 0), 2),
            (at.offset(6, 0, 0), 5),
        ];
        assert_eq!(pins(&hits), [hits[0], hits[3], hits[4]]);
    }
}
