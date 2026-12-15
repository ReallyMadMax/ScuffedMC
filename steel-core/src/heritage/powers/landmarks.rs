//! Non-persistent camp scenery. The display entities never replace world blocks.
use super::{
    Arc, Cast, DVec3, Entity, Player, PowerBook, SECOND, SharedEntity, Weak, World, allies,
    cleanse, effect, nearby, push,
};
use crate::entity::{
    RemovalReason,
    entities::{BlockDisplayEntity, Display, DisplayView, Transformation},
    next_entity_id,
};
use glam::Vec3;
use std::{f64::consts::TAU, sync::atomic::Ordering};
use steel_registry::{
    blocks::BlockRef, blocks::block_state_ext::BlockStateExt as _, vanilla_blocks as b,
    vanilla_entities,
};

#[derive(Default)]
pub(super) struct Landmark(Vec<Weak<dyn Entity>>);
impl Drop for Landmark {
    fn drop(&mut self) {
        for entity in self.0.iter().filter_map(Weak::upgrade) {
            if !entity.is_removed() {
                entity.set_removed(RemovalReason::Discarded);
            }
        }
    }
}
impl Landmark {
    pub(super) fn shift(&self, delta: DVec3) {
        for part in self.0.iter().filter_map(Weak::upgrade) {
            if let Err(error) = part.try_set_position(part.position() + delta) {
                log::debug!("Wall display movement cancelled: {error}");
            }
        }
    }

    pub(super) fn trail_dot(&mut self, w: &Arc<World>, at: DVec3, block: BlockRef) {
        let index = self.0.len();
        self.part(w, at - DVec3::splat(0.06), block, Vec3::splat(0.12));
        if let Some(e) = self.0.get(index).and_then(Weak::upgrade) {
            e.set_glowing_tag(true);
        }
    }
    pub(super) fn part(&mut self, w: &Arc<World>, at: DVec3, block: BlockRef, scale: Vec3) {
        self.display_part(w, at, block, scale, None);
    }

    pub(super) fn mounted(
        &mut self,
        w: &Arc<World>,
        at: DVec3,
        block: BlockRef,
        scale: Vec3,
        light: i32,
    ) {
        // Small wall fixtures may have their origin just inside an opaque block.
        self.display_part(
            w,
            at,
            block,
            scale,
            Some(crate::entity::entities::Brightness {
                block: light,
                sky: light,
            }),
        );
    }

