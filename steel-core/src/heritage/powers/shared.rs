//! Shared skill test actions. Item upgrades apply to combat snapshots only.
mod resonance;
use super::{
    Arc, Bard, Cast, ClipBlockShape, ClipFluid, DVec3, Druid, Enchanting, Entity, MAX_TARGETS,
    Mining, Player, PowerBook, SECOND, Survival, World, WorldAabb, allies, message, push,
};
use crate::player::game_mode::block_breaking::Harvest;
use crate::{
    behavior::blocks::ChestBlock,
    block_entity::entities::{ChestBlockEntity, with_container_at},
    entity::entities::ItemEntity,
    inventory::lock::ContainerRef,
};
use rustc_hash::FxHashSet;
use std::collections::VecDeque;
use steel_registry::{REGISTRY, TaggedRegistryExt as _, vanilla_item_tags::ItemTag};
use steel_registry::{
    blocks::block_state_ext::BlockStateExt, item_stack::ItemStack, sound_events,
    vanilla_block_tags::BlockTag, vanilla_blocks as blocks, vanilla_enchantments as ench,
};
use steel_utils::{BlockPos, Direction, Downcast};

const SCAN_PER_TICK: usize = 512;
const HEART_LIMIT: usize = 128;
const MINE_PER_TICK: usize = 8;
const MAX_VEIN: usize = 128;

const SURVEY_RANGE: i32 = 12;

fn ore(w: &World, pos: BlockPos) -> bool {
    w.is_loaded(pos)
        && w.get_block_state(pos)
            .get_block()
            .has_tag(&BlockTag::C_ORES)
}
fn neighbours(pos: BlockPos) -> [BlockPos; 6] {
    [
        pos.above(),
        pos.below(),
        pos.east(),
        pos.west(),
        pos.north(),
        pos.south(),
    ]
}
pub(super) fn ready_to_mine(p: &Player) -> bool {
    if !p.is_crouching()
        || !REGISTRY.items.is_in_tag(
            p.inventory.lock().get_selected_item().item(),
            &ItemTag::PICKAXES,
        )
    {
        report(p, "Crouch with a pickaxe to mine. Release crouch to stop.");
        return false;
    }
    true
}
fn copies(midas: bool, silk: bool, item: &ItemStack) -> usize {
    if midas && !silk && !REGISTRY.items.is_in_tag(item.item(), &ItemTag::C_ORES) {
        3
    } else {
        1
    }
}
// A cast links only the chest the player stands on. Recheck both halves on
// each delivery, including locks, distance, pending loot and build permission.
pub(super) fn accessible_chest(p: &Player, w: &World, at: BlockPos) -> bool {
    if !w.is_loaded(at) {
        return false;
    }
    let Some(chest) = ChestBlock::get_container(w.get_block_state(at), w, at, false) else {
        return false;
    };
    chest.owners.iter().all(|owner| {
        p.may_interact(w, owner.get_block_pos())
            && owner
                .downcast_ref::<ChestBlockEntity>()
                .is_some_and(|chest| chest.can_open(p))
            && owner
                .as_randomizable_container()
                .is_some_and(|r| r.loot_table().is_none())
    }) && chest
        .containers
        .iter()
        .all(|container| container.still_valid(p))
}

fn mine(
    p: &Player,
    w: &Arc<World>,
    pos: BlockPos,
    harvest: Harvest,
    destination: Option<BlockPos>,
) -> bool {
    if !w.is_loaded(pos) || !p.may_interact(w, pos) || !p.get_abilities().may_build {
        return false;
    }
    let state = w.get_block_state(pos);
    if state.has_block_entity()
        || !p
            .inventory
            .lock()
            .get_selected_item()
            .is_correct_tool_for_drops(state)
    {
        return false;
    }
    let silk = p
        .inventory
        .lock()
        .get_selected_item()
        .get_enchantment_level(&ench::SILK_TOUCH.key)
        > 0;
    p.block_breaking
        .lock()
        .break_for_harvest(p, w, pos, harvest, |item| {
            let copies = copies(harvest == Harvest::Midas, silk, &item);
            for _ in 0..copies {
                let mut drop_stack = item.copy_with_count(item.count());
                if let Some(at) = destination.filter(|&at| accessible_chest(p, w, at))
                    && let Some(left) = with_container_at(
                        w,
                        at,
                        &ContainerRef::from(&p.inventory),
                        Direction::Down,
                        |dest| dest.add_item(drop_stack.clone()),
                    )
                {
                    if left.is_empty() {
                        continue;
                    }
                    drop_stack = left;
                }
                let rest = p.inventory.lock().add_or_return(drop_stack);
                if !rest.is_empty() {
                    w.pop_resource(p.block_position(), rest);
                }
            }
        })
}
pub(super) fn magnet(p: &Player, w: &World, at: DVec3, r: f64) {
    let items = w
        .get_entities_in_aabb_matching(&WorldAabb::of_size(at, r * 2., r * 2., r * 2.), |e| {
            e.downcast_ref::<ItemEntity>().is_some()
        });
    for entity in items.iter().take(MAX_TARGETS) {
        if let Some(drop) = entity.as_ref().downcast_ref::<ItemEntity>()
            && drop.get_owner().is_none_or(|owner| owner == p.uuid())
            && drop.position().distance(at) <= r
        {
            push(
                drop,
                ((p.position() + DVec3::Y * 0.6 - drop.position()) * 0.35).clamp_length_max(1.8),
            );
        }
    }
}
pub(super) fn mark(p: &Player, pos: BlockPos) {
    p.send_packet(message(&format!(
        "mark {} {} {}",
        pos.x(),
        pos.y(),
        pos.z()
    )));
}
pub(super) fn report(p: &Player, text: &str) {
    p.send_packet(message(&format!("info {text}")));
}
fn aimed(c: &Cast, w: &World) -> BlockPos {
    w.clip(
        c.origin,
        c.origin + c.aim * 8.,
        ClipBlockShape::Outline,
        ClipFluid::None,
    )
    .block_pos
}

