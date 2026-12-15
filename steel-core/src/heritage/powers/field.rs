//! Aimed world interactions and movement skills shared across the talent trees.
use super::shared::report;
use super::{
    Arc, Bard, Cast, ClipBlockShape, ClipFluid, DVec3, Druid, Entity, LivingEntity, Mage, Mining,
    Player, PowerBook, Survival, Tree, World, WorldAabb, allies, effect, hit, nearby, push,
    techniques,
};
use crate::entity::entities::ItemEntity;
use steel_registry::{
    blocks::{block_state_ext::BlockStateExt, properties::BlockStateProperties as Props},
    item_stack::ItemStack,
    sound_events as sounds,
    vanilla_block_tags::BlockTag,
    vanilla_blocks as b, vanilla_items as items,
};
use steel_utils::{BlockPos, Downcast, types::UpdateFlags};

pub(super) const fn seconds(tree: Tree, id: u8) -> Option<u64> {
    Some(match (tree, id) {
        (Mage, 1 | 5 | 8)
        | (Survival, 1 | 3 | 5 | 9 | 10 | 19)
        | (Druid, 1 | 7)
        | (Bard, 3)
        | (Mining, 4 | 12) => 1,
        (Mage, 7 | 9 | 12 | 28)
        | (Druid, 0 | 4 | 29)
        | (Survival, 14 | 17)
        | (Mining, 21 | 22 | 29) => 15,
        (Druid, 9 | 11 | 16) => 10,
        _ => return None,
    })
}
fn allowed(p: &Player, w: &Arc<World>, pos: BlockPos) -> bool {
    w.is_loaded(pos)
        && p.get_abilities().may_build
        && p.may_interact(w, pos)
        && !p.block_action_restricted(w, pos)
}
pub(super) fn give(p: &Player, w: &Arc<World>, item: ItemStack) {
    let rest = p.inventory.lock().add_or_return(item);
    if !rest.is_empty() {
        w.pop_resource(p.block_position(), rest);
    }
}
fn surface(w: &Arc<World>, p: &Player, at: BlockPos, path: &mut Vec<DVec3>) {
    for dx in -1..=1 {
        for dz in -1..=1 {
            let pos = at.offset(dx, -1, dz);
            if w.get_block_state(pos) == b::WATER.default_state()
                && w.get_block_state(pos.above()).is_air()
                && allowed(p, w, pos)
            {
                if w.set_block(pos, b::FROSTED_ICE.default_state(), UpdateFlags::UPDATE_ALL) {
                    w.schedule_block_tick_default(pos, &b::FROSTED_ICE, 60);
                    path.push(pos.get_center());
                }
            }
        }
    }
}
fn gather_pets(p: &Player, w: &Arc<World>, mount: bool) {
    let at = p.position();
    let mut count = 0;
    for e in w.get_entities_in_aabb_matching(&WorldAabb::of_size(at, 96., 48., 96.), |e| {
        e.as_ownable_entity().is_some()
    }) {
        if (mount && e.as_abstract_horse().is_none())
            || e.is_vehicle()
            || e.is_passenger()
            || !e
                .as_ownable_entity()
                .and_then(|pet| pet.owner())
                .is_some_and(|o| o.id() == p.id())
        {
            continue;
        }
        let phase = f64::from(count) * 2.4;
        let dest = at + DVec3::new(phase.cos(), 0., phase.sin()) * 2.;
        if e.is_free(dest - e.position()) && e.try_set_position(dest).is_ok() {
            count += 1;
        }
        if count >= 8 {
            break;
        }
    }
    if count == 0 {
        report(p, "No eligible pets within range.");
    }
}
impl Cast {
    pub(super) fn field(&mut self, p: &Arc<Player>, w: &Arc<World>, book: &PowerBook) {
        if self.class == Druid && matches!(self.id, 11 | 16) {
            self.fetch(p, w);
            return;
        }
        let here = self.anchor.unwrap_or_else(|| p.position());
        let skill = (self.class, self.id);
        let start = self.age == 0;
        let at = BlockPos::from(here);
        if start {
            let target = w.clip(
                self.origin,
                self.origin + self.aim * 32.,
                ClipBlockShape::Outline,
                ClipFluid::None,
            );
            let pos = self
                .anchor
                .map_or(target.block_pos, |at| BlockPos::from(at + self.aim * 0.1));
            let state = w.get_block_state(pos);
            let block = state.get_block();
            match skill {
                (Survival, 1) | (Mage, 1) => {
                    if block.has_tag(&BlockTag::CAMPFIRES)
                        && !state.get_value(&Props::WATERLOGGED)
                        && allowed(p, w, pos)
                    {
                        w.set_block(
                            pos,
                            state.set_value(&Props::LIT, true),
                            UpdateFlags::UPDATE_ALL,
                        );
                        w.play_block_sound(&sounds::ITEM_FLINTANDSTEEL_USE, pos, 1., 1., None);
                    } else {
                        report(p, "Aim at a dry campfire within 32 blocks.");
                    }
                }
                (Mage, 8) => {
                    let mut extinguished = p.is_on_fire();
                    p.clear_fire();
                    for tile in [pos, pos.above(), at] {
                        let kind = w.get_block_state(tile).get_block();
                        if (kind == &b::FIRE || kind == &b::SOUL_FIRE)
                            && allowed(p, w, tile)
                            && w.set_block(tile, b::AIR.default_state(), UpdateFlags::UPDATE_ALL)
                        {
                            extinguished = true;
                        }
                    }
                    if let Some(enemy) = nearby(w, here, 6.).into_iter().find(|e| e.is_on_fire()) {
                        enemy.clear_fire();
                        extinguished = true;
                    }
                    if extinguished {
                        effect(p.as_ref(), effect::INVISIBILITY, 60, 0);
                        super::embers::trace(w, 16, here, here + DVec3::Y, 1.);
                    } else {
                        report(p, "Mist · aim at fire or stand beside a burning enemy");
                    }
                }
                (Mage, 9) => {
                    if lantern(w, pos) {
                        self.end = pos.get_center();
                        self.path.push(self.end);
                        report(p, "Flashpoint · bolt launched");
                    } else {
                        report(p, "Flashpoint · shoot a lantern within 15 seconds");
                    }
                }
                (Mage, 5) => {
                    for e in w
                        .get_entities_in_aabb_matching(
                            &WorldAabb::of_size(here, 24., 24., 24.),
                            |e| e.downcast_ref::<ItemEntity>().is_some(),
                        )
                        .into_iter()
                        .take(32)
                    {
                        let Some(drop) = e.as_ref().downcast_ref::<ItemEntity>() else {
                            continue;
                        };
                        if drop.get_owner().is_some_and(|id| id != p.uuid()) {
                            continue;
                        }
                        let stack = drop.get_item();
                        for (raw, ingot) in [
                            (&items::RAW_IRON, &items::IRON_INGOT),
                            (&items::RAW_GOLD, &items::GOLD_INGOT),
                            (&items::RAW_COPPER, &items::COPPER_INGOT),
                        ] {
                            if stack.is(raw) {
                                drop.set_item(ItemStack::with_count(ingot, stack.count()));
                                break;
                            }
                        }
                    }
                }
                (Bard, 3) => gather_pets(p, w, true),
                (Survival, 19) => book.recall_train(p, w),
                (Druid, 1) => {
                    let mature = if block == &b::BEETROOTS {
                        state.get_value(&Props::AGE_3) == 3
                    } else if block == &b::WHEAT || block == &b::CARROTS || block == &b::POTATOES {
                        state.get_value(&Props::AGE_7) == 7
                    } else {
                        false
                    };
                    if !mature || !allowed(p, w, pos) {
                        report(p, "Aim at mature wheat, carrots, potatoes or beetroot.");
                        return;
                    }
                    let seed = if block == &b::WHEAT {
                        &items::WHEAT_SEEDS
                    } else if block == &b::CARROTS {
                        &items::CARROT
                    } else if block == &b::POTATOES {
                        &items::POTATO
                    } else {
                        &items::BEETROOT_SEEDS
                    };
                    let mut planted = false;
                    p.block_breaking
                        .lock()
                        .break_with_loot(p, w, pos, |mut stack| {
                            if !planted
                                && stack.is(seed)
                                && w.get_block_state(pos).is_air()
                                && w.set_block(pos, block.default_state(), UpdateFlags::UPDATE_ALL)
                            {
                                stack.shrink_one();
                                planted = true;
                            }
                            if !stack.is_empty() {
                                give(p, w, stack);
                            }
                        });
                    if p.get_abilities().instabuild && w.get_block_state(pos).is_air() {
                        w.set_block(pos, block.default_state(), UpdateFlags::UPDATE_ALL);
                    }
                }
                (Druid, 7) => {
                    if !block.has_tag(&BlockTag::LEAVES) {
                        report(p, "Aim at a leaf canopy.");
                        return;
                    }
                    for step in 1..=12 {
                        let point = pos.get_center() + self.aim * f64::from(step);
                        let next = BlockPos::containing(point.x, point.y, point.z);
                        if !w
                            .get_block_state(next)
                            .get_block()
                            .has_tag(&BlockTag::LEAVES)
                        {
                            techniques::blink(p, point + self.aim * 0.5);
                            break;
                        }
                    }
                }
                (Survival, 3) | (Mining, 4) => {
                    if allowed(p, w, pos)
                        && ((self.class == Survival
                            && (block == &b::SHORT_GRASS || block == &b::TALL_GRASS))
                            || (self.class == Mining && block == &b::GRAVEL))
                        && w.set_block(pos, b::AIR.default_state(), UpdateFlags::UPDATE_ALL)
                    {
                        give(
                            p,
                            w,
                            ItemStack::new(if self.class == Survival {
                                &items::CARROT
                            } else {
                                &items::IRON_NUGGET
                            }),
                        );
                    } else {
                        report(
                            p,
                            if self.class == Mining {
                                "Aim at gravel."
                            } else {
                                "Aim at grass."
                            },
                        );
                    }
                }
                (Survival, 5 | 9 | 10) => self.meal(p, w, book, pos),
                (Mining, 12) => {
                    if let Some(cart) = p
                        .vehicle()
                        .filter(|v| v.entity_type() == &steel_registry::vanilla_entities::MINECART)
                    {
                        push(cart.as_ref(), DVec3::Y * 1.8);
                    }
                }
                (Druid, 9) => {
                    if !allowed(p, w, pos) || !block.has_tag(&BlockTag::SAPLINGS) {
                        report(p, "Graft · aim at a planted sapling");
                        self.duration = 0;
                        return;
                    }
                    self.end = pos.get_center();
                    report(
                        p,
                        "Graft · crouch beside the sapling when both fruits ripen",
                    );
                }
                _ => {}
            }
        }
        match skill {
            (Druid, 9) => {
                let sapling = BlockPos::from(self.end);
                if !allowed(p, w, sapling)
                    || !w
                        .get_block_state(sapling)
                        .get_block()
                        .has_tag(&BlockTag::SAPLINGS)
                {
                    self.duration = self.age;
                    return;
                }
                if self.age.is_multiple_of(10) && self.age <= 60 {
                    self.landmark = Default::default();
                    let size = 0.08 + self.age as f32 * 0.005;
                    for side in [-1., 1.] {
                        self.landmark.part(
                            w,
                            self.end + DVec3::new(side * 0.28 - 0.07, 0.21, -0.07),
                            &b::OAK_LEAVES,
                            Vec3::new(0.14, 0.42, 0.14),
                        );
                        let fruit = self.end + DVec3::new(side * 0.38, 0.27, 0.)
                            - DVec3::splat(f64::from(size) * 0.5);
                        if side < 0. {
                            self.landmark
                                .part(w, fruit, &b::RED_CONCRETE, Vec3::splat(size));
                        } else {
                            for offset in [DVec3::ZERO, DVec3::X, -DVec3::Y] {
                                self.landmark.part(
                                    w,
                                    fruit + offset * f64::from(size) * 0.53,
                                    &b::MAGENTA_WOOL,
                                    Vec3::splat(size * 0.54),
                                );
                            }
                        }
                    }
                    if self.age == 60 {
                        w.play_block_sound(
                            &sounds::BLOCK_SWEET_BERRY_BUSH_PICK_BERRIES,
                            sapling,
                            0.8,
                            1.5,
                            None,
                        );
                        report(p, "Graft · ripe · crouch to harvest");
                    }
                }
                if self.age >= 60 && p.is_crouching() && here.distance_squared(self.end) < 9. {
                    give(p, w, ItemStack::new(&items::APPLE));
                    give(p, w, ItemStack::new(&items::SWEET_BERRIES));
                    report(p, "Graft · harvested apple and sweet berries");
                    self.duration = self.age;
                }
            }
            (Mage, 9) if !self.path.is_empty() => {
                let delta = self.end - self.origin;
                let distance = delta.length();
                let dir = delta.normalize_or_zero();
                let step = self.age as f64 * 2.;
                let from = self.origin + dir * step.min(distance);
                let to = self.origin + dir * (step + 2.).min(distance);
                super::embers::trace(w, 4, from, to, 0.5);
                if step + 2. >= distance {
                    self.path.clear();
                    let pos = BlockPos::from(self.end);
                    if lantern(w, pos) {
                        flash(p, w, pos);
                    }
                    self.duration = self.age;
                }
            }
            (Mage, 7 | 12) if self.age.is_multiple_of(3) => {
                if start {
                    report(
                        p,
                        if self.id == 12 {
                            "Shatterstep · break a tile of your ice bridge to launch"
                        } else {
                            "Ice Bridge · sprint along the water's edge"
                        },
                    );
                }
                if p.is_sprinting() || self.id == 12 {
                    surface(w, p, at, &mut self.path);
                    let dir = p.look_angle().with_y(0.).normalize_or_zero();
                    surface(w, p, BlockPos::from(here + dir * 2.), &mut self.path);
                }
            }
            (Mage, 28) if self.age.is_multiple_of(3) => {
                if start {
                    if let Some(e) = nearby(w, here, 16.)
                        .into_iter()
                        .filter(|e| e.as_living_entity().is_some() && e.can_freeze())
                        .min_by_key(|e| !e.is_fully_frozen())
                    {
                        self.seen.push(e.id());
                        report(p, "Glacier · slide over the trail to recover a spell");
                    } else {
                        report(p, "Glacier · no hostile mob within 16 blocks");
                        self.duration = 0;
                        return;
                    }
                }
                if let Some(e) = self
                    .seen
                    .first()
                    .and_then(|id| w.get_entity_by_id(*id))
                    .filter(|e| e.is_alive() && e.position().distance_squared(here) < 1024.)
                {
                    let trail = e.position();
                    if e.can_freeze() {
                        e.set_ticks_frozen(e.ticks_frozen().max(e.ticks_required_to_freeze() + 6));
                    }
                    if let Some(l) = e.as_living_entity() {
                        effect(l, effect::SLOWNESS, 30, 0);
                    }
                    if self.path.len() < 64
                        && self
                            .path
                            .last()
                            .is_none_or(|last| last.distance_squared(trail) > 0.64)
                    {
                        self.landmark.part(
                            w,
                            trail - DVec3::new(0.8, 0.025, 0.8),
                            &b::BLUE_ICE,
                            Vec3::new(1.6, 0.08, 1.6),
                        );
                        self.path.push(trail);
                    }
                }
                // Client-controlled walking is sent as position updates.
                // Server velocity alone misses those steps.
                let feet = p.position();
                let previous = self.frost.skater.replace(feet).unwrap_or(feet);
                let stride = (feet - previous).with_y(0.);
                if self.path.iter().any(|v| v.distance_squared(feet) < 2.)
                    && (0.01..4.).contains(&stride.length_squared())
                    && !p.is_crouching()
                {
                    let speed = (stride.length() / 3. + 0.08).clamp(0.3, 0.65);
                    push(
                        p.as_ref(),
                        (stride.normalize_or_zero() * speed).with_y(p.velocity().y),
                    );
                    if self.seen.len() == 1
                        && let Some(spell) = book.last_magic.lock().get(&p.uuid()).copied()
                        && let Some(timers) = book.timers.lock().get_mut(&p.uuid())
                        && timers.ready.remove(&spell).is_some()
                    {
                        p.send_packet(super::message(&format!("cool {spell} 0")));
                        self.seen.push(i32::from(spell));
                        report(p, "Glacier · last spell ready");
                    }
                }
            }
            (Survival, 14 | 17) if self.age.is_multiple_of(3) => {
                if !p.on_ground() && self.path.len() < 64 {
                    self.landmark.part(
                        w,
                        here - DVec3::new(0.75, 0.4, 0.75),
                        &b::OAK_LEAVES,
                        Vec3::new(1.5, 0.4, 1.5),
                    );
                    self.path.push(here);
                }
                for a in allies(w, here, 24.) {
                    if !a.is_crouching()
                        && self
                            .path
                            .iter()
                            .any(|v| v.distance_squared(a.position()) < 1.6)
                    {
                        if self.id == 17 && a.id() != p.id() {
                            effect(a.as_ref(), effect::SPEED, 60, 2);
                            if !self.seen.contains(&a.id()) {
                                self.seen.push(a.id());
                                super::campcraft::cue(w, "wind", a.position(), a.position(), 32.);
                                report(&a, "Tailwind · Speed III");
                            }
                        }
                        let velocity = a.velocity();
                        push(a.as_ref(), DVec3::new(velocity.x, 0.1, velocity.z));
                        a.reset_fall_distance();
                    }
                }
            }
            (Mining, 21 | 22) if self.age.is_multiple_of(4) => {
                if let Some(cart) = p
                    .vehicle()
                    .filter(|v| v.entity_type() == &steel_registry::vanilla_entities::MINECART)
                {
                    let motion = cart.velocity();
                    if self.id == 21 {
                        push(
                            cart.as_ref(),
                            DVec3::new(motion.x * 1.25, motion.y, motion.z * 1.25)
                                .clamp_length_max(0.6),
                        );
                    } else {
                        effect(p.as_ref(), effect::RESISTANCE, 10, 4);
                    }
                }
            }
            (Mining, 29) if self.age.is_multiple_of(5) => {
                for a in allies(w, self.origin, 24.) {
                    if (a.position() - self.origin).xz().length() < 3.
                        && a.position().y < self.origin.y
                    {
                        effect(a.as_ref(), effect::SLOW_FALLING, 40, 0);
                    }
                }
            }
            _ => {}
        }
    }
}
use glam::{Vec3, Vec3Swizzles};

