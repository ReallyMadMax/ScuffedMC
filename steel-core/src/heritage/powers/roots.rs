//! Temporary plant growth. All geometry is display-only and expires with the cast.
use super::{
    Arc, Cast, DVec3, Druid, Entity, LivingEntity, Player, PowerBook, SECOND, World, allies,
    effect, hit, nearby, push, shared::report,
};
use glam::Vec3;
use steel_registry::{
    blocks::block_state_ext::BlockStateExt, sound_events as sounds, vanilla_blocks as b,
    vanilla_items as items,
};

impl PowerBook {
    pub(crate) fn thorn_mail(&self, victim: &Player, source: &dyn Entity) {
        if !source.is_enemy() && !source.is_monster() {
            return;
        }
        for c in self
            .running
            .lock()
            .iter_mut()
            .filter(|c| c.class == Druid && matches!(c.id, 14 | 17))
        {
            if c.owner.upgrade().is_some_and(|p| {
                Arc::ptr_eq(&p.get_world(), &victim.get_world())
                    && p.position().distance_squared(victim.position()) <= 144.
            }) && c.seen.len() < 32
                && !c.seen.contains(&source.id())
            {
                c.seen.push(source.id());
            }
        }
    }
    pub(crate) fn mushroom(&self, p: &Player, at: DVec3) {
        for c in self.running.lock().iter_mut().filter(|c| {
            c.class == Druid && c.id == 10 && c.owner.upgrade().is_some_and(|a| a.id() == p.id())
        }) {
            c.end = at;
            c.seen.push(p.id());
        }
    }
}
fn gate_distance(delta: DVec3, side: DVec3, half: f64) -> f64 {
    (delta - side * delta.dot(side).clamp(-half, half)).length_squared()
}
impl Cast {
    fn vines(&mut self, w: &Arc<World>, at: DVec3, n: i32, fruit: bool) {
        for i in 0..n {
            let x = if i % 2 == 0 { 0.15 } else { -0.15 };
            let base = at + DVec3::new(x - 0.4, f64::from(i), -0.4);
            self.landmark.part(
                w,
                base,
                &b::FLOWERING_AZALEA_LEAVES,
                Vec3::new(0.8, 1.05, 0.8),
            );
            if fruit && i % 2 == 0 {
                self.landmark.part(
                    w,
                    base + DVec3::new(0.3, 0.25, 0.65),
                    &b::SHROOMLIGHT,
                    Vec3::splat(0.34),
                );
            }
        }
    }
    pub(super) fn growth(&mut self, p: &Arc<Player>, w: &Arc<World>, book: &PowerBook, now: u64) {
        let start = self.age == 0;
        let pulse = self.age.is_multiple_of(SECOND);
        let here = p.position();

        if start {
            match self.id {
                0 => report(p, "Seedheart · crouch to bloom"),
                4 | 29 => {
                    self.vines(w, self.end, 9, self.id == 29);
                    report(p, "Hold jump beside the vine to climb");
                }
                10 => report(p, "Spore Cloud · break a red or brown mushroom"),
                14 => {
                    self.vines(w, self.end, 5, false);
                    report(p, "Briar Patch · jump to climb");
                }
                17 => report(p, "Thorn Mail · shielding allies within 12 blocks"),
                18 => report(p, "Orchard · crouch under golden fruit to pick it"),
                21 => {
                    let mut inventory = p.inventory.lock();
                    let fruit = inventory.get_selected_item_mut();
                    let hearts = if fruit.is(&items::GOLDEN_APPLE) {
                        6
                    } else if fruit.is(&items::APPLE) || fruit.is(&items::CHORUS_FRUIT) {
                        4
                    } else if fruit.is(&items::SWEET_BERRIES)
                        || fruit.is(&items::GLOW_BERRIES)
                        || fruit.is(&items::MELON_SLICE)
                    {
                        3
                    } else {
                        drop(inventory);
                        self.duration = 0;
                        report(
                            p,
                            "Seed Vault · hold an apple, melon, berries or chorus fruit",
                        );
                        return;
                    };
                    if !p.has_infinite_materials() {
                        fruit.shrink_one();
                    }
                    drop(inventory);
                    *self.power.lock() = (hearts * 2) as f32;
                    book.ward(p, self, now + self.duration);
                    report(
                        p,
                        &format!("Seed Vault · {hearts} hearts stored until half health"),
                    );
                }
                22 => {
                    let face = self.aim.with_y(0.).normalize_or_zero();
                    let foot = self.end - face * 0.62;
                    let mut bottom = foot;
                    for _ in 0..8 {
                        let below = steel_utils::BlockPos::from(bottom - DVec3::Y * 0.2);
                        if !w.is_loaded(below) || !w.get_block_state(below).is_air() {
                            break;
                        }
                        bottom -= DVec3::Y;
                    }
                    self.end = bottom;
                    report(p, "Strangler · climbing the wall");
                }
                30 => {
                    self.path.push(self.end);
                    self.vines(w, self.end, 2, false);
                    report(p, "First root planted · aim at the second patch and crouch");
                }
                _ => {}
            }
        }
        if self.id == 30 && self.path.len() == 1 {
            if start || !p.is_crouching() {
                return;
            }
            let eye = here + DVec3::Y * p.get_eye_height();
            let contact = w.clip(
                eye,
                eye + p.look_angle() * 16.,
                super::ClipBlockShape::Collider,
                super::ClipFluid::None,
            );
            let second = contact.location;
            let first = self.path[0];
            let delta = second - first;
            if (second - eye).length_squared() >= 255.99
                || !(2.0..=16.0).contains(&delta.length())
                || delta.y.abs() > 3.
            {
                if self.age.is_multiple_of(10) {
                    report(p, "Choose ground 2–16 blocks from the first root");
                }
                return;
            }
            self.path.push(second);
            self.vines(w, second, 2, false);
            self.end = first.midpoint(second);
            let steps = delta.length().ceil() as u32;
            for i in 0..=steps {
                let pos = first.lerp(second, f64::from(i) / f64::from(steps))
                    - DVec3::new(0.52, 0., 0.52);
                self.landmark
                    .part(w, pos, &b::OAK_LEAVES, Vec3::new(1.04, 1.65, 1.04));
                self.landmark.part(
                    w,
                    pos + DVec3::new(0.25, 1.65, 0.25),
                    &b::POINTED_DRIPSTONE,
                    Vec3::new(0.5, 0.65, 0.5),
                );
            }
            self.duration = self.age + 8 * SECOND;
            if let Some(timers) = book.timers.lock().get_mut(&p.uuid()) {
                timers.ready.insert(30, now + 9 * SECOND);
            }
            p.send_packet(super::message("cool 30 180"));
            report(p, "Bramble Gate · allies can cross");
        }
        if self.id == 14 && self.path.len() < 8 {
            for enemy in nearby(w, here, 16.) {
                if self.path.len() >= 8 {
                    break;
                }
                let attacking = enemy
                    .as_mob()
                    .and_then(|m| m.target())
                    .is_some_and(|target| target.as_player().is_some());
                let at = enemy.position();
                if (attacking || self.seen.contains(&enemy.id()))
                    && self.path.iter().all(|v| v.distance_squared(at) > 4.)
                {
                    self.vines(w, at, 5, false);
                    self.landmark.part(
                        w,
                        at - DVec3::new(0.5, 0., 0.5),
                        &b::SWEET_BERRY_BUSH,
                        Vec3::splat(1.15),
                    );
                    self.path.push(at);
                }
            }
        }
        if self.id == 22 && self.age.is_multiple_of(3) && self.path.len() < 14 {
            let at = self.end + DVec3::Y * (self.path.len() as f64);
            let behind =
                steel_utils::BlockPos::from(at + self.aim.with_y(0.).normalize_or_zero() * 1.05);
            if w.is_loaded(behind) && !w.get_block_state(behind).is_air() {
                self.vines(w, at, 1, false);
                self.path.push(at);
            }
        }
        if self.id == 0 {
            let bloom = p.is_crouching();
            let at = here + DVec3::new(-0.45, if bloom { 0. } else { -0.85 }, -0.45);
            if let Some(prev) = self.path.first_mut() {
                self.landmark.shift(at - *prev);
                *prev = at;
            } else {
                self.path.push(at);
                self.landmark
                    .part(w, at, &b::FLOWERING_AZALEA, Vec3::splat(0.9));
            }
            if bloom && pulse {
                for ally in allies(w, here, 5.) {
                    ally.heal_from(p, 2.);
                }
                super::shared::mark(p, p.block_position());
            }
            return;
        }
        if self.id == 17 {
            for id in self.seen.drain(..) {
                if let Some(t) = w
                    .get_entity_by_id(id)
                    .filter(|t| t.position().distance_squared(here) <= 1024.)
                {
                    hit(p, w, t.as_ref(), 6.);
                    if let Some(l) = t.as_living_entity() {
                        effect(l, effect::SLOWNESS, 40, 6);
                    }
                    report(p, "Thorn Mail · attacker rooted");
                }
            }
            return;
        }
        if self.id == 10 && !self.seen.is_empty() {
            self.seen.clear();
            super::shared::mark(
                p,
                steel_utils::BlockPos::containing(self.end.x, self.end.y, self.end.z),
            );
            for t in nearby(w, self.end, 6.) {
                if let Some(l) = t.as_living_entity() {
                    effect(l, effect::BLINDNESS, 80, 0);
                    effect(l, effect::SLOWNESS, 50, 6);
                }
                if let Some(m) = t.as_mob() {
                    m.set_target(None);
                }
            }
            report(p, "Spore Cloud · mushroom burst");
            return;
        }
        if !self.age.is_multiple_of(3) {
            return;
        }
        if matches!(self.id, 4 | 14 | 29) {
            let height = if self.id == 14 { 5. } else { 9. };
            for a in allies(w, self.end, if self.id == 14 { 40. } else { 11. }) {
                let delta = a.position()
                    - self
                        .path
                        .iter()
                        .copied()
                        .chain([self.end])
                        .min_by(|a1, a2| {
                            a1.distance_squared(a.position())
                                .total_cmp(&a2.distance_squared(a.position()))
                        })
                        .unwrap_or(self.end);
                if !(-1.5..height).contains(&delta.y) || delta.with_y(0.).length_squared() > 3.24 {
                    continue;
                }
                if a.last_client_input().jump() || a.horizontal_collision() {
                    push(a.as_ref(), DVec3::Y * 0.38);
                    a.reset_fall_distance();
                }
                if self.id == 29 && self.age.is_multiple_of(15) {
                    effect(a.as_ref(), effect::SATURATION, 1, 0);
                }
            }
        }
        if self.id == 18 {
            let Some(target) = nearby(w, self.end, 7.)
                .into_iter()
                .find(|t| t.as_mob().is_some() && !self.seen.contains(&t.id()))
            else {
                self.landmark = Default::default();
                self.path.clear();
                return;
            };
            let pos = target.position();
            if let Some(l) = target.as_living_entity() {
                effect(l, effect::SLOWNESS, 15, 10);
            }
            if let Some(prev) = self.path.first_mut() {
                self.landmark.shift(pos - *prev);
                *prev = pos;
            } else {
                self.path.push(pos);
                self.landmark.part(
                    w,
                    pos + DVec3::new(-0.25, 2.15, -0.25),
                    &b::GOLD_BLOCK,
                    Vec3::splat(0.5),
                );
                self.landmark.part(
                    w,
                    pos + DVec3::new(-0.05, 2.65, -0.05),
                    &b::OAK_LEAVES,
                    Vec3::new(0.38, 0.14, 0.22),
                );
            }
            if p.is_crouching() && pos.distance_squared(here) <= 9. {
                self.seen.push(target.id());
                self.end = pos;
                self.path.clear();
                self.landmark = Default::default();
                p.heal(6.);
                w.play_block_sound(
                    &sounds::ENTITY_PLAYER_BURP,
                    p.block_position(),
                    0.7,
                    1.2,
                    None,
                );
                report(p, "Orchard · picked fruit · roots spreading");
            }
        }
        if !matches!(self.id, 14 | 22 | 30) {
            return;
        }
        let span = if self.id == 30 {
            self.path[1] - self.path[0]
        } else {
            DVec3::ZERO
        };
        let side = span.normalize_or_zero();
        for t in nearby(w, self.end, if self.id == 14 { 36. } else { 16. }) {
            let Some(l) = t.as_living_entity() else {
                continue;
            };
            let delta = t.position() - self.end;
            if self.id == 14
                && delta.length_squared() > 9.
                && !self
                    .path
                    .iter()
                    .any(|v| v.distance_squared(t.position()) < 9.)
            {
                continue;
            }
            if self.id == 22
                && (delta.with_y(0.).length_squared() > 16.
                    || delta.y > self.path.len() as f64 + 2.)
            {
                continue;
            }
            if self.id == 30 && gate_distance(delta, side, span.length() * 0.5) > 1.6 {
                continue;
            }
            if self.id == 22 {
                // While touching a wall a spider clamps downward speed and
                // starts climbing again. Pull it clear of the wall first.
                let outward = -self.aim.with_y(0.).normalize_or_zero();
                let gap = delta.dot(outward);
                if gap < 1.5 && t.is_free(outward * 0.45) {
                    let _ = t.try_set_position(t.position() + outward * 0.45);
                }
                if !t.on_ground() && t.is_free(-DVec3::Y * 0.7) {
                    let _ = t.try_set_position(t.position() - DVec3::Y * 0.7);
                }
            }
            effect(l, effect::SLOWNESS, 18, 10);
            push(
                t.as_ref(),
                if self.id == 30 {
                    (delta - side * delta.dot(side))
                        .with_y(0.)
                        .normalize_or_zero()
                        * 0.42
                } else {
                    -DVec3::Y * 0.6
                },
            );
            if self.id != 22 && self.age.is_multiple_of(15) {
                hit(p, w, t.as_ref(), 3.);
            }
        }
    }
}
#[test]
fn bramble_gate_does_not_snare_past_its_ends() {
    assert_eq!(gate_distance(DVec3::X * 3., DVec3::X, 4.), 0.);
    assert_eq!(gate_distance(-DVec3::X * 6., DVec3::X, 4.), 4.);
    assert_eq!(gate_distance(DVec3::Z * 2., DVec3::X, 4.), 4.);
}