#[derive(Default)]
pub(super) struct Survey {
    destination: Option<BlockPos>,
    cursor: usize,
    found: usize,
    harvested: usize,
    tap: Option<BlockPos>,
    pub(super) route: VecDeque<(BlockPos, i32, i32)>,
    queue: VecDeque<BlockPos>,
    visited: FxHashSet<BlockPos>,
}
impl Cast {
    pub(super) fn tap_midas(&mut self, p: &Player, w: &World, at: BlockPos) {
        let scan = &mut self.survey;
        if scan.tap.is_some() {
            return;
        }
        scan.tap = Some(at);
        scan.cursor = 0;
        scan.found = 0;
        if ore(w, at) && !w.builds.protected(at) {
            scan.queue.push_back(at);
        }
        super::workshop::signal(w, "midas", at, at);
        report(p, "Midas Vein · harvesting this chunk");
    }
    fn midas(&mut self, p: &Player, w: &Arc<World>) {
        if self.age == 0 {
            report(p, "Midas Vein · tap stone or ore with a pickaxe for 60s");
        }
        let scan = &mut self.survey;
        let Some(origin) = scan.tap else {
            return;
        };
        if !super::prospecting::pick(p) || !w.is_loaded(origin) || p.has_infinite_materials() {
            scan.tap = None;
            scan.queue.clear();
            report(
                p,
                "Midas Vein · keep the chunk loaded and hold your pickaxe",
            );
            return;
        }
        let total = w.get_height() as usize * 256;
        for _ in 0..SCAN_PER_TICK {
            if scan.cursor >= total || scan.queue.len() >= MAX_VEIN {
                break;
            }
            let n = scan.cursor as i32;
            scan.cursor += 1;
            // Visit the tap's height first, then alternate down and up, wrapping at world limits.
            let layer = n / 256;
            let dy = if layer % 2 == 0 {
                layer / 2
            } else {
                -(layer + 1) / 2
            };
            let y =
                w.get_min_y() + (origin.y() - w.get_min_y() + dy).rem_euclid(w.get_height() as i32);
            let pos = BlockPos::new(
                (origin.x() & !15) + (n & 15),
                y,
                (origin.z() & !15) + ((n / 16) & 15),
            );
            if pos != origin && ore(w, pos) && !w.builds.protected(pos) {
                scan.queue.push_back(pos);
            }
        }
        for _ in 0..MINE_PER_TICK {
            let Some(pos) = scan.queue.pop_front() else {
                break;
            };
            if ore(w, pos)
                && !w.builds.protected(pos)
                && mine(p, w, pos, Harvest::Midas, scan.destination)
            {
                scan.found += 1;
                if scan.found <= 8 || scan.found.is_multiple_of(8) {
                    super::workshop::signal(
                        w,
                        "gild",
                        pos,
                        scan.destination
                            .unwrap_or_else(|| p.block_position().above()),
                    );
                }
            }
        }
        if scan.cursor >= total && scan.queue.is_empty() {
            report(
                p,
                &format!("Midas Vein harvested {} ore blocks.", scan.found),
            );
            scan.tap = None;
        }
    }
    /// A bounded wave can turn a corner but cannot jump through a solid wall.
    /// Transmit only the exposed faces, grouped by distance from the singer.
    fn soundcheck(&mut self, p: &Player, w: &World) {
        use std::fmt::Write as _;
        const WAVE_RANGE: i32 = 18;
        const CELLS_PER_MESSAGE: usize = 120;
        let at = BlockPos::from(self.origin);
        let scan = &mut self.survey;
        if self.age == 0 {
            scan.queue.push_back(at);
            scan.visited.insert(at);
            w.play_block_sound(&sound_events::BLOCK_AMETHYST_BLOCK_CHIME, at, 1., 0.6, None);
        }
        let mut surfaces = Vec::new();
        for _ in 0..scan.queue.len().min(SCAN_PER_TICK) {
            let Some(pos) = scan.queue.pop_front() else {
                break;
            };
            if !w.is_loaded(pos) || !w.get_block_state(pos).is_air() {
                continue;
            }
            let mut faces = 0;
            for (side, next) in neighbours(pos).into_iter().enumerate() {
                if !w.is_loaded(next) {
                    continue;
                }
                if !w.get_block_state(next).is_air() {
                    faces |= 1 << side;
                } else if at.get_center().distance_squared(next.get_center())
                    <= f64::from(WAVE_RANGE * WAVE_RANGE)
                    && scan.visited.insert(next)
                {
                    scan.queue.push_back(next);
                }
            }
            // Directly touching the ceiling is conclusive even while sky light updates.
            if faces != 0
                && (faces & 1 != 0
                    || w.height_at(
                        crate::chunk::heightmap::HeightmapType::MotionBlocking,
                        pos.x(),
                        pos.z(),
                    )
                    .is_some_and(|roof| roof > pos.y()))
            {
                // Six bits per signed offset (biased by 32), then six face bits.
                let code = ((pos.x() - at.x() + 32) << 18)
                    | ((pos.y() - at.y() + 32) << 12)
                    | ((pos.z() - at.z() + 32) << 6)
                    | faces;
                surfaces.push(code);
            }
        }
        if !surfaces.is_empty() && scan.found == 0 {
            w.play_block_sound(&sound_events::BLOCK_AMETHYST_BLOCK_CHIME, at, 1., 1.5, None);
        }
        scan.found += surfaces.len();
        for batch in surfaces.chunks(CELLS_PER_MESSAGE) {
            let mut msg = format!("sonar {} {} {}", at.x(), at.y(), at.z());
            for cell in batch {
                let _ = write!(msg, " {cell}");
            }
            p.send_packet(message(&msg));
        }
        if scan.queue.is_empty() || self.age >= self.duration {
            report(p, &format!("Soundcheck · {} cave surfaces", scan.found));
            self.duration = self.age;
        }
    }

