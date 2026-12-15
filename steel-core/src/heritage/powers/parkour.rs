//! Survival movement uses server-observed jump edges and terrain.
use super::{
    Arc, Cast, ClipBlockShape, ClipFluid, DVec3, Entity, LivingEntity, Player, World, allies,
    effect, miners, push, shared::report,
};
use glam::Vec3;
use steel_registry::{
    blocks::block_state_ext::BlockStateExt, vanilla_block_tags::BlockTag, vanilla_blocks as b,
    vanilla_items as items,
};
use steel_utils::BlockPos;

#[derive(Default)]
pub(super) struct Jumps {
    held: bool,
    extra: bool,
    wall: u8,
    swing_speed: f64,
}

impl Jumps {
    fn press(&mut self, down: bool, ground: bool, leaves: bool, wall: bool, spring: bool) -> bool {
        let pressed = down && !self.held;
        self.held = down;
        if ground || leaves {
            self.extra = true;
            self.wall = 2;
        }
        if !pressed || ground {
            return false;
        }
        if wall && self.wall > 0 {
            self.wall -= 1;
            return true;
        }
        !spring && std::mem::take(&mut self.extra)
    }
}

impl Cast {
    pub(super) fn parkour(&mut self, p: &Arc<Player>, w: &Arc<World>) {
        if p.is_passenger() || p.is_sleeping() {
            return;
        }
        let here = p.position();
        let block = p.block_position();
        let flat = DVec3::new(1., 0., 1.);
        let forward = (p.look_angle() * flat).normalize_or_zero();
        match self.id {
            11 => {
                if self.age == 0 {
                    let at = w
                        .clip(
                            self.origin,
                            self.origin + self.aim * 14.,
                            ClipBlockShape::Outline,
                            ClipFluid::None,
                        )
                        .block_pos;
                    let vine = w.get_block_state(at).get_block();
                    if at.get_center().y <= self.origin.y
                        || ![
                            &b::VINE,
                            &b::CAVE_VINES,
                            &b::CAVE_VINES_PLANT,
                            &b::WEEPING_VINES,
                            &b::WEEPING_VINES_PLANT,
                        ]
                        .contains(&vine)
                    {
                        report(p, "Aim at a vine above you within 14 blocks.");
                        self.duration = 0;
                        return;
                    }
                    self.end = at.get_center();
                    self.origin = here;
                    self.aim = (self.end - here) * flat;
                    self.aim = self.aim.try_normalize().unwrap_or(forward);
                    self.jumps.swing_speed = 0.45;
                    report(p, "Rope Swing · jump or crouch to release.");
                }
                let offset = here - self.end;
                let span = (self.origin - self.end).length();
                if p.is_crouching()
                    || (self.age > 3 && p.last_client_input().jump())
                    || offset.length() > span + 3.
                    || offset.y >= 0.
                {
                    self.duration = self.age;
                    return;
                }
                let tangent =
                    (self.aim * (-offset.y) + DVec3::Y * offset.dot(self.aim)).normalize_or_zero();
                self.jumps.swing_speed =
                    (self.jumps.swing_speed - 0.08 * tangent.y).clamp(-1.15, 1.15);
                let tension =
                    offset.normalize_or_zero() * (span - offset.length()).clamp(-0.4, 0.4);
                push(
                    p.as_ref(),
                    tangent * self.jumps.swing_speed + tension + DVec3::Y * 0.04,
                );
                p.reset_fall_distance();
            }
            18 | 21 => {
                let spring = self.id == 21;
                if self.age == 0 {
                    self.jumps.extra = true;
                    self.jumps.wall = 2;
                    report(
                        p,
                        if spring {
                            "Springboard · tap jump beside a wall twice."
                        } else {
                            "Windrunner · tap jump in midair. Land on leaves to recharge."
                        },
                    );
                }
                let grounded = p.on_ground();
                let leaves = grounded
                    && w.get_block_state(block.below())
                        .get_block()
                        .has_tag(&BlockTag::LEAVES);
                let wall = [DVec3::X, -DVec3::X, DVec3::Z, -DVec3::Z]
                    .into_iter()
                    .find(|offset| {
                        let at = BlockPos::from(here + *offset * 0.68);
                        w.is_loaded(at) && w.get_block_state(at).is_solid_render()
                    });
                if self.jumps.press(
                    p.last_client_input().jump(),
                    grounded,
                    leaves,
                    wall.is_some(),
                    spring,
                ) {
                    let motion = if let Some(normal) = wall {
                        forward * 0.25 - normal * 0.63 + DVec3::Y * if spring { 0.97 } else { 0.72 }
                    } else {
                        forward * 0.42 + DVec3::Y * 0.59
                    };
                    push(p.as_ref(), motion);
                    p.reset_fall_distance();
                }
            }
            12 => {
                if p.fall_distance() < 2.5 {
                    return;
                }
                for dy in 1..=6 {
                    let at = block.below_n(dy);
                    if !w.is_loaded(at) || !w.get_block_state(at).is_air() {
                        break;
                    }
                    if miners::place(p, w, at, &b::HAY_BLOCK, &items::HAY_BLOCK) {
                        p.reset_fall_distance();
                        report(p, "Safe Landing · hay deployed.");
                        self.duration = self.age;
                        return;
                    }
                }
                if self.age == 0 {
                    report(
                        p,
                        "Carry a hay bale in the hotbar and fall over solid ground.",
                    );
                }
            }
            22 => {
                if self.age == 0 {
                    if p.is_fall_flying() {
                        p.set_fall_flying(false);
                    }
                    self.origin = here;
                    for x in -1..=1 {
                        for z in -1..=1 {
                            self.landmark.part(
                                w,
                                here + DVec3::new(f64::from(x) - 0.5, -0.25, f64::from(z) - 0.5),
                                &b::WHITE_STAINED_GLASS,
                                Vec3::new(1., 0.25, 1.),
                            );
                        }
                    }
                }
                for ally in allies(w, self.origin, 3.) {
                    let delta = ally.position() - self.origin;
                    if ally.is_crouching()
                        || delta.x.abs() > 1.55
                        || delta.z.abs() > 1.55
                        || !(-0.75..=0.45).contains(&delta.y)
                    {
                        continue;
                    }
                    ally.reset_fall_distance();
                    effect(ally.as_ref(), effect::SLOW_FALLING, 40, 0);
                    if self.age.is_multiple_of(2) {
                        let y = if ally.last_client_input().jump() {
                            0.55
                        } else {
                            (0.04 - delta.y * 0.35).clamp(-0.12, 0.25)
                        };
                        push(ally.as_ref(), ally.velocity() * flat + DVec3::Y * y);
                    }
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Jumps;
    #[test]
    fn one_air_jump_and_two_wall_pushes_per_landing() {
        let mut jumps = Jumps::default();
        assert!(!jumps.press(true, true, false, false, false));
        assert!(!jumps.press(true, false, false, false, false));
        for (wall, allowed) in [
            (false, true),
            (false, false),
            (true, true),
            (true, true),
            (true, false),
        ] {
            jumps.press(false, false, false, wall, false);
            assert_eq!(jumps.press(true, false, false, wall, false), allowed);
        }
        jumps.press(false, true, true, false, false);
        assert!(jumps.press(true, false, false, false, false));
    }
}
