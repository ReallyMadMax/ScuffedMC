//! Store one incoming projectile's payload, consuming it on the next shot.
use super::{
    Archer, Cast, DVec3, Entity, LivingEntity, Player, PowerBook, SharedEntity, effect, push,
    shared::report,
};
use crate::entity::{LivingEntityRef, apply_potion_contents};
use steel_registry::{
    data_components::{
        PotionContents,
        vanilla_components::{POTION_CONTENTS, POTION_DURATION_SCALE},
    },
    vanilla_entities as kind,
};

#[derive(Default)]
pub(super) struct Pocket {
    charge: Option<Charge>,
    fired: Option<i32>,
}
struct Charge {
    force: f64,
    fire: i32,
    potion: Option<(PotionContents, f32)>,
    secondary: Secondary,
}
enum Secondary {
    None,
    Glow,
    Cold,
    Lift,
    Wind,
}
impl Charge {
    fn from(e: &dyn Entity) -> Option<Self> {
        let ty = e.entity_type();
        let mut charge = Self {
            force: 0.,
            fire: e.remaining_fire_ticks().clamp(0, 100),
            potion: None,
            secondary: Secondary::None,
        };
        if ty == &kind::ARROW || ty == &kind::SPECTRAL_ARROW {
            let a = e.as_abstract_arrow()?;
            let stack = a.pickup_item_stack_origin();
            charge.force = a.base_damage().clamp(0., 8.);
            charge.potion = Some((
                stack.get_or_default(POTION_CONTENTS, PotionContents::empty()),
                stack.get_or_default(POTION_DURATION_SCALE, 1.0),
            ));
            if ty == &kind::SPECTRAL_ARROW {
                charge.secondary = Secondary::Glow;
            }
        } else if ty == &kind::SNOWBALL {
            charge.secondary = Secondary::Cold;
        } else if ty == &kind::SHULKER_BULLET {
            charge.secondary = Secondary::Lift;
        } else if ty == &kind::WIND_CHARGE || ty == &kind::BREEZE_WIND_CHARGE {
            charge.secondary = Secondary::Wind;
        } else if ty == &kind::SMALL_FIREBALL || ty == &kind::FIREBALL {
            charge.fire = 100;
        } else {
            return None;
        }
        Some(charge)
    }
}
impl PowerBook {
    pub(crate) fn catch_shot(&self, p: &Player, e: &dyn Entity) -> bool {
        if p.on_ground()
            || !(p.is_fall_flying() || p.has_mob_effect(effect::SLOW_FALLING))
            || e.projectile_owner_uuid() == Some(p.uuid())
        {
            return false;
        }
        for c in self.running.lock().iter_mut() {
            if c.class == Archer
                && c.id == 11
                && c.pocket.charge.is_none()
                && c.pocket.fired.is_none()
                && c.owner.upgrade().is_some_and(|o| o.id() == p.id())
            {
                if let Some(payload) = Charge::from(e) {
                    c.pocket.charge = Some(payload);
                    report(p, "Storm Pocket · caught! Fire your next arrow");
                    return true;
                }
            }
        }
        false
    }
    pub(crate) fn discharge(&self, p: &Player, id: i32, target: &SharedEntity) {
        let payload = {
            let mut running = self.running.lock();
            running
                .iter_mut()
                .find(|c| c.pocket.fired == Some(id))
                .and_then(|c| c.pocket.charge.take())
        };
        let Some(charge) = payload else {
            return;
        };
        let Some(l) = LivingEntityRef::new(target) else {
            return;
        };
        match charge.secondary {
            Secondary::Glow => effect(l.living(), effect::GLOWING, 200, 0),
            Secondary::Cold => effect(l.living(), effect::SLOWNESS, 80, 3),
            Secondary::Lift => effect(l.living(), effect::LEVITATION, 100, 0),
            Secondary::Wind => push(target.as_ref(), DVec3::Y * 1.35),
            Secondary::None => {}
        }
        if let Some((contents, scale)) = charge.potion {
            apply_potion_contents(&contents, &p.get_world(), l, scale);
        }
        report(p, "Storm Pocket · payload delivered");
    }
}
impl Cast {
    pub(super) fn charge_arrow(&mut self, p: &Player, e: &SharedEntity) {
        if self.pocket.fired.is_some() || !self.owner.upgrade().is_some_and(|o| o.id() == p.id()) {
            return;
        }
        if let Some(charge) = &self.pocket.charge
            && let Some(a) = e.as_abstract_arrow()
        {
            a.set_base_damage(a.base_damage() + charge.force);
            if charge.fire > 0 {
                e.set_remaining_fire_ticks(charge.fire);
            }
            e.set_glowing_tag(true);
            self.pocket.fired = Some(e.id());
            report(p, "Storm Pocket · charged shot");
        }
    }
}
