//! Planted Fighter walls use display entities. The terrain stays intact.
//! Snap to a cardinal axis so the visible panes match the interception plane.
use super::{
    Arc, Cast, DVec3, Entity, LivingEntity, Player, SECOND, World, allies, effect, hit, nearby,
    push, shared::report, techniques::reflect,
};
use crate::entity::RemovalReason;
use crate::world::ServerLevelAccessor as _;
use steel_registry::{sound_events, vanilla_blocks as b, vanilla_entities};
use steel_utils::{BlockPos, WorldAabb};

const HALF_WIDTH: f64 = 2.5;
const HEIGHT: f64 = 3.;
const PLACE_DISTANCE: f64 = 2.5;
const CAGE_DEPTH: f64 = 4.;
const STEP: f64 = 0.55;
const LIMIT: f64 = 24.;
const PIN_TICKS: i32 = 60;
const RETURN_INTERVAL: u32 = 3;

#[derive(Default)]
pub(super) struct Wall {
    origin: DVec3,
    normal: DVec3,
    distance: f64,
    launched: bool,
    count: u32,
}
fn axis(aim: DVec3) -> DVec3 {
    if aim.x.abs() > aim.z.abs() {
        DVec3::X * aim.x.signum()
    } else {
        DVec3::Z * aim.z.signum()
    }
}
fn crossing(offset: DVec3, velocity: DVec3, normal: DVec3) -> bool {
    let speed = velocity.dot(normal);
    if speed.abs() < 1e-6 {
        return false;
    }
    let t = -offset.dot(normal) / speed;
    if !(0. ..=1.).contains(&t) {
        return false;
    }
    let point = offset + velocity * t;
    (0. ..=HEIGHT).contains(&point.y) && point.dot(normal.cross(DVec3::Y)).abs() <= HALF_WIDTH
}

