//! Bounded edits in loaded, buildable space. Temporary geometry only occupies
//! air and expires by comparing its state before removing it.
use super::super::WorldAabb;
use super::{
    Arc, DVec3, Element, Entity, Player, Rune, SECOND, Spell, SyncMutex, Uuid, Weak, World,
};
use crate::{
    behavior::items::BoneMealItem, entity::entities::ItemEntity, inventory::container::Container,
    player::game_mode::block_breaking::Harvest, world::ConditionalBlockSetResult,
};
use Rune::*;
use steel_registry::{
    REGISTRY,
    blocks::{BlockRef, block_state_ext::BlockStateExt, properties::BlockStateProperties},
    item_stack::ItemStack,
    recipe::{SingleItemRecipeInput, vanilla_recipe_types},
    sound_events as sounds, vanilla_blocks as b, vanilla_items as items,
};
use steel_utils::{BlockPos, BlockStateId, Direction, Downcast, types::UpdateFlags};

const MAX_EDITS: usize = 256;
const MAX_ACTIVE: usize = 1024;
const MAX_RADIUS: f64 = 8.;
const MAX_SPAN: i32 = 48;

enum Placement {
    SelfCast,
    Impact,
    Escort,
}

struct Tile {
    world: Weak<World>,
    owner: Uuid,
    pos: BlockPos,
    state: BlockStateId,
    until: u64,
    cover: Option<Arc<Cover>>,
}
struct Cover {
    elements: Vec<Element>,
    placed_at: u64,
}
#[derive(Default)]
pub(super) struct Terrain(SyncMutex<Vec<Tile>>, SyncMutex<Vec<Crack>>);
struct Crack {
    world: Weak<World>,
    pos: BlockPos,
    state: BlockStateId,
    id: i32,
    damage: f32,
    until: u64,
}
const GLASS_HP: f32 = 9.;
const REPAIR_DELAY: u64 = 10 * SECOND;
const MAX_CRACKS: usize = 2048;

fn cover_edge(spell: &Spell, defense: &[Element]) -> f64 {
    // Ice panels temper fire even though Fire beats Ice in direct duels.
    spell.matchup_edge(defense, |a, b| {
        if a == Element::Fire && b == Element::Ice {
            -a.matchup(b)
        } else {
            a.matchup(b)
        }
    })
}

fn permitted(p: &Player, w: &World, pos: BlockPos) -> bool {
    w.is_in_world_bounds(pos)
        && w.is_loaded(pos)
        && p.get_abilities().may_build
        && p.may_interact(w, pos)
        && !p.block_action_restricted(w, pos)
        && w.world_border_snapshot()
            .is_within_bounds(WorldAabb::of_size(pos.get_center(), 1., 1., 1.))
}
fn set(w: &Arc<World>, pos: BlockPos, old: BlockStateId, state: BlockStateId) -> bool {
    w.set_block_if_unchanged(pos, old, state, UpdateFlags::UPDATE_ALL)
        == ConditionalBlockSetResult::Changed
}
fn glass(e: Element, partner: Element) -> BlockRef {
    use Element::*;
    match e {
        Fire => &b::ORANGE_STAINED_GLASS,
        Water => &b::BLUE_STAINED_GLASS,
        Ice => &b::LIGHT_BLUE_STAINED_GLASS,
        Earth => &b::BROWN_STAINED_GLASS,
        Lightning => &b::YELLOW_STAINED_GLASS,
        // Keep close hues distinct when two crystals would share a dye.
        Air if partner == Light => &b::LIGHT_BLUE_STAINED_GLASS,
        Nature if partner == Venom => &b::GREEN_STAINED_GLASS,
        Dark if partner == Cosmic => &b::BLACK_STAINED_GLASS,
        Air | Light => &b::WHITE_STAINED_GLASS,
        Nature | Venom => &b::LIME_STAINED_GLASS,
        Void => &b::MAGENTA_STAINED_GLASS,
        Cosmic | Dark => &b::PURPLE_STAINED_GLASS,
        Divine => &b::YELLOW_STAINED_GLASS,
    }
}
pub(super) fn smelt(stack: &mut ItemStack) -> bool {
    let input = SingleItemRecipeInput::new(stack.copy_with_count(stack.count()));
    if let Some(recipe) = REGISTRY
        .recipes
        .find_match(&vanilla_recipe_types::SMELTING, &input)
    {
        let mut output = recipe.data().result.create();
        let count = stack.count() * output.count();
        if !output.is_empty() && count <= output.max_stack_size() {
            output.set_count(count);
            *stack = output;
            return true;
        }
    }
    false
}
fn convert(s: &Spell, old: BlockRef) -> Option<BlockRef> {
    use Element::*;
    for &e in &s.elements {
        let block = match e {
            Fire if old == &b::SAND => &b::GLASS,
            Fire if old == &b::COBBLESTONE => &b::STONE,
            Fire if old == &b::ICE => &b::WATER,
            Ice if old == &b::WATER => &b::ICE,
            Water | Earth if old == &b::LAVA => &b::COBBLESTONE,
            Water if old == &b::DIRT => &b::MUD,
            Nature if old == &b::DIRT => &b::GRASS_BLOCK,
            Earth if old == &b::STONE => &b::COBBLESTONE,
            _ => continue,
        };
        return Some(block);
    }
    None
}