impl PowerBook {
    pub(crate) fn shatterstep(&self, p: &Player, w: &Arc<World>, pos: BlockPos) {
        let mut casts = self.running.lock();
        let Some(c) = casts.iter_mut().find(|c| {
            c.class == Mage
                && c.id == 12
                && c.age < c.duration
                && c.owner.upgrade().is_some_and(|o| o.id() == p.id())
                && c.level
                    .upgrade()
                    .is_some_and(|world| Arc::ptr_eq(w, &world))
                && c.path.contains(&pos.get_center())
        }) else {
            return;
        };
        c.duration = c.age + 1;
        drop(casts);
        push(
            p,
            p.look_angle().with_y(0.).normalize_or_zero() * 2. + DVec3::Y * 0.45,
        );
        w.play_block_sound(&sounds::BLOCK_GLASS_BREAK, pos, 1., 1.5, None);
        report(p, "Shatterstep · launched");
    }
}

fn lantern(w: &World, pos: BlockPos) -> bool {
    if !w.is_loaded(pos) {
        return false;
    }
    let block = w.get_block_state(pos).get_block();
    block == &b::LANTERN || block == &b::SOUL_LANTERN
}

fn flash(p: &Arc<Player>, w: &Arc<World>, pos: BlockPos) {
    let center = pos.get_center();
    for e in nearby(w, center, 9.) {
        if e.as_living_entity().is_none() {
            continue;
        }
        hit(p, w, e.as_ref(), 10.);
        push(
            e.as_ref(),
            (e.position() - center).normalize_or_zero() * 1.8 + DVec3::Y * 0.45,
        );
    }
    super::embers::trace(w, 13, center, center, 9.);
    w.play_block_sound(&sounds::ENTITY_GENERIC_EXPLODE, pos, 1., 1., None);
    report(p, "Flashpoint · lantern ignited");
}

impl PowerBook {
    pub(crate) fn flashpoint(&self, p: &Player, w: &Arc<World>, pos: BlockPos) {
        if !lantern(w, pos) {
            return;
        }
        let owner = self.running.lock().iter_mut().find_map(|c| {
            if (c.class, c.id) != (Mage, 9)
                || !c.path.is_empty()
                || c.age >= c.duration
                || !c
                    .level
                    .upgrade()
                    .is_some_and(|level| Arc::ptr_eq(&level, w))
            {
                return None;
            }
            let actor = c.owner.upgrade().filter(|a| a.id() == p.id())?;
            c.duration = c.age;
            Some(actor)
        });
        if let Some(actor) = owner {
            flash(&actor, w, pos);
        }
    }
}