    pub(super) fn survey(&mut self, p: &Player, w: &Arc<World>) {
        if self.class == Bard && self.id == 9 {
            self.soundcheck(p, w);
            return;
        }
        let radius = if self.id == 23 { 32 } else { SURVEY_RANGE };
        let width = radius * 2 + 1;
        let origin = if self.id == 23 {
            BlockPos::from(self.end)
        } else {
            BlockPos::containing(self.origin.x, self.origin.y, self.origin.z)
        };
        let scan = &mut self.survey;
        let limit = match self.id {
            23 => HEART_LIMIT,
            16 => 3,
            0 | 1 => 1,
            _ => 32,
        };
        for _ in 0..SCAN_PER_TICK {
            if scan.found >= limit || scan.cursor >= width.pow(3) as usize {
                break;
            }
            let index = scan.cursor as i32;
            scan.cursor += 1;
            // Walk a square spiral of horizontal columns, nearest first.
            let axis = |n: i32| if n % 2 == 0 { -(n / 2) } else { (n + 1) / 2 };
            let x = axis(index / width % width);
            let y = axis(index % width);
            let z = axis(index / width / width);
            if x * x + y * y + z * z > radius * radius {
                continue;
            }
            let pos = origin.offset(x, y, z);
            if !w.is_loaded(pos) {
                continue;
            }
            let state = w.get_block_state(pos);
            let matched = match (self.class, self.id) {
                (Bard, 1) => state.get_block() == &blocks::NOTE_BLOCK,
                (Druid, 5) => state.get_block().has_tag(&BlockTag::FLOWERS),
                (Mining, 1) => state.is_air() && y < -2 && !w.can_see_sky(pos),
                (Mining, 9) => state.get_block().has_tag(&BlockTag::RAILS),
                (Mining, 19) => state.get_block() == &blocks::AMETHYST_CLUSTER,
                _ => ore(w, pos),
            };
            if !matched {
                continue;
            }
            if self.id == 23 {
                if w.builds.protected(pos)
                    || !neighbours(pos).iter().any(|&next| {
                        !scan.visited.contains(&next)
                            && w.is_loaded(next)
                            && w.get_block_state(next).is_air()
                    })
                {
                    continue;
                }
                scan.queue.push_back(pos);
            } else {
                if self.class == Druid {
                    let center = pos.get_center();
                    if scan.found == 0
                        || center.distance_squared(self.origin)
                            < self.end.distance_squared(self.origin)
                    {
                        self.end = center;
                    }
                } else {
                    mark(p, pos);
                }
                if scan.found == 0 {
                    let distance = p.position().distance(pos.get_center());
                    w.play_block_sound(
                        &sound_events::BLOCK_AMETHYST_BLOCK_CHIME,
                        pos,
                        1.,
                        (2. - distance / 12.).max(0.5) as f32,
                        None,
                    );
                }
            }
            scan.found += 1;
        }
        if self.class == Druid && scan.found > 0 {
            let _ = self.echoes.guide(
                w,
                p.position() + DVec3::Y,
                self.end + DVec3::Y * 0.4,
                &steel_registry::vanilla_entities::BEE,
                0.32,
            );
            if self.age.is_multiple_of(10) {
                mark(p, BlockPos::from(self.end));
            }
        }
        if self.id == 23 {
            for _ in 0..MINE_PER_TICK {
                let Some(pos) = scan.queue.pop_front() else {
                    break;
                };
                if ore(w, pos) && !w.builds.protected(pos) && mine(p, w, pos, Harvest::Heart, None)
                {
                    scan.visited.insert(pos);
                    scan.harvested += 1;
                    super::workshop::signal(w, "gold", pos, p.block_position().above());
                }
            }
            if (scan.found >= limit || scan.cursor >= width.pow(3) as usize)
                && scan.queue.is_empty()
            {
                report(
                    p,
                    &format!(
                        "Heart of Gold · {} exposed ore blocks collected",
                        scan.harvested
                    ),
                );
                self.duration = self.age;
            }
        }
    }
    fn vein(&mut self, p: &Player, w: &Arc<World>) {
        let root = aimed(self, w);
        let scan = &mut self.survey;
        if self.age == 0 {
            if !ore(w, root) {
                report(p, "Aim at an ore vein.");
                return;
            }
            scan.queue.push_back(root);
            let kind = w.get_block_state(root).get_block();
            while let Some(pos) = scan.queue.pop_front() {
                if scan.visited.len() >= MAX_VEIN {
                    break;
                }
                if !w.is_loaded(pos)
                    || w.get_block_state(pos).get_block() != kind
                    || !scan.visited.insert(pos)
                {
                    continue;
                }
                scan.queue.extend(neighbours(pos));
            }
            if self.id == 30 {
                report(p, &format!("{} connected ore blocks", scan.visited.len()));
                return;
            }
            scan.queue.extend(scan.visited.iter().copied());
        }
        for _ in 0..MINE_PER_TICK {
            let Some(pos) = scan.queue.pop_front() else {
                break;
            };
            if ore(w, pos) {
                mine(p, w, pos, Harvest::Normal, None);
            }
        }
    }
    fn bore(&mut self, p: &Player, w: &Arc<World>) {
        if self.survey.found > 0 || !self.age.is_multiple_of(4) {
            return;
        }
        let step = 1 + (self.age / 4) as i32;
        if step > 256 {
            return;
        }
        let radius = if self.id == 24 { 2 } else { 1 };
        let (dx, dz) = if self.aim.x.abs() > self.aim.z.abs() {
            (self.aim.x.signum() as i32, 0)
        } else {
            (0, self.aim.z.signum() as i32)
        };
        let base = BlockPos::containing(self.origin.x, self.origin.y, self.origin.z).offset(
            dx * step,
            0,
            dz * step,
        );
        let (base, dx, dz) = if self.id == 31 {
            let Some(next) = self.survey.route.pop_front() else {
                self.duration = self.age;
                report(p, "Junction · reached station");
                return;
            };
            next
        } else {
            (base, dx, dz)
        };
        let mut blocks = Vec::new();
        for across in -radius..=radius {
            for y in -radius..=radius {
                let pos = base.offset(dz * across, y, dx * across);
                let state = w.get_block_state(pos);
                if state.is_air() && w.is_loaded(pos) {
                    continue;
                }
                if !w.is_loaded(pos)
                    || w.builds.protected(pos)
                    || ![BlockTag::BASE_STONE_OVERWORLD, BlockTag::BASE_STONE_NETHER]
                        .iter()
                        .any(|tag| state.get_block().has_tag(tag))
                {
                    self.duration = self.age;
                    report(p, "Bore stopped at the edge of plain stone.");
                    return;
                }
                blocks.push(pos);
            }
        }
        if self.id == 24 {
            for across in -radius..=radius {
                let floor = base.offset(dz * across, -radius - 1, dx * across);
                if w.is_loaded(floor)
                    && w.get_block_state(floor).get_block() == &blocks::LAVA
                    && !super::miners::place(
                        p,
                        w,
                        floor,
                        &blocks::COBBLESTONE,
                        &steel_registry::vanilla_items::COBBLESTONE,
                    )
                {
                    self.duration = self.age;
                    report(
                        p,
                        "Deep Roads · stock cobblestone in the hotbar to bridge lava.",
                    );
                    return;
                }
            }
        }
        if self.id == 18 && !super::miners::roadbed(p, w, base.below(), dx, dz, step) {
            self.duration = self.age;
            return;
        }
        for pos in blocks {
            if !mine(p, w, pos, Harvest::Normal, self.survey.destination) {
                self.duration = self.age;
                return;
            }
        }
        if self.id == 31 {
            super::workshop::signal(w, "rail", base.below(), base.below());
        }
        if self.id == 18 {
            if !super::miners::track(p, w, base.below(), dx, dz, self.survey.cursor == 0) {
                self.duration = self.age;
                return;
            }
            self.survey.cursor = (self.survey.cursor + 1) % 6;
        }
        if self.id == 24 {
            let front = base.get_center();
            self.locomotive(w, front, DVec3::new(f64::from(dx), 0., f64::from(dz)));
            let update = format!(
                "engine {} {:.1} {:.1} {:.1} {dx} {dz}",
                p.id(),
                front.x,
                front.y,
                front.z
            );
            for viewer in allies(w, front, 80.) {
                viewer.send_packet(message(&update));
            }
            magnet(p, w, front, 4.);
        }
    }
    pub(super) fn shared(&mut self, p: &Arc<Player>, w: &Arc<World>, book: &PowerBook, now: u64) {
        if self.age == self.duration {
            return;
        }
        if self.class == Mining && matches!(self.id, 13 | 14 | 18 | 24 | 31) && !ready_to_mine(p) {
            self.duration = self.age;
            return;
        }
        if self.class == Mining && self.id == 23 && !super::prospecting::pick(p) {
            self.duration = self.age;
            report(p, "Heart of Gold · pickaxe required");
            return;
        }
        let here = p.position();
        if self.age == 0 && self.class == Mining && matches!(self.id, 24 | 25) {
            let at = BlockPos::from(here - DVec3::Y * 0.25);
            if accessible_chest(p, w, at) {
                self.survey.destination = Some(at);
                report(
                    p,
                    "Chest linked for this cast. Overflow goes to your inventory.",
                );
            }
        }
        let block = p.block_position();
        match (self.class, self.id) {
            (Mining, 25) => self.midas(p, w),
            (Mining, 0 | 15 | 16) => self.prospect(p, w),
            (Mining, 1 | 9 | 19 | 23) => self.survey(p, w),
            (Mining, 2) if self.age.is_multiple_of(4) => magnet(p, w, here, 8.),
            (Mining, 6 | 28) if self.age == 0 => {
                for depth in 1..=96 {
                    let pos = block.below_n(depth);
                    if !w.is_loaded(pos) {
                        break;
                    }
                    let state = w.get_block_state(pos);
                    if state.is_air() || state.get_block() == &blocks::LAVA {
                        mark(p, pos);
                        report(
                            p,
                            &format!(
                                "{} · {depth} blocks below",
                                if state.is_air() { "Open space" } else { "Lava" }
                            ),
                        );
                        break;
                    }
                }
            }
            (Mining, 7) if self.age.is_multiple_of(10) => {
                let point = here + p.look_angle() * 2.;
                let pos = BlockPos::containing(point.x, point.y, point.z);
                if w.get_block_state(pos).get_block() == &blocks::LAVA {
                    mark(p, pos);
                    w.play_block_sound(
                        &sound_events::BLOCK_AMETHYST_BLOCK_CHIME,
                        pos,
                        1.,
                        2.,
                        None,
                    );
                }
            }
            (Mining, 8) => self.handholds(w),
            (Mining, 13 | 30) => self.vein(p, w),
            (Mining, 14 | 18 | 24 | 31) => self.bore(p, w),
            (Mining, 26) if self.age == 0 => book.station(p, w),
            (Survival, 2 | 4 | 16 | 20) => self.campsite(p, w, book),
            (Survival, 0 | 25) => self.camp(p, w, book),
            (Survival, 6) if self.age == 0 => report(
                p,
                &format!("X {}   Y {}   Z {}", block.x(), block.y(), block.z()),
            ),
            (Survival, 8) if p.horizontal_collision() && p.on_ground() => {
                push(p.as_ref(), DVec3::Y * 0.75)
            }
            (Survival, 11 | 12 | 18 | 21 | 22) => self.parkour(p, w),
            (Survival, 13) => self.hearth(p, w),
            (Survival, 26) => self.fly_island(p, w, book),
            (Survival, 24) if self.age.is_multiple_of(2) => self.clouds(p, w),
            (Enchanting, 25) if self.age == 0 => {
                let armour = p.is_crouching();
                let Some(start) =
                    w.clock_total_ticks(&steel_registry::vanilla_world_clocks::OVERWORLD)
                else {
                    report(p, "Worldscript needs a daylight clock.");
                    self.duration = 0;
                    return;
                };
                self.inn_day = Some(start);
                for ally in allies(w, here, 24.) {
                    book.enchantments
                        .lock()
                        .entry(ally.id())
                        .or_default()
                        .script = Some(Inscription {
                        world: Arc::downgrade(w),
                        player: Arc::downgrade(&ally),
                        start,
                        armour,
                    });
                    report(
                        &ally,
                        if armour {
                            "Worldscript · Protection + Fire Protection until dawn"
                        } else {
                            "Worldscript · Sharpness + Smite until dawn"
                        },
                    );
                }
            }
            (Enchanting, 25) if now.is_multiple_of(SECOND) => {
                if self.inn_day.is_none_or(|start| !script_live(w, start)) {
                    self.duration = self.age;
                }
            }
            (Enchanting, 18 | 21 | 29) => self.resonate(p, book, now),
            (Enchanting, 24 | 26) if self.age == 0 => {
                let targets = if self.id == 26 {
                    allies(w, here, 24.)
                } else {
                    vec![Arc::clone(p)]
                };
                for ally in targets {
                    let buffs = {
                        let mut all = book.enchantments.lock();
                        let state = all.entry(ally.id()).or_default();
                        state.recipient = Arc::downgrade(&ally);
                        state.refresh(self.id, now + self.duration);
                        state.clone()
                    };
                    buffs.preview(&ally, now);
                    report(
                        &ally,
                        if self.id == 26 {
                            "Arcane Flood · triple enchantments and free shots for 90s"
                        } else {
                            "Overchannel · double enchantments for 45s · spent 10 levels"
                        },
                    );
                }
            }
            (Enchanting, 1) if self.age == 0 => {
                let mut inv = p.inventory.lock();
                let stack = inv.get_selected_item_mut();
                if stack.item != &*steel_registry::vanilla_items::ENCHANTED_BOOK {
                    report(p, "Hold an enchanted book to reclaim XP.");
                    return;
                }
                let levels = stack
                    .get_enchantments_for_crafting()
                    .map_or(0, |list| list.iter().map(|(_, level)| *level as i32).sum());
                if levels > 0 {
                    stack.shrink_one();
                    drop(inv);
                    p.give_experience_points(levels * 5);
                }
            }
            _ => {}
        }
    }
}