impl super::Wands {
    pub(crate) fn release_tile(&self, w: &Arc<World>, pos: BlockPos, state: BlockStateId) -> bool {
        let mut tiles = self.effects.terrain.0.lock();
        let Some(i) = tiles
            .iter()
            .position(|t| t.pos == pos && t.state == state && t.world.ptr_eq(&Arc::downgrade(w)))
        else {
            return false;
        };
        tiles.swap_remove(i);
        true
    }
    pub(crate) fn clear_tiles(&self) {
        self.effects.terrain.expire(u64::MAX);
    }
}
const COVER_TICKS: u64 = 12 * SECOND;
impl Terrain {
    pub(super) fn strike(
        &self,
        caster: &Player,
        world: &Arc<World>,
        (center, impact): (BlockPos, DVec3),
        spell: &Spell,
        strength: f32,
        now: u64,
    ) {
        use rustc_hash::FxHashSet;
        use steel_registry::{TaggedRegistryExt, vanilla_block_tags::BlockTag};
        let damage = spell.damage() * strength;
        if spell.has(Mercy) || damage <= 0. {
            return;
        }
        let glass = |pos| {
            if !world.is_loaded(pos) {
                return None;
            }
            let state = world.get_block_state(pos);
            let block = state.get_block();
            ([BlockTag::C_GLASS_BLOCKS, BlockTag::C_GLASS_PANES]
                .iter()
                .any(|tag| REGISTRY.blocks.is_in_tag(block, tag))
                && permitted(caster, world, pos))
            .then_some(state)
        };
        let Some(state) = glass(center) else {
            return;
        };
        // Traverse the connected surface before breaking any of it. Edge
        // neighbors let the wave follow a stair-stepped dome without jumping
        // a gap into a separate window. Each panel is charged just once.
        let radius = spell.radius().min(MAX_RADIUS);
        let mut seen = FxHashSet::default();
        seen.insert(center);
        let mut panels = vec![(center, state, 1.)];
        let mut cursor = 0;
        'spread: while cursor < panels.len() {
            let origin = panels[cursor].0;
            cursor += 1;
            for x in -1i32..=1 {
                for y in -1i32..=1 {
                    for z in -1i32..=1 {
                        if x.abs() + y.abs() + z.abs() > 2 {
                            continue;
                        }
                        let pos = origin.offset(x, y, z);
                        if !seen.insert(pos) {
                            continue;
                        }
                        let distance = impact.distance(pos.get_center());
                        if distance < radius
                            && let Some(state) = glass(pos)
                        {
                            panels.push((pos, state, 1. - distance / radius));
                            if panels.len() == MAX_EDITS {
                                break 'spread;
                            }
                        }
                    }
                }
            }
        }
        for (pos, state, weight) in panels {
            self.damage_glass(world, (pos, state), spell, damage, weight, now);
        }
    }

    fn damage_glass(
        &self,
        world: &Arc<World>,
        (pos, state): (BlockPos, BlockStateId),
        spell: &Spell,
        base: f32,
        weight: f64,
        now: u64,
    ) {
        let key = Arc::downgrade(world);
        let mut edge = 0.;
        if let Some(tile) = self
            .0
            .lock()
            .iter_mut()
            .find(|t| t.pos == pos && t.state == state && t.world.ptr_eq(&key))
            && let Some(cover) = &tile.cover
            && tile.until > now
        {
            edge = cover_edge(spell, &cover.elements);
            let change = (-edge * weight * COVER_TICKS as f64).round() as i64;
            let max_bonus = super::affinity::MAJOR * spell.affinity_multiplier(&cover.elements);
            let deadline = cover.placed_at + COVER_TICKS + COVER_TICKS * max_bonus as u64 / 100;
            // A later ordinary hit must not erase time already earned by a double.
            tile.until = tile
                .until
                .saturating_add_signed(change)
                .clamp(now, deadline.max(tile.until));
        }
        let damage = base * weight as f32 * (1. + edge as f32);
        if damage <= 0. {
            return;
        }
        let mut cracks = self.1.lock();
        let index = if let Some(i) = cracks
            .iter()
            .position(|c| c.pos == pos && c.world.ptr_eq(&key))
        {
            i
        } else {
            if cracks.len() >= MAX_CRACKS {
                return;
            }
            cracks.push(Crack {
                world: key,
                pos,
                state,
                id: crate::entity::next_entity_id(),
                damage: 0.,
                until: now,
            });
            cracks.len() - 1
        };
        let crack = &mut cracks[index];
        if crack.state != state || crack.until <= now {
            crack.damage = 0.;
            crack.state = state;
        }
        crack.damage += damage;
        crack.until = now + REPAIR_DELAY;
        let id = crack.id;
        let progress = crack.damage / GLASS_HP;
        if progress >= 1. {
            cracks.swap_remove(index);
        }
        drop(cracks);
        if progress < 1. {
            world.broadcast_block_destruction(id, pos, (progress * 10.) as i32);
        } else {
            world.broadcast_block_destruction(id, pos, -1);
            let replacement = crate::fluid::fluid_state_to_block(state.get_fluid_state());
            if set(world, pos, state, replacement) {
                self.0
                    .lock()
                    .retain(|t| t.pos != pos || !t.world.ptr_eq(&Arc::downgrade(world)));
                world.destroy_block_effect(pos, u32::from(state.0), None);
            }
        }
    }

    pub(super) fn clear(&self, owner: Uuid) {
        for tile in self.0.lock().iter_mut().filter(|t| t.owner == owner) {
            tile.until = 0;
        }
        self.expire(0);
    }
    pub(super) fn expire(&self, now: u64) {
        let mut tiles = std::mem::take(&mut *self.0.lock());
        tiles.retain_mut(|t| {
            if now < t.until {
                return true;
            }
            let Some(w) = t.world.upgrade() else {
                return false;
            };
            if !w.is_loaded(t.pos) {
                t.until = now.saturating_add(SECOND);
                return true;
            }
            set(&w, t.pos, t.state, b::AIR.default_state());
            false
        });
        self.0.lock().append(&mut tiles);
        let mut cracks = std::mem::take(&mut *self.1.lock());
        cracks.retain(|c| {
            let Some(world) = c.world.upgrade() else {
                return false;
            };
            if c.until > now && world.is_loaded(c.pos) && world.get_block_state(c.pos) == c.state {
                return true;
            }
            world.broadcast_block_destruction(c.id, c.pos, -1);
            false
        });
        self.1.lock().append(&mut cracks);
    }
    pub(super) fn apply(
        &self,
        p: &Arc<Player>,
        w: &Arc<World>,
        s: &Spell,
        at: DVec3,
        impact: super::ImpactDirection,
        now: u64,
    ) {
        if !p.get_abilities().may_build {
            return;
        }
        let dir = impact.travel;
        let center = match (impact.beam, impact.face) {
            (Some(_), Some(face)) => {
                BlockPos::from(at - face.offset_vec().as_dvec3() * (super::WALL_GAP + 0.001))
            }
            _ => BlockPos::from(at + dir * 0.05),
        };
        if !permitted(p, w, center) {
            return;
        }
        // Area is nearest-first. Keep the central break and one outer crunch for large hits.
        let mut first_break = None;
        let mut last_break = None;
        let mut broken = 0_u32;
        let mut terrain_sound = None;
        let mut smelted = false;
        let mut left = MAX_EDITS;
        let radius = [
            Excavation,
            Irrigation,
            Cultivation,
            Transmutation,
            Absorption,
        ]
        .into_iter()
        .map(|r| s.stat(r))
        .fold(0., f64::max)
        .min(MAX_RADIUS);
        if radius > 0. {
            let extent = radius.ceil() as i32;
            let mut area = Vec::new();
            for x in -extent..=extent {
                for y in -extent..=extent {
                    for z in -extent..=extent {
                        let d = x * x + y * y + z * z;
                        if f64::from(d) <= radius * radius {
                            area.push((d, center.offset(x, y, z)));
                        }
                    }
                }
            }
            area.sort_unstable_by_key(|(d, _)| *d);
            for (d, pos) in area {
                if left == 0 {
                    break;
                }
                if !permitted(p, w, pos) {
                    continue;
                }
                let state = w.get_block_state(pos);
                if state.is_air() || state.has_block_entity() {
                    continue;
                }
                let block = state.get_block();
                let within = |r| s.has(r) && f64::from(d) <= s.stat(r).powi(2);
                let (changed, cue) = if within(Irrigation) && block == &b::FARMLAND {
                    (
                        set(
                            w,
                            pos,
                            state,
                            state.set_value(&BlockStateProperties::MOISTURE, 7u8),
                        ),
                        &sounds::ITEM_BUCKET_EMPTY,
                    )
                } else if within(Cultivation)
                    && [&b::WHEAT, &b::CARROTS, &b::POTATOES, &b::BEETROOTS].contains(&block)
                {
                    (BoneMealItem::grow(w, pos), &sounds::ITEM_BONE_MEAL_USE)
                } else if within(Absorption) && (block == &b::WATER || block == &b::LAVA) {
                    (
                        set(w, pos, state, b::AIR.default_state()),
                        &sounds::ITEM_BUCKET_FILL,
                    )
                } else if within(Transmutation)
                    && let Some(next) = convert(s, block)
                {
                    (
                        set(w, pos, state, next.default_state()),
                        &sounds::BLOCK_AMETHYST_BLOCK_RESONATE,
                    )
                } else if within(Excavation)
                    && impact.beam.is_none_or(|(origin, reach)| {
                        let c = pos.get_center();
                        let half = DVec3::splat(0.5);
                        origin.distance_squared(origin.clamp(c - half, c + half)) <= reach * reach
                    })
                    && (0.0..=5.).contains(&block.config.destroy_time)
                    && (!block.config.requires_correct_tool_for_drops
                        || ItemStack::new(&items::IRON_PICKAXE).is_correct_tool_for_drops(state))
                {
                    let mined = p.block_breaking.lock().break_for_harvest(
                        p,
                        w,
                        pos,
                        Harvest::Wand,
                        |mut stack| {
                            if s.has(Smelting) {
                                smelted |= smelt(&mut stack);
                            }
                            if s.has(Magnet) {
                                stack = p.inventory.lock().add_or_return(stack);
                            }
                            if !stack.is_empty() {
                                w.pop_resource(pos, stack);
                            }
                        },
                    );
                    if mined {
                        left -= 1;
                        if block != &b::FIRE && block != &b::SOUL_FIRE {
                            broken += 1;
                            let sample = (pos, block.config.sound_type);
                            first_break.get_or_insert(sample);
                            last_break = Some(sample);
                        }
                    }
                    continue;
                } else {
                    continue;
                };
                if changed {
                    terrain_sound.get_or_insert(cue);
                    left -= 1;
                }
            }
        }
        if s.has(Smelting) {
            let size = s.stat(Smelting).min(MAX_RADIUS) * 2.;
            for entity in w
                .get_entities_in_aabb_matching(&WorldAabb::of_size(at, size, size, size), |e| {
                    e.downcast_ref::<ItemEntity>().is_some()
                })
                .iter()
                .take(MAX_EDITS)
            {
                if let Some(drop) = entity.downcast_ref::<ItemEntity>()
                    && drop.get_owner().is_none_or(|id| id == p.uuid())
                    && permitted(p, w, entity.block_position())
                {
                    let mut stack = drop.get_item();
                    if smelt(&mut stack) {
                        smelted = true;
                        drop.set_item(stack);
                    }
                }
            }
        }
        if let Some((pos, material)) = first_break {
            let weight = (broken as f32).log2().min(6.) / 6.;
            let volume = (material.volume + 1.) * 0.5;
            w.play_block_sound(
                material.break_sound,
                pos,
                volume * (0.8 + 0.65 * weight),
                material.pitch * (0.8 - 0.22 * weight),
                None,
            );
            if broken >= 5
                && let Some((edge, outer)) = last_break
            {
                w.play_block_sound(
                    outer.break_sound,
                    edge,
                    (outer.volume + 1.) * 0.4 * weight,
                    outer.pitch,
                    None,
                );
            }
        } else if let Some(sound) = terrain_sound {
            w.play_block_sound(sound, center, 0.75, 1.05, None);
        }
        if smelted {
            w.play_block_sound(&sounds::BLOCK_FIRE_EXTINGUISH, center, 0.38, 1.35, None);
        }
        let source = if impact.self_cast {
            Placement::SelfCast
        } else {
            Placement::Impact
        };
        self.construct(p, w, s, (at, dir), now, left, source);
    }

    pub(super) fn deploy(&self, p: &Arc<Player>, w: &Arc<World>, s: &Spell, dir: DVec3, now: u64) {
        if p.get_abilities().may_build {
            self.construct(
                p,
                w,
                s,
                (p.position(), dir),
                now,
                MAX_EDITS,
                Placement::Escort,
            );
        }
    }

    fn construct(
        &self,
        p: &Arc<Player>,
        w: &Arc<World>,
        s: &Spell,
        placement: (DVec3, DVec3),
        now: u64,
        mut left: usize,
        source: Placement,
    ) {
        let escort = matches!(source, Placement::Escort);
        let (at, dir) = placement;
        let facing = if dir.x.abs().max(dir.z.abs()) < 1e-8 {
            p.direction_yaw()
        } else if dir.x.abs() > dir.z.abs() {
            if dir.x > 0. {
                Direction::East
            } else {
                Direction::West
            }
        } else if dir.z > 0. {
            Direction::South
        } else {
            Direction::North
        };
        let (dx, dz) = facing.offset_xz();
        let cover = ((s.has(Wall) || s.has(Dome)) && !s.has(Permanence)).then(|| {
            Arc::new(Cover {
                elements: s.elements.to_vec(),
                placed_at: now,
            })
        });
        // Use local coordinates so holes, terrain and rotation never shift
        // the two-color pattern. Both colors retain the full cover affinity.
        let slot = s.left_target();
        let primary = s.elements[slot];
        let secondary = if s.elements.len() == 2 {
            s.elements[1 - slot]
        } else {
            primary
        };
        let palette = [glass(primary, secondary), glass(secondary, primary)];
        let mut build = |r: Rune, pos: BlockPos, seconds: f64, alternate: bool| {
            if left == 0 || !permitted(p, w, pos) {
                return;
            }
            let current = w.get_block_state(pos);
            if !current.is_air() {
                return;
            }
            let light = r == Illumination;
            if !light
                && !w
                    .get_entities_in_aabb_matching(
                        &WorldAabb::of_size(pos.get_center(), 0.99, 0.99, 0.99),
                        |e| e.as_living_entity().is_some(),
                    )
                    .is_empty()
            {
                return;
            }
            let permanent = !light && s.has(Permanence);
            let state = if light {
                b::LIGHT.default_state()
            } else if r == Staircase {
                b::STONE_STAIRS
                    .default_state()
                    .set_value(&BlockStateProperties::HORIZONTAL_FACING, facing)
            } else {
                palette[usize::from(alternate)].default_state()
            };
            let payment = if permanent && !p.has_infinite_materials() {
                let mut inv = p.inventory.lock();
                let Some(slot) = (0..36).find(|&i| inv.get_item(i).is(&items::GLASS)) else {
                    return;
                };
                Some(inv.remove_item(slot, 1))
            } else {
                None
            };
            if !permanent
                && self.0.lock().iter().filter(|t| t.owner == p.uuid()).count() >= MAX_ACTIVE
            {
                return;
            }
            if set(w, pos, current, state) {
                left -= 1;
                if !permanent {
                    self.0.lock().push(Tile {
                        world: Arc::downgrade(w),
                        owner: p.uuid(),
                        cover: if matches!(r, Wall | Dome) {
                            cover.as_ref().map(Arc::clone)
                        } else {
                            None
                        },
                        pos,
                        state,
                        until: now + (seconds * SECOND as f64) as u64,
                    });
                }
            } else if let Some(stack) = payment {
                let rest = p.inventory.lock().add_or_return(stack);
                if !rest.is_empty() {
                    w.pop_resource(p.block_position(), rest);
                }
            }
        };
        let origin = BlockPos::from(at - dir * 0.05);
        for &r in &s.runes {
            if escort && !matches!(r, Wall | Dome)
                || !escort && s.has(Familiar) && matches!(r, Wall | Dome)
            {
                continue;
            }
            // Anchor at the feet even when the cast effect is half a block higher.
            let origin = match (&source, r) {
                (Placement::SelfCast, Wall) => p.block_position().offset(dx, 0, dz),
                (Placement::SelfCast, Dome) => p.block_position(),
                (Placement::Escort, Wall) => origin.offset(dx * 5, 0, dz * 5),
                _ => origin,
            };
            if r == Illumination {
                build(r, origin, s.stat(r), false);
                continue;
            }
            let size = (s.stat(r).round() as i32).clamp(1, MAX_SPAN);
            let life = if r == Cage {
                s.stat(Cage)
            } else {
                COVER_TICKS as f64 / SECOND as f64
            };
            let mut place = |x: i32, y: i32, z: i32| {
                build(
                    r,
                    origin.offset(x * dz + z * dx, y, z * dz - x * dx),
                    life,
                    (x + y + z) & 1 != 0,
                )
            };
            match r {
                Wall => {
                    for i in 0..size {
                        for y in 0..3 {
                            place(i - size / 2, y, 0);
                        }
                    }
                }
                Bridge => {
                    for i in 0..size {
                        place(0, -1, i);
                    }
                }
                Pillar => {
                    for i in 0..size {
                        place(0, i, 0);
                    }
                }
                Staircase => {
                    // Start at ground level, one block ahead for a self-cast.
                    let start = i32::from(origin == p.block_position());
                    for i in 0..size {
                        place(0, i, i + start);
                    }
                }
                Platform => {
                    for x in 0..size {
                        for z in 0..size {
                            place(x - size / 2, -1, z - size / 2);
                        }
                    }
                }
                Cage => {
                    for x in -1i32..=1 {
                        for z in -1i32..=1 {
                            for y in 0..3 {
                                if x != 0 || z != 0 || y == 2 {
                                    place(x, y, z);
                                }
                            }
                        }
                    }
                }
                Dome => {
                    let radius = size.min(MAX_RADIUS as i32).max(if escort { 5 } else { 1 });
                    for x in -radius..=radius {
                        for z in -radius..=radius {
                            if escort && z <= 0 {
                                continue;
                            }
                            for y in 0..=radius {
                                let d = x * x + y * y + z * z;
                                if d <= (radius * radius) && d > (radius - 1).pow(2) {
                                    place(x, y, z);
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }
}