    fn display_part(
        &mut self,
        w: &Arc<World>,
        at: DVec3,
        block: BlockRef,
        scale: Vec3,
        light: Option<crate::entity::entities::Brightness>,
    ) {
        let display = BlockDisplayEntity::new(
            &vanilla_entities::BLOCK_DISPLAY,
            next_entity_id(),
            at,
            Arc::downgrade(w),
        );
        display.with_view(|mut view| {
            view.set_block_state(block.default_state());
            view.set_brightness_override(light);
            view.set_transformation(Transformation {
                scale,
                ..Transformation::IDENTITY
            });
        });
        display
            .base()
            .temporary_summon
            .store(true, Ordering::Relaxed);
        display.set_invulnerable(true);
        let entity: SharedEntity = Arc::new(display);
        let weak = Arc::downgrade(&entity);
        if w.try_add_entity(entity).is_ok() {
            self.0.push(weak);
        }
    }
    pub(super) fn shelter(&mut self, w: &Arc<World>, center: DVec3, inn: bool) {
        let r = if inn { 4. } else { 2. };
        let mut add = |x, y, z, block, dx, dy, dz| {
            self.part(
                w,
                center + DVec3::new(x, y, z),
                block,
                Vec3::new(dx, dy, dz),
            )
        };
        for x in [-r, r - 0.5] {
            for z in [-r, r - 0.5] {
                add(x, 0., z, &b::STRIPPED_DARK_OAK_LOG, 0.5, 3., 0.5);
                add(x, 2.3, z, &b::SHROOMLIGHT, 0.52, 0.52, 0.52);
            }
        }
        for i in 0..=r as i32 {
            let width = r + 0.75 - f64::from(i);
            let height = 3. + f64::from(i) * 0.56;
            for x in [-width, width - 1.] {
                add(
                    x,
                    height,
                    -r - 0.6,
                    if i % 2 == 0 {
                        &b::CYAN_WOOL
                    } else {
                        &b::WARPED_PLANKS
                    },
                    1.,
                    0.58,
                    (r * 2. + 1.2) as f32,
                );
            }
        }
        for z in [-r, r - 0.25] {
            add(-r, 2.9, z, &b::DARK_OAK_PLANKS, (r * 2.) as f32, 0.4, 0.25);
            add(-0.5, 2., z, &b::LANTERN, 1., 1., 1.);
        }
        if inn {
            add(r - 1.5, 0., 0., &b::CAMPFIRE, 1., 1., 1.);
        } else {
            add(0.5, 0.66, 0., &b::CAULDRON, 1., 0.75, 1.);
            add(0.4, 1.95, 0.35, &b::DARK_OAK_PLANKS, 1.2, 0.15, 0.3);
            add(0.92, 1.4, 0.42, &b::IRON_BARS, 0.16, 0.55, 0.16);
        }
        add(-r + 0.5, 0., 0., &b::RED_WOOL, 1., 0.45, 2.);
        add(-r + 0.5, 0., 0., &b::WHITE_WOOL, 1., 0.5, 0.45);
        if inn {
            for x in [-r, r - 0.25] {
                add(x, 0., -r, &b::SPRUCE_PLANKS, 0.25, 1.2, 8.);
                add(x, 1.2, -r, &b::LIGHT_BLUE_STAINED_GLASS, 0.25, 1.7, 8.);
            }
            for (x, material) in [
                (-2.25, &b::EMERALD_BLOCK),
                (0., &b::GOLD_BLOCK),
                (2.25, &b::DIAMOND_BLOCK),
            ] {
                for edge in [-1., 0.8] {
                    add(x + edge, 0., 3.25, &b::DARK_OAK_PLANKS, 0.2, 2.45, 0.3);
                }
                add(x - 1., 2.45, 3.25, material, 2., 0.25, 0.3);
                add(x - 0.8, 0.01, 2.7, material, 1.6, 0.05, 1.1);
            }
            add(2.5, 0., -2.5, &b::CRYING_OBSIDIAN, 1., 0.65, 1.);
            add(2.48, 0.65, -2.52, &b::AMETHYST_BLOCK, 1.04, 0.23, 1.04);
            add(2.87, 0.42, -1.48, &b::GOLD_BLOCK, 0.26, 0.3, 0.08);
            add(0., 3.7, -r - 0.65, &b::GOLD_BLOCK, 0.65, 0.65, 0.65);
        }
    }
}
fn inn_door(offset: DVec3) -> Option<usize> {
    [0., -2.25, 2.25]
        .iter()
        .position(|&x| offset.distance_squared(DVec3::new(x, 0., 3.25)) <= 1.)
}

