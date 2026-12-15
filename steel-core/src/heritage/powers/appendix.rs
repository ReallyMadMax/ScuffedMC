//! One stationary passive per caster and per loaded lectern.
use super::{
    Arc, Entity, MobEffectCategory, MobEffectRef, Player, PowerBook, Weak, World, allies, effect,
    shared::report,
};
use crate::{behavior::MOB_EFFECT_BEHAVIORS, block_entity::BlockEntity};
use steel_registry::{
    blocks::block_state_ext::BlockStateExt, data_components::vanilla_components::POTION_CONTENTS,
    item_stack::ItemStack, vanilla_blocks, vanilla_items as items,
};
use steel_utils::BlockPos;

#[derive(Clone)]
pub(super) struct Appendix {
    world: Weak<World>,
    lectern: Weak<dyn BlockEntity>,
    kind: MobEffectRef,
    level: i32,
}

impl Appendix {
    fn pulse(&self) -> bool {
        let (Some(w), Some(be)) = (self.world.upgrade(), self.lectern.upgrade()) else {
            return false;
        };
        let pos = be.get_block_pos();
        if !w.is_loaded(pos)
            || !w
                .get_block_entity(pos)
                .is_some_and(|current| Arc::ptr_eq(&current, &be))
        {
            return false;
        }
        let at = pos.get_center();
        let cue = format!("fx Enchanting 19 -1 {:.2} {:.2} {:.2} 20", at.x, at.y, at.z);
        for p in allies(&w, pos.get_center(), 8.) {
            effect(p.as_ref(), self.kind, 60, self.level);
            p.send_packet(super::message(&cue));
        }
        true
    }
}

impl PowerBook {
    pub(super) fn inscribe(&self, p: &Player, w: &Arc<World>, pos: BlockPos) {
        if !p.is_within_block_interaction_range(pos)
            || !p.may_interact(w, pos)
            || w.get_block_state(pos).get_block() != &vanilla_blocks::LECTERN
        {
            report(p, "Appendix · aim at a lectern within reach");
            return;
        }
        let Some(be) = w.get_block_entity(pos) else {
            return;
        };
        let mut inv = p.inventory.lock();
        let held = inv.get_selected_item();
        let (kind, level) = if held.is_empty() {
            (effect::HASTE, 1)
        } else if held.is(&items::POTION)
            && held.count() == 1
            && let Some(rune) = held.get(POTION_CONTENTS).and_then(|contents| {
                contents.all_effects().into_iter().find(|m| {
                    m.effect().category == MobEffectCategory::Beneficial
                        && MOB_EFFECT_BEHAVIORS
                            .get_behavior(m.effect())
                            .as_instantaneous()
                            .is_none()
                })
            })
        {
            inv.set_selected_item(ItemStack::new(&items::GLASS_BOTTLE));
            (rune.effect(), rune.amplifier())
        } else {
            drop(inv);
            report(
                p,
                "Appendix · use an empty hand for Haste II or hold a lasting beneficial potion",
            );
            return;
        };
        drop(inv);
        let entry = Appendix {
            world: Arc::downgrade(w),
            lectern: Arc::downgrade(&be),
            kind,
            level,
        };
        {
            let mut links = self.appendices.lock();
            links.retain(|_, old| !old.lectern.ptr_eq(&entry.lectern));
            links.insert(p.uuid(), entry.clone());
        }
        entry.pulse();
        let name = kind
            .key
            .to_string()
            .replace("minecraft:", "")
            .replace('_', " ");
        report(
            p,
            &format!("Appendix · {name} {} · 8 block aura", level + 1),
        );
    }
    pub(super) fn pulse_lecterns(&self) {
        let links = self.appendices.lock().clone();
        for (id, link) in links {
            if !link.pulse() {
                let mut active = self.appendices.lock();
                if active
                    .get(&id)
                    .is_some_and(|current| current.lectern.ptr_eq(&link.lectern))
                {
                    active.remove(&id);
                }
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::super::LivingEntity;
    use super::*;
    use crate::{
        behavior::init_behaviors,
        entity::{init_entities, next_entity_id},
        player::ResetReason,
        test_support::{TestPlayerBuilder, fresh_test_world, insert_ready_full_chunk},
    };
    use steel_registry::data_components::PotionContents;
    use steel_registry::init_vanilla_registry;
    use steel_utils::{ChunkPos, types::UpdateFlags};
    #[test]
    fn passive_is_bound_to_the_lectern_and_follows_range() {
        init_vanilla_registry();
        init_behaviors();
        init_entities();
        let fixture = fresh_test_world("appendix");
        let w = &fixture.world;
        insert_ready_full_chunk(w, ChunkPos::new(0, 0));
        let pos = BlockPos::new(5, 65, 6);
        let spawn = |name: &str, dx: f64| {
            let p = TestPlayerBuilder::new(Arc::clone(w), name, next_entity_id()).build();
            assert!(w.add_player(Arc::clone(&p), ResetReason::InitialJoin));
            let _ = p.mark_joined_world();
            p.teleport_to(pos.get_center() + glam::DVec3::X * dx)
                .unwrap();
            p
        };
        let p = spawn("Scribe", 2.);
        let guest = spawn("Reader", 9.);
        let book = PowerBook::default();
        w.set_block(
            pos,
            vanilla_blocks::LECTERN.default_state(),
            UpdateFlags::UPDATE_ALL,
        );
        book.inscribe(&p, w, pos);
        assert!(p.has_mob_effect(effect::HASTE));
        assert!(!guest.has_mob_effect(effect::HASTE));
        guest
            .teleport_to(pos.get_center() + glam::DVec3::Z * 5.)
            .unwrap();
        book.pulse_lecterns();
        assert!(guest.has_mob_effect(effect::HASTE));
        let mut vial = ItemStack::new(&items::POTION);
        vial.set(
            POTION_CONTENTS,
            PotionContents::empty().with_effect_added(
                steel_registry::mob_effect::instance::MobEffectInstance::simple(
                    effect::SPEED,
                    600,
                    1,
                ),
            ),
        );
        p.inventory.lock().set_selected_item(vial);
        book.inscribe(&p, w, pos);
        assert!(
            p.inventory
                .lock()
                .get_selected_item()
                .is(&items::GLASS_BOTTLE)
        );
        assert_eq!(guest.mob_effect(effect::SPEED).unwrap().amplifier(), 1);
        guest.remove_mob_effect(effect::SPEED);
        w.set_block(
            pos,
            vanilla_blocks::AIR.default_state(),
            UpdateFlags::UPDATE_ALL,
        );
        w.set_block(
            pos,
            vanilla_blocks::LECTERN.default_state(),
            UpdateFlags::UPDATE_ALL,
        );
        book.pulse_lecterns();
        assert!(book.appendices.lock().is_empty());
        assert!(!guest.has_mob_effect(effect::SPEED));
    }
}