/// Compatible effects coexist. Multiple casters renew the strongest multiplier
/// without compounding it or cancelling the other player's durability protection.
#[derive(Default, Clone)]
pub(super) struct Enchantments {
    script: Option<Inscription>,
    recipient: std::sync::Weak<Player>,
    resonance: resonance::Pulse,
    amplified: resonance::Pulse,
    crystal: resonance::Pulse,
    overchannel: u64,
    flood: u64,
}

// The clock belongs to the casting world. A recipient can leave the
// caster's radius or travel through a portal without changing the deadline.
#[derive(Clone)]
struct Inscription {
    world: std::sync::Weak<World>,
    player: std::sync::Weak<Player>,
    start: i64,
    armour: bool,
}

fn script_live(w: &World, start: i64) -> bool {
    w.clock_total_ticks(&steel_registry::vanilla_world_clocks::OVERWORLD)
        .is_some_and(|time| !super::meals::dawn(start, time))
}

pub(super) fn pay_overchannel(p: &Player) -> bool {
    let mut xp = p.experience.lock();
    if xp.level() < 10 {
        return false;
    }
    xp.add_levels(-10);
    true
}

impl Enchantments {
    pub(super) fn recipient(&self) -> Option<Arc<Player>> {
        self.recipient
            .upgrade()
            .or_else(|| self.script.as_ref()?.player.upgrade())
    }