impl Cast {
    pub(super) fn camp(&mut self, p: &Arc<Player>, w: &Arc<World>, book: &PowerBook) {
        let inn = self.id == 25;
        if inn && self.age == 0 {
            self.end = p.position();
            self.landmark.shelter(w, self.end, true);
            self.inn_day = w.clock_total_ticks(&steel_registry::vanilla_world_clocks::OVERWORLD);
            self.room = book.inns.reserve(p, w);
            super::shared::report(p, "Wandering Inn · crouch at the centre to enter");
        }
        if !inn
            && self.anchor.is_none_or(|fire| {
                let pos = steel_utils::BlockPos::from(fire);
                !w.is_loaded(pos)
                    || !w
                        .get_block_state(pos)
                        .get_block()
                        .has_tag(&steel_registry::vanilla_block_tags::BlockTag::CAMPFIRES)
            })
        {
            self.duration = self.age;
            return;
        }
        let pulse = self.age.is_multiple_of(10);
        // Keep short crouches responsive without increasing the rate of healing.
        if !self.age.is_multiple_of(2) {
            return;
        }
        if pulse
            && inn
            && let Some(day) = self.inn_day
        {
            if w.clock_total_ticks(&steel_registry::vanilla_world_clocks::OVERWORLD)
                .is_some_and(|now| super::meals::dawn(day, now))
            {
                self.duration = self.age;
                for guest in allies(w, self.end, 6.) {
                    super::shared::report(&guest, "Sunrise · the Wandering Inn folds away");
                }
                return;
            }
            // The cast cooldown is independent of a paused or accelerated day.
            self.duration = self.duration.max(self.age + SECOND);
        }
        let (w, center) = if inn {
            let Some(room) = self.room.as_mut() else {
                self.duration = self.age;
                return;
            };
            if !room.receive(book, w, self.end, self.age) {
                return;
            }
            (&room.world, room.center)
        } else {
            (w, self.end)
        };
        let radius = if inn { 7. } else { 3. };
        for ally in allies(w, center, radius) {
            if inn && !book.inns.inside(&ally, center) {
                continue;
            }
            if pulse {
                effect(ally.as_ref(), effect::SATURATION, 1, 0);
                ally.heal_from(p, if inn { 4. } else { 1. });
                if inn {
                    cleanse(ally.as_ref());
                    effect(ally.as_ref(), effect::RESISTANCE, 15, 4);
                }
            }
            if !inn {
                if !ally.is_crouching() {
                    self.seen.retain(|&id| id != ally.id());
                } else if !self.seen.contains(&ally.id()) {
                    let offset = ally.position() - center;
                    if offset.distance_squared(DVec3::new(-1., 0., 1.)) < 1.25 {
                        self.seen.push(ally.id());
                        ally.reset_custom_stat(
                            &steel_registry::vanilla_custom_stats::TIME_SINCE_REST,
                        );
                        ally.heal_from(p, 20.);
                        super::shared::report(&ally, "Bedroll · rested and insomnia reset");
                    } else if offset.distance_squared(DVec3::new(1., 0., 0.5)) < 2.25 {
                        self.seen.push(ally.id());
                        if let Some(at) = self.anchor
                            && super::campcraft::lit(w, steel_utils::BlockPos::from(at))
                            && let Some(meal) = super::meals::cook(&ally)
                        {
                            super::field::give(&ally, w, meal);
                            super::campcraft::cue(w, "meal", at, at, 32.);
                            super::shared::report(&ally, "Bedroll · four servings ready");
                        } else {
                            super::shared::report(
                                &ally,
                                "Bedroll · light the fire and hold four raw portions",
                            );
                        }
                    }
                }
            } else {
                let offset = ally.position() - center;
                let door = inn_door(offset);
                // A temporary Camp Host invitation must not displace the third door.
                let registered_camp =
                    |index: usize| book.camps.lock().get(&ally.uuid())?.get(index).cloned();
                if !ally.is_crouching() {
                    if let Some(index) = door
                        && self.age.is_multiple_of(SECOND)
                    {
                        if let Some((world, pos)) = registered_camp(index)
                            && let Some(world) = world.upgrade()
                        {
                            super::shared::report(
                                &ally,
                                &format!(
                                    "Crouch to travel · {} · {:.1} {:.1} {:.1}",
                                    world.key, pos.x, pos.y, pos.z
                                ),
                            );
                        } else {
                            super::shared::report(&ally, "No camp here yet · mark another Waymark");
                        }
                    }
                    self.seen.retain(|id| *id != ally.id());
                    continue;
                }
                if self.seen.contains(&ally.id()) || ally.root_vehicle().is_some() {
                    continue;
                }
                if offset.distance_squared(DVec3::new(0., 0., -3.)) < 1.44 {
                    self.seen.push(ally.id());
                    book.inns.leave(&ally);
                } else if let Some(index) = door {
                    self.seen.push(ally.id());
                    if let Some(point) = registered_camp(index) {
                        if super::travel::travel(&ally, &point, false) {
                            book.inns.depart(&ally);
                        }
                    } else {
                        super::shared::report(&ally, "Mark a camp with Waymark first.");
                    }
                } else if offset.distance_squared(DVec3::new(3., 0., -2.)) < 3.24 {
                    self.seen.push(ally.id());
                    let inventory = Arc::clone(&ally.inventory);
                    let container = Arc::clone(&ally.ender_chest_inventory);
                    ally.open_menu(
                        text_components::TextComponent::plain("Wandering Inn · Ender Chest"),
                        move |ctx| {
                            container.lock().clear_active_chest();
                            crate::inventory::menu::kinds::ender_chest(
                                inventory,
                                ctx.container_id,
                                container,
                            )
                        },
                    );
                } else if offset.distance_squared(DVec3::new(-3., 0., 1.)) < 3.24 {
                    self.seen.push(ally.id());
                    ally.reset_custom_stat(&steel_registry::vanilla_custom_stats::TIME_SINCE_REST);
                    ally.heal_from(p, 40.);
                    super::shared::report(&ally, "Well rested · insomnia reset");
                }
            }
        }
        if pulse && inn {
            for e in nearby(w, center, 8.) {
                if e.projectile_owner()
                    .is_some_and(|owner| owner.as_player().is_some())
                {
                    continue;
                }
                push(
                    e.as_ref(),
                    (e.position() - center).normalize_or_zero() * 1.4 + DVec3::Y * 0.3,
                );
            }
        }
    }
}