impl Cast {
    pub(super) fn fetch(&mut self, p: &Player, w: &Arc<World>) {
        use crate::entity::entities::ItemEntity;
        use steel_registry::vanilla_entities as mobs;
        use steel_utils::Downcast;
        let pet = self.id == 16;
        let here = p.position();
        let eligible = |e: &dyn Entity| {
            if pet {
                !e.is_vehicle()
                    && !e.is_passenger()
                    && e.as_ownable_entity()
                        .and_then(|a| a.owner())
                        .is_some_and(|o| o.id() == p.id())
                    && e.as_living_entity()
                        .is_some_and(|l| l.get_health() < l.get_max_health())
            } else {
                e.downcast_ref::<ItemEntity>()
                    .is_some_and(|item| item.get_owner().is_none_or(|id| id == p.uuid()))
            }
        };
        if self.age == 0 {
            let radius = if pet { 32. } else { 12. };
            if let Some(target) = w
                .get_entities_in_aabb_matching(&p.bounding_box().inflate(radius), |e| eligible(e))
                .into_iter()
                .min_by(|a, b| {
                    a.position()
                        .distance_squared(here)
                        .total_cmp(&b.position().distance_squared(here))
                })
            {
                self.seen.push(target.id());
            } else {
                report(
                    p,
                    if pet {
                        "No injured pets nearby"
                    } else {
                        "No loose items nearby"
                    },
                );
                self.duration = 0;
                return;
            }
        }
        let Some(target) = self
            .seen
            .first()
            .and_then(|id| w.get_entity_by_id(*id))
            .filter(|e| {
                e.is_alive()
                    && eligible(e.as_ref())
                    && e.position().distance_squared(here) < 64. * 64.
            })
        else {
            self.duration = self.age;
            return;
        };
        let returning = self.seen.len() > 1;
        let goal = if returning {
            here + if pet { DVec3::X * 1.4 } else { DVec3::ZERO }
        } else {
            target.position()
        };
        let Some(at) = self.echoes.guide(
            w,
            here,
            goal,
            if pet { &mobs::WOLF } else { &mobs::FOX },
            if pet { 0.52 } else { 0.26 },
        ) else {
            return;
        };
        if !returning {
            if at.distance_squared(goal) < 0.5 {
                self.seen.push(p.id());
            }
            return;
        }
        let done = at.distance_squared(goal) < 0.15;
        let next = if done {
            goal
        } else {
            at + DVec3::Y * if pet { 0.85 } else { 0.42 }
        };
        if !target.is_free(next - target.position()) || target.try_set_position(next).is_err() {
            report(p, "Path blocked · companion released its cargo");
            self.duration = self.age;
            return;
        }
        push(target.as_ref(), DVec3::ZERO);
        if done {
            if pet && let Some(l) = target.as_living_entity() {
                l.heal(6.);
            }
            report(
                p,
                if pet {
                    "Pack Bond · pet rescued"
                } else {
                    "Beast Tongue · item delivered"
                },
            );
            self.duration = self.age;
        }
    }
}