    // Report the same computed levels used by gameplay. This never changes the inventory.
    pub(super) fn preview(&self, p: &Player, now: u64) {
        let (factor, end) = if self.flood > now {
            (3, self.flood)
        } else if self.overchannel > now {
            (2, self.overchannel)
        } else {
            (1, now)
        };
        let script = self
            .script
            .as_ref()
            .map_or(0, |s| if s.armour { 2 } else { 1 });
        if factor == 1 && script == 0 {
            return;
        }
        let (slot, held) = {
            let inv = p.inventory.lock();
            (inv.get_selected_slot(), inv.get_selected_item().clone())
        };
        let detail = if held.is_empty() || held.is(&steel_registry::vanilla_items::ENCHANTED_BOOK) {
            String::new()
        } else {
            super::books::describe(&self.snapshot(&held, now))
        };
        p.send_packet(message(&format!(
            "surge {factor} {} {script} {slot} {}",
            end - now,
            detail.chars().take(100).collect::<String>()
        )));
    }
    pub(super) fn expire_script(&mut self) -> Option<Arc<Player>> {
        let script = self.script.as_ref()?;
        if script.player.strong_count() > 0
            && script
                .world
                .upgrade()
                .is_some_and(|w| script_live(&w, script.start))
        {
            return None;
        }
        self.script.take()?.player.upgrade()
    }