impl Cast {
    fn build_screen(&mut self, w: &Arc<World>, center: DVec3) {
        let normal = self.wall.normal;
        let side = normal.cross(DVec3::Y);
        let glass = match self.id {
            15 => &b::ORANGE_STAINED_GLASS,
            16 => &b::BLUE_STAINED_GLASS,
            19 => &b::MAGENTA_STAINED_GLASS,
            20 => &b::LIME_STAINED_GLASS,
            _ => &b::CYAN_STAINED_GLASS,
        };
        let mut part = |x: f64, y: f64, width: f64, height: f64, depth: f64, block| {
            let size = side.abs() * width + normal.abs() * depth + DVec3::Y * height;
            let corner = center + side * x + DVec3::Y * (y + height / 2.) - size / 2.;
            self.landmark.part(w, corner, block, size.as_vec3());
        };
        part(0., 0., HALF_WIDTH * 2., HEIGHT, 0.09, glass);
        for x in [-2.38, 2.38] {
            part(x, 0., 0.24, HEIGHT, 0.38, &b::IRON_BLOCK);
            part(x, HEIGHT, 0.32, 0.28, 0.45, &b::SEA_LANTERN);
        }
        for y in [0., HEIGHT - 0.15] {
            part(0., y, 4.6, 0.15, 0.25, &b::IRON_BLOCK);
        }
        for x in [-1.6, -0.8, 0., 0.8, 1.6] {
            part(x, HEIGHT, 0.45, 0.32, 0.25, &b::IRON_BLOCK);
        }
        part(0., 1., 0.9, 1., 0.28, &b::IRON_BLOCK);
        part(0., 1.25, 0.5, 0.5, 0.32, &b::SEA_LANTERN);
    }
    pub(super) fn rampart(&mut self, p: &Arc<Player>, w: &Arc<World>) {
        if self.age == 0 {
            self.wall.normal = axis(self.aim);
            self.wall.origin = p.position() + self.wall.normal * PLACE_DISTANCE;
            self.build_screen(w, self.wall.origin);
            if self.id == 16 {
                self.build_screen(w, self.wall.origin + self.wall.normal * CAGE_DEPTH);
            }
            w.play_block_sound(
                &sound_events::BLOCK_IRON_TRAPDOOR_CLOSE,
                BlockPos::from(self.wall.origin),
                1.,
                0.7,
                None,
            );
            if self.id == 15 {
                report(p, "Siege Engine · sprint through your wall");
            }
        }
        let normal = self.wall.normal;
        let side = normal.cross(DVec3::Y);
        let mut center = self.wall.origin + normal * self.wall.distance;
        if self.id == 15 && !self.wall.launched {
            let offset = p.position() - center;
            if p.is_sprinting()
                && offset.dot(normal).abs() < 1.
                && offset.dot(side).abs() <= HALF_WIDTH
                && offset.y.abs() < HEIGHT
                && p.look_angle().dot(normal) > 0.5
            {
                self.wall.launched = true;
                w.play_block_sound(
                    &sound_events::BLOCK_ANVIL_LAND,
                    BlockPos::from(center),
                    0.75,
                    1.3,
                    None,
                );
            }
        }
        let moving = self.wall.launched;
        let mut stop = false;
        if moving {
            let next = center + normal * STEP;
            let size =
                side.abs() * (HALF_WIDTH * 2.) + DVec3::Y * (HEIGHT - 0.1) + normal.abs() * STEP;
            let volume =
                WorldAabb::of_size(next + DVec3::Y * (HEIGHT / 2.), size.x, size.y, size.z);
            stop = self.wall.distance >= LIMIT
                || !w.is_loaded(BlockPos::from(next))
                || !w.world_border_snapshot().is_within_bounds(volume)
                || !w.no_collision(volume);
            if !stop {
                self.landmark.shift(normal * STEP);
                self.wall.distance += STEP;
                center = next;
            }
        }
        if self.id == 20 && self.age.is_multiple_of(SECOND) {
            for ally in allies(w, center, 8.) {
                let offset = ally.position() - center;
                if offset.dot(normal) <= 0.
                    && offset.dot(side).abs() <= HALF_WIDTH
                    && offset.y.abs() <= HEIGHT
                {
                    effect(ally.as_ref(), effect::REGENERATION, 40, 1);
                }
            }
        }
        for entity in nearby(w, center, 10.) {
            let e = entity.as_ref();
            let offset = e.position() - center;
            if let Some(arrow) = e.as_abstract_arrow() {
                if arrow.is_in_ground()
                    || e.projectile_owner_uuid() == Some(p.uuid())
                    || e.entity_type() == &vanilla_entities::TRIDENT
                {
                    continue;
                }
                let velocity = e.velocity();
                let relative = if moving {
                    velocity - normal * STEP
                } else {
                    velocity
                };
                if !crossing(offset, relative, normal)
                    && !(self.id == 16 && crossing(offset - normal * CAGE_DEPTH, velocity, normal))
                {
                    continue;
                }
                self.wall.count += 1;
                let returned = self.id == 19 && self.wall.count.is_multiple_of(RETURN_INTERVAL);
                w.play_block_sound(
                    &sound_events::ITEM_SHIELD_BLOCK,
                    BlockPos::from(center),
                    1.,
                    if returned { 1.6 } else { 0.8 },
                    None,
                );
                if returned {
                    reflect(p, e);
                    report(p, "Ricochet · third arrow returned");
                } else {
                    if matches!(self.id, 13 | 19) {
                        let damage = (velocity.length() * arrow.base_damage()).ceil() as f32;
                        let mut power = self.power.lock();
                        *power += damage;
                        report(
                            p,
                            &format!(
                                "Arrows intercepted · {} · {:.0} counter damage",
                                self.wall.count, *power
                            ),
                        );
                    }
                    e.set_removed(RemovalReason::Discarded);
                }
                continue;
            }
            if !(0. ..HEIGHT).contains(&offset.y)
                || offset.dot(side).abs() > HALF_WIDTH
                || e.as_living_entity().is_none()
            {
                continue;
            }
            let depth = offset.dot(normal);
            if self.id == 16 && (0. ..=CAGE_DEPTH).contains(&depth) {
                let inward = normal * (CAGE_DEPTH / 2. - depth) - side * offset.dot(side);
                push(e, inward.clamp_length_max(0.25));
                if let Some(l) = e.as_living_entity() {
                    effect(l, effect::SLOWNESS, 10, 5);
                }
            } else if moving && (-0.85..=1.4).contains(&depth) {
                let delta = normal * STEP - side * offset.dot(side) * 0.22;
                if stop || !e.is_free(delta) {
                    if !self.seen.contains(&e.id()) {
                        self.seen.push(e.id());
                        hit(p, w, e, 12.);
                        if let Some(l) = e.as_living_entity() {
                            effect(l, effect::SLOWNESS, PIN_TICKS, 8);
                        }
                    }
                } else {
                    push(e, delta + DVec3::Y * 0.05);
                }
            } else if !moving && depth.abs() < 0.6 {
                push(e, normal * depth.signum() * 0.38);
            }
        }
        if stop {
            w.play_block_sound(
                &sound_events::BLOCK_ANVIL_LAND,
                BlockPos::from(center),
                1.,
                0.7,
                None,
            );
            self.duration = self.age;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fast_arrows_must_cross_the_pane_this_tick() {
        let start = DVec3::new(1., 1., 2.);
        assert!(crossing(start, -DVec3::Z * 3., DVec3::Z));
        assert!(!crossing(start, DVec3::Z * 3., DVec3::Z));
        assert!(!crossing(start, -DVec3::Z, DVec3::Z));
        assert!(!crossing(start + DVec3::X * 2., -DVec3::Z * 3., DVec3::Z));
        assert!(!crossing(start + DVec3::Y * 3., -DVec3::Z * 3., DVec3::Z));
        assert!(crossing(DVec3::new(-1., 1., 0.), DVec3::X * 2., -DVec3::X));
    }
}