const CLOUD_LIFE: u64 = 15 * SECOND;
const CLOUD_SPACING: u64 = 6;

/// Keep at most fifty steps for a runner. Each step disappears independently.
#[derive(Default)]
pub(super) struct CloudTrail(std::collections::VecDeque<(u64, DVec3, Landmark)>);

impl Cast {
    pub(super) fn cloud_island(&mut self, at: DVec3, w: &Arc<World>) {
        if self.age == 0 {
            // Keep each part relative to the helm. No edits to terrain or chunk stores.
            let mut part = |offset: DVec3, block: BlockRef, size: Vec3| {
                let before = self.landmark.0.len();
                self.landmark.part(w, at + offset, block, size);
                if self.landmark.0.len() > before {
                    self.path.push(offset);
                }
            };
            part(
                DVec3::new(-3.5, -0.5, -3.5),
                &b::WHITE_STAINED_GLASS,
                Vec3::new(7., 0.45, 7.),
            );
            part(
                DVec3::new(-2.5, -1.25, -2.5),
                &b::POWDER_SNOW,
                Vec3::new(5., 0.75, 5.),
            );
            part(
                DVec3::new(-1.5, -1.7, -1.5),
                &b::SEA_LANTERN,
                Vec3::new(3., 0.5, 3.),
            );
            for i in 0..12 {
                let theta = f64::from(i) * TAU / 12.;
                let axis = DVec3::new(theta.sin(), 0., theta.cos());
                let height = if i % 2 == 0 { 1.35 } else { 0.85 };
                part(
                    axis * 3.35 - DVec3::new(1.1, height, 1.1),
                    &b::SNOW_BLOCK,
                    Vec3::new(2.2, height as f32, 2.2),
                );
                part(
                    axis * 4.35 - DVec3::new(0.75, height + 0.24, 0.75),
                    &b::WHITE_STAINED_GLASS,
                    Vec3::new(1.5, 1., 1.5),
                );
            }
        }
        for (part, offset) in self.landmark.0.iter().zip(&self.path) {
            if let Some(tile) = part.upgrade()
                && let Err(error) = tile.try_set_position(at + *offset)
            {
                log::debug!("Cloud movement cancelled: {error}");
            }
        }
    }