    pub(super) fn refresh(&mut self, id: u8, end: u64) {
        let timer = match id {
            24 => &mut self.overchannel,
            26 => &mut self.flood,
            _ => return,
        };
        *timer = (*timer).max(end);
    }
    pub(super) fn active(&self, now: u64) -> bool {
        self.script.is_some()
            || self.resonance.live(now)
            || self.amplified.live(now)
            || self.crystal.live(now)
            || [self.overchannel, self.flood].iter().any(|end| *end > now)
    }
    fn level(&self, now: u64, level: u32) -> u32 {
        let factor = if self.flood > now {
            3
        } else if self.overchannel > now {
            2
        } else {
            1
        };
        level.saturating_mul(factor).min(255)
    }
}

impl Player {
    fn ancestry_magic(&self) -> Option<(Enchantments, u64)> {
        let server = self.server.upgrade()?;
        let buffs = server
            .heritage
            .as_ref()?
            .powers
            .enchantments
            .lock()
            .get(&self.id())
            .cloned()?;
        let now = server.current_tick();
        buffs.active(now).then_some((buffs, now))
    }
    // Resolve durability on a temporary copy so boosted levels never alter the real item.
    pub(crate) fn ancestry_wear(&self, stack: &mut ItemStack, amount: i32, infinite: bool) -> bool {
        if infinite {
            return false;
        }
        let Some((buffs, now)) = self.ancestry_magic() else {
            return stack.hurt_and_break(amount, false);
        };
        if buffs.flood > now {
            return false;
        }
        if stack.get_enchantment_level(&ench::UNBREAKING.key) == 0 {
            return stack.hurt_and_break(amount, false);
        }
        let mut boosted = buffs.snapshot(stack, now);
        let broke = boosted.hurt_and_break(amount, false);
        if broke {
            stack.shrink_one();
        } else {
            stack.set_damage_value(boosted.get_damage_value());
        }
        broke
    }
    pub(crate) fn arcane_flood(&self) -> bool {
        self.ancestry_magic()
            .is_some_and(|(buffs, now)| buffs.flood > now)
    }
    /// Copy only. No temporary levels ever enter a save or a tradable item stack.
    pub(crate) fn ancestry_enchanted(&self, stack: &ItemStack) -> Option<ItemStack> {
        if stack.is_empty() {
            return None;
        }
        let (buffs, now) = self.ancestry_magic()?;
        Some(buffs.snapshot(stack, now))
    }
}

impl Enchantments {
    fn snapshot(&self, stack: &ItemStack, now: u64) -> ItemStack {
        let buffs = self;
        let mut result = stack.copy_with_count(stack.count());
        if let Some(script) = &buffs.script {
            let pair = if script.armour {
                [&ench::PROTECTION, &ench::FIRE_PROTECTION]
            } else {
                [&ench::SHARPNESS, &ench::SMITE]
            };
            if pair.iter().all(|rune| rune.can_enchant(stack.item())) {
                for rune in pair {
                    result.upgrade_enchantment(rune.key.clone(), rune.max_level);
                }
            }
        }
        if let Some(enchants) = result.get_enchantments().cloned() {
            for (name, level) in enchants.iter() {
                let bonus =
                    u32::from(self.resonance.has(now, name) || self.amplified.has(now, name))
                        + u32::from(self.crystal.has(now, name));
                result
                    .upgrade_enchantment(name.clone(), (buffs.level(now, *level) + bonus).min(255));
            }
        }
        result
    }
}

#[cfg(test)]
#[test]
fn enchanting_overlaps_keep_flood_and_overchannel_independent() {
    let mut buffs = Enchantments::default();
    buffs.refresh(26, 100);
    buffs.refresh(24, 130);
    assert_eq!(buffs.level(90, 5), 15);
    assert_eq!(buffs.level(100, 5), 10);
    assert_eq!(buffs.overchannel, 130);
    assert_eq!(buffs.level(90, 100), 255);
    assert!(!buffs.active(130));
}

#[cfg(test)]
mod tests {
    use super::*;
    use steel_registry::{init_vanilla_registry, vanilla_items};
    #[test]
    fn heart_leaves_buried_ore_and_midas_waits_for_a_tap_and_skips_builds() {
        use crate::{
            behavior::init_behaviors,
            entity::{init_entities, next_entity_id},
            inventory::container::Container,
            player::ResetReason,
            test_support::{TestPlayerBuilder, fresh_test_world, insert_ready_full_chunk},
        };
        use steel_utils::{ChunkPos, types::UpdateFlags};
        init_vanilla_registry();
        init_behaviors();
        init_entities();
        let fixture = fresh_test_world("mining_pulses");
        let w = &fixture.world;
        insert_ready_full_chunk(w, ChunkPos::new(0, 0));
        insert_ready_full_chunk(w, ChunkPos::new(1, 0));
        let p = TestPlayerBuilder::new(Arc::clone(w), "Fortune", next_entity_id()).build();
        assert!(w.add_player(Arc::clone(&p), ResetReason::InitialJoin));
        let _ = p.mark_joined_world();
        let at = BlockPos::new(8, 50, 8);
        p.teleport_to(at.get_center() + DVec3::Z * 2.).unwrap();
        p.inventory
            .lock()
            .set_selected_item(ItemStack::new(&vanilla_items::DIAMOND_PICKAXE));
        let buried = at.east().east();
        for wall in neighbours(buried) {
            w.set_block(
                wall,
                blocks::STONE.default_state(),
                UpdateFlags::UPDATE_NONE,
            );
        }
        let placed = at.west();
        let visible = buried.west();
        let diamond = blocks::DIAMOND_ORE.default_state();
        for pos in [buried, visible, placed] {
            w.set_block(pos, diamond, UpdateFlags::UPDATE_NONE);
        }
        w.builds.mark(placed, diamond);
        let book = PowerBook::default();
        let mut heart = Cast::new(&p, w, Mining, 23, 600);
        heart.end = at.get_center();
        for age in 0..600 {
            heart.age = age;
            heart.shared(&p, w, &book, age);
            if age >= heart.duration {
                break;
            }
        }
        assert_eq!(heart.survey.harvested, 1);
        assert_eq!(w.get_block_state(buried), diamond);
        assert!(w.get_block_state(visible).is_air());
        assert_eq!(w.get_block_state(placed), diamond);
        let count = || {
            let inv = p.inventory.lock();
            assert_eq!(
                inv.get_selected_item()
                    .get_enchantment_level(&ench::FORTUNE.key),
                0
            );
            (0..36)
                .map(|i| inv.get_item(i))
                .filter(|s| s.is(&vanilla_items::DIAMOND))
                .map(ItemStack::count)
                .sum::<i32>()
        };
        let before = count();
        assert!((1..=4).contains(&before));
        let outside = at.offset(8, 0, 0);
        w.set_block(outside, diamond, UpdateFlags::UPDATE_NONE);
        let mut midas = Cast::new(&p, w, Mining, 25, 1200);
        midas.shared(&p, w, &book, 0);
        assert_eq!(w.get_block_state(buried), diamond);
        book.running.lock().push(midas);
        book.tap_stone(&p, w, buried);
        let mut midas = book.running.lock().pop().unwrap();
        for age in 1..300 {
            midas.age = age;
            midas.shared(&p, w, &book, age);
        }
        assert_eq!(count(), before + 3);
        assert_eq!(midas.duration, 1200);
        assert!(midas.survey.tap.is_none());
        assert_eq!(w.get_block_state(outside), diamond);
        assert_eq!(w.get_block_state(placed), diamond);
        w.set_block(at, diamond, UpdateFlags::UPDATE_NONE);
        midas.tap_midas(&p, w, at);
        midas.midas(&p, w);
        assert_eq!(count(), before + 6);
    }