    pub(super) fn clouds(&mut self, p: &Arc<Player>, w: &Arc<World>) {
        let at = p.position();
        let trail = &mut self.cloud_trail.0;
        while trail
            .front()
            .is_some_and(|(until, _, _)| *until <= self.age)
        {
            trail.pop_front();
        }
        if self.age.is_multiple_of(CLOUD_SPACING)
            && !p.on_ground()
            && !p.is_crouching()
            && trail
                .back()
                .is_none_or(|(_, last, _)| last.distance_squared(at) > 0.4)
        {
            let mut display = Landmark::default();
            display.part(
                w,
                at - DVec3::new(0.9, 0.27, 0.9),
                &b::WHITE_STAINED_GLASS,
                Vec3::new(1.8, 0.25, 1.8),
            );
            trail.push_back((self.age + CLOUD_LIFE, at, display));
        }
        for ally in allies(w, at, 64.) {
            if ally.is_crouching() || ally.on_ground() {
                continue;
            }
            if ally.id() == p.id()
                || trail
                    .iter()
                    .any(|(_, step, _)| step.distance_squared(ally.position()) < 1.6)
            {
                let input = ally.last_client_input();
                let forward = (ally.look_angle() * DVec3::new(1., 0., 1.)).normalize_or_zero();
                let left = DVec3::Y.cross(forward);
                let direction = forward * f64::from(input.forward_intent())
                    + left * f64::from(input.left_intent());
                let speed = if input.sprint() { 0.42 } else { 0.28 };
                let drift = direction.normalize_or_zero() * speed
                    + DVec3::Y * if input.jump() { 0.32 } else { 0.04 };
                push(ally.as_ref(), drift);
                ally.reset_fall_distance();
                effect(ally.as_ref(), effect::SLOW_FALLING, 60, 0);
            }
        }
    }
    pub(super) fn world_tree(&mut self, w: &Arc<World>, book: &PowerBook) {
        let height = if self.id == 26 { 14. } else { 9. };
        let base = self.end;
        if self.age == 0 {
            self.landmark.part(
                w,
                base - DVec3::new(0.65, 0., 0.65),
                &b::DARK_OAK_LOG,
                Vec3::new(1.3, height as f32, 1.3),
            );
            for i in 0..12 {
                let angle = f64::from(i) * std::f64::consts::TAU / 12.;
                let dir = DVec3::new(angle.cos(), 0., angle.sin());
                let level = height * (0.48 + f64::from(i % 3) * 0.2);
                for step in 1..=3 {
                    let v =
                        base + dir * f64::from(step) + DVec3::Y * (level + f64::from(step) * 0.55);
                    self.landmark
                        .part(w, v - DVec3::splat(0.55), &b::OAK_LOG, Vec3::splat(1.1));
                }
                let point = base + dir * 3. + DVec3::Y * (level + 2.);
                self.landmark.part(
                    w,
                    point - DVec3::new(1.75, 0., 1.75),
                    if self.id == 26 {
                        &b::CHERRY_LEAVES
                    } else {
                        &b::FLOWERING_AZALEA_LEAVES
                    },
                    Vec3::new(3.5, 1.5, 3.5),
                );
                self.landmark.part(
                    w,
                    point - DVec3::splat(0.35),
                    &b::SHROOMLIGHT,
                    Vec3::splat(0.65),
                );
                self.path.push(point + DVec3::Y * 1.5);
            }
        }
        if self.id == 26 {
            if let Some(owner) = self.owner.upgrade() {
                self.grove.connect(&owner, w, base, book, self.age);
            }
        } else {
            self.grove.harvest(w, base);
        }
        for ally in allies(w, base, height + 6.) {
            let delta = ally.position() - base;
            if ally.is_crouching() {
                continue;
            }
            if delta.x.hypot(delta.z) < 2.
                && delta.y < height + 1.
                && ally.last_client_input().jump()
            {
                push(ally.as_ref(), DVec3::Y * 0.65);
            } else if self
                .path
                .iter()
                .any(|v| v.distance_squared(ally.position()) < 4.)
            {
                push(ally.as_ref(), DVec3::Y * 0.15);
            } else {
                continue;
            }
            ally.reset_fall_distance();
            effect(ally.as_ref(), effect::SLOW_FALLING, 80, 0);
        }
    }
}