    #[test]
    fn script_and_flood_synchronise_recipients_but_have_independent_end_times() {
        use crate::{
            behavior::init_behaviors,
            entity::{init_entities, next_entity_id},
            player::ResetReason,
            test_support::{TestPlayerBuilder, fresh_test_world, insert_ready_full_chunk},
        };
        init_vanilla_registry();
        init_behaviors();
        init_entities();
        let fixture = fresh_test_world("flood_dawn");
        let w = &fixture.world;
        for x in 0..3 {
            insert_ready_full_chunk(w, steel_utils::ChunkPos::new(x, 0));
        }
        let add = |name, x| {
            let p = TestPlayerBuilder::new(Arc::clone(w), name, next_entity_id()).build();
            assert!(w.add_player(Arc::clone(&p), ResetReason::InitialJoin));
            let _ = p.mark_joined_world();
            p.teleport_to(DVec3::new(x, 65., 7.)).unwrap();
            p
        };
        let p = add("Caster", 5.);
        let guest = add("Guest", 29.);
        let outside = add("Outside", 30.);
        let book = PowerBook::default();
        let clock = &steel_registry::vanilla_world_clocks::OVERWORLD;
        w.set_clock_total_ticks(clock, 17000).unwrap();
        let mut script = Cast::new(&p, w, Enchanting, 25, 90 * SECOND);
        let mut flood = Cast::new(&p, w, Enchanting, 26, 90 * SECOND);
        script.shared(&p, w, &book, 0);
        flood.shared(&p, w, &book, 0);
        let blade = ItemStack::new(&vanilla_items::DIAMOND_SWORD);
        assert!(!book.enchantments.lock().contains_key(&outside.id()));
        guest.teleport_to(DVec3::new(38., 65., 7.)).unwrap();
        let snapshot = |now| book.enchantments.lock()[&guest.id()].snapshot(&blade, now);
        assert_eq!(snapshot(1).get_enchantment_level(&ench::SMITE.key), 15);
        w.set_clock_total_ticks(clock, 0).unwrap();
        script.age = SECOND;
        script.shared(&p, w, &book, SECOND);
        assert_eq!(script.duration, script.age);
        book.tick(SECOND);
        assert_eq!(snapshot(SECOND).get_enchantment_level(&ench::SMITE.key), 0);
        assert_eq!(book.enchantments.lock()[&guest.id()].level(1799, 3), 9);
        book.tick(1800);
        assert!(book.enchantments.lock().is_empty());
    }
    #[test]
    fn overchannel_charges_exact_levels_and_combines_with_script_and_flood() {
        use crate::{
            behavior::init_behaviors,
            entity::{init_entities, next_entity_id},
            test_support::{TestPlayerBuilder, fresh_test_world},
        };
        init_vanilla_registry();
        init_behaviors();
        init_entities();
        let fixture = fresh_test_world("overchannel");
        let p =
            TestPlayerBuilder::new(Arc::clone(&fixture.world), "Runes", next_entity_id()).build();
        p.experience.lock().set_levels(9);
        assert!(!pay_overchannel(&p));
        assert_eq!(p.experience.lock().level(), 9);
        p.experience.lock().set_levels(17);
        assert!(pay_overchannel(&p));
        assert_eq!(p.experience.lock().level(), 7);
        let mut buffs = Enchantments {
            script: Some(Inscription {
                world: Arc::downgrade(&fixture.world),
                player: Arc::downgrade(&p),
                start: 0,
                armour: false,
            }),
            ..Default::default()
        };
        let mut blade = ItemStack::new(&vanilla_items::DIAMOND_SWORD);
        blade.upgrade_enchantment(ench::UNBREAKING.key.clone(), 3);
        buffs.refresh(24, 900);
        buffs.refresh(26, 300);
        for (now, mult) in [(299, 3), (300, 2), (899, 2), (900, 1)] {
            let boosted = buffs.snapshot(&blade, now);
            assert_eq!(
                boosted.get_enchantment_level(&ench::UNBREAKING.key),
                3 * mult
            );
            assert_eq!(
                boosted.get_enchantment_level(&ench::SHARPNESS.key),
                5 * mult
            );
            assert_eq!(boosted.get_enchantment_level(&ench::SMITE.key), 5 * mult);
        }
        assert_eq!(blade.get_enchantment_level(&ench::UNBREAKING.key), 3);
        assert_eq!(blade.get_enchantment_level(&ench::SMITE.key), 0);
    }
    #[test]
    fn worldscript_applies_one_pair_without_writing_to_the_original() {
        init_vanilla_registry();
        let sword = ItemStack::new(&vanilla_items::DIAMOND_SWORD);
        let chest = ItemStack::new(&vanilla_items::DIAMOND_CHESTPLATE);
        for armour in [true, false] {
            let mut buffs = Enchantments {
                script: Some(Inscription {
                    world: std::sync::Weak::new(),
                    player: std::sync::Weak::new(),
                    start: 0,
                    armour,
                }),
                ..Default::default()
            };
            let blade = buffs.snapshot(&sword, 1);
            let plate = buffs.snapshot(&chest, 1);
            for enchant in [&ench::SHARPNESS, &ench::SMITE] {
                assert_eq!(
                    blade.get_enchantment_level(&enchant.key),
                    if armour { 0 } else { 5 }
                );
                assert_eq!(sword.get_enchantment_level(&enchant.key), 0);
            }
            for enchant in [&ench::PROTECTION, &ench::FIRE_PROTECTION] {
                assert_eq!(
                    plate.get_enchantment_level(&enchant.key),
                    if armour { 4 } else { 0 }
                );
                assert_eq!(chest.get_enchantment_level(&enchant.key), 0);
            }
            buffs.expire_script();
            assert!(!buffs.active(1));
        }
    }

    #[test]
    fn midas_does_not_multiply_silk_or_reusable_ore() {
        init_vanilla_registry();
        let gem = ItemStack::new(&vanilla_items::DIAMOND);
        let ore = ItemStack::new(&vanilla_items::DIAMOND_ORE);
        assert_eq!(copies(true, false, &gem), 3);
        assert_eq!(copies(false, false, &gem), 1);
        assert_eq!(copies(true, true, &gem), 1);
        assert_eq!(copies(true, true, &ore), 1);
        assert_eq!(copies(true, false, &ore), 1);
    }
    #[test]
    fn soundcheck_bends_around_an_open_corner_but_not_through_walls() {
        use crate::{
            behavior::init_behaviors,
            entity::{init_entities, next_entity_id},
            test_support::{TestPlayerBuilder, fresh_test_world, insert_ready_full_chunk},
        };
        use steel_utils::{ChunkPos, types::UpdateFlags};
        init_vanilla_registry();
        init_behaviors();
        init_entities();
        let fixture = fresh_test_world("bard_cave");
        let w = &fixture.world;
        insert_ready_full_chunk(w, ChunkPos::new(0, 0));
        let at = BlockPos::new(8, 64, 8);
        let tunnel = [at, at.east(), at.east().south()];
        for cell in tunnel {
            for n in neighbours(cell) {
                if !tunnel.contains(&n) {
                    w.set_block(n, blocks::STONE.default_state(), UpdateFlags::UPDATE_NONE);
                }
            }
        }
        let p = TestPlayerBuilder::new(Arc::clone(w), "Singer", next_entity_id()).build();
        let mut c = Cast::new(&p, w, Bard, 9, 100);
        c.origin = at.get_center();
        for age in 0..3 {
            c.age = age;
            c.soundcheck(&p, w);
        }
        assert_eq!(c.survey.visited.len(), 3);
        assert!(c.survey.visited.contains(&at.east().south()));
        assert!(!c.survey.visited.contains(&at.west().west()));
        assert_eq!(c.survey.found, 3);
        assert!(c.survey.queue.is_empty());
    }
}