impl Cast {
    /// The locomotive trails the current cutting face. Display pieces use local
    /// coordinates (across, up, forward) rotated into the chosen cardinal axis.
    pub(super) fn locomotive(&mut self, w: &Arc<World>, front: DVec3, axis: DVec3) {
        let side = DVec3::Y.cross(axis);
        if self.landmark.0.is_empty() {
            let mut part =
                |x: f64, y: f64, z: f64, width: f32, height: f32, length: f32, block: BlockRef| {
                    let before = self.landmark.0.len();
                    let size = if axis.x == 0. {
                        Vec3::new(width, height, length)
                    } else {
                        Vec3::new(length, height, width)
                    };
                    let offset = side * x + DVec3::Y * y + axis * z - size.as_dvec3() * 0.5;
                    self.landmark.part(w, front + offset, block, size);
                    if self.landmark.0.len() > before {
                        self.path.push(offset);
                    }
                };
            part(0., -1.12, -2.45, 2.3, 0.35, 4.8, &b::DEEPSLATE_BRICKS);
            part(0., -0.15, -1.6, 1.7, 1.6, 2.9, &b::OXIDIZED_COPPER);
            part(0., -0.15, -0.15, 1.35, 1.35, 0.3, &b::GOLD_BLOCK);
            part(0., -0.15, 0.03, 0.86, 0.86, 0.2, &b::SEA_LANTERN);
            part(0., 1., -1., 0.55, 1.1, 0.55, &b::POLISHED_BLACKSTONE);
            part(0., 1.56, -1., 0.88, 0.32, 0.88, &b::COPPER_BLOCK);
            part(0., 0.27, -3.8, 2.2, 2.5, 1.7, &b::CYAN_STAINED_GLASS);
            part(0., 1.65, -3.8, 2.6, 0.35, 2., &b::DARK_PRISMARINE);
            for s in [-1., 1.] {
                for z in [-0.8, -2.25, -3.7] {
                    part(
                        s * 1.18,
                        -1.48,
                        z,
                        0.25,
                        1.12,
                        1.12,
                        &b::POLISHED_BLACKSTONE,
                    );
                    part(s * 1.34, -1.48, z, 0.12, 0.55, 0.55, &b::GOLD_BLOCK);
                }
                part(s * 1.12, 0.25, -3.8, 0.16, 2.35, 0.18, &b::COPPER_BLOCK);
            }
        }
        for (piece, offset) in self.landmark.0.iter().zip(&self.path) {
            if let Some(tile) = piece.upgrade()
                && let Err(error) = tile.try_set_position(front + *offset)
            {
                log::debug!("Deep Roads movement stopped: {error}");
            }
        }
    }
}

impl Landmark {
    /// Four open gates with no physical blocks to obstruct players.
    pub(super) fn bastion(&mut self, w: &Arc<World>, center: DVec3) {
        for x in [-5., 5.] {
            for z in [-5., 5.] {
                let tower = center + DVec3::new(x, 0., z);
                for (y, width, height, block) in [
                    (0., 1.5, 1., &b::POLISHED_BLACKSTONE_BRICKS),
                    (1., 1., 3.5, &b::QUARTZ_PILLAR),
                    (4.5, 1.6, 0.5, &b::GOLD_BLOCK),
                    (5., 1., 1., &b::SEA_LANTERN),
                    (6., 0.5, 1.5, &b::GOLD_BLOCK),
                ] {
                    self.part(
                        w,
                        tower + DVec3::new(-width / 2., y, -width / 2.),
                        block,
                        Vec3::new(width as f32, height, width as f32),
                    );
                }
                if x < 0. {
                    self.part(
                        w,
                        tower + DVec3::new(0., 4., -0.25),
                        &b::QUARTZ_BRICKS,
                        Vec3::new(10., 0.6, 0.5),
                    );
                }
                if z < 0. {
                    self.part(
                        w,
                        tower + DVec3::new(-0.25, 4., 0.),
                        &b::QUARTZ_BRICKS,
                        Vec3::new(0.5, 0.6, 10.),
                    );
                }
            }
        }
    }
}

#[cfg(test)]
mod door_tests {
    use super::{DVec3, inn_door};

    #[test]
    fn doors_do_not_overlap_the_bed_vault_or_centre() {
        for (index, x) in [0., -2.25, 2.25].into_iter().enumerate() {
            assert_eq!(inn_door(DVec3::new(x, 0.06, 3.25)), Some(index));
        }
        for offset in [
            DVec3::ZERO,
            DVec3::new(-3., 0., 1.),
            DVec3::new(3., 0., -2.),
            DVec3::new(1.125, 0., 3.25),
        ] {
            assert_eq!(inn_door(offset), None);
        }
    }
}
