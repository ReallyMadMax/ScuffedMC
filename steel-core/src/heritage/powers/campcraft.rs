//! Camp utilities anchored to a fire, a pitched tent or a carried compass.
use super::{
    Arc, Cast, DVec3, Entity, Player, PowerBook, SECOND, Survival, SyncMutex, Weak, World, allies,
    message, nearby, shared::report, travel::Point,
};
use steel_registry::{
    blocks::{block_state_ext::BlockStateExt, properties::BlockStateProperties as Props},
    data_components::{
        components::{GlobalPos, LodestoneTracker},
        vanilla_components::LODESTONE_TRACKER,
    },
    sound_events,
    vanilla_block_tags::BlockTag,
    vanilla_items as items,
};
use steel_utils::BlockPos;

pub(super) struct Guest {
    pub(super) tent: Weak<SyncMutex<f32>>,
    pub(super) point: Point,
}

pub(super) fn lit(w: &World, at: BlockPos) -> bool {
    if !w.is_loaded(at) {
        return false;
    }
    let state = w.get_block_state(at);
    state.get_block().has_tag(&BlockTag::CAMPFIRES) && state.get_value(&Props::LIT)
}

pub(super) fn cue(w: &World, kind: &str, at: DVec3, to: DVec3, r: f64) {
    let packet = format!(
        "camp {kind} {:.2} {:.2} {:.2} {:.2} {:.2} {:.2}",
        at.x, at.y, at.z, to.x, to.y, to.z
    );
    for player in allies(w, at, r) {
        player.send_packet(message(&packet));
    }
}

fn pin(p: &Player, w: &World) -> bool {
    let mut inv = p.inventory.lock();
    let hand = inv.get_selected_item().is(&items::COMPASS);
    let mut compass = if hand {
        inv.get_selected_item()
    } else {
        inv.get_offhand_item()
    }
    .clone();
    if !compass.is(&items::COMPASS) || compass.count() != 1 {
        return false;
    }
    compass.set(
        LODESTONE_TRACKER,
        LodestoneTracker::new(
            Some(GlobalPos::new(w.key.clone(), p.block_position())),
            false,
        ),
    );
    if hand {
        inv.set_selected_item(compass);
    } else {
        inv.set_offhand_item(compass);
    }
    true
}

impl Cast {
    pub(super) fn prepare_camp(
        &mut self,
        p: &Player,
        w: &Arc<World>,
        book: &PowerBook,
        at: BlockPos,
        miss: bool,
    ) -> bool {
        match self.id {
            4 | 13 | 20 => {
                if miss || !lit(w, at) || !p.may_interact(w, at) {
                    report(p, "Aim at a lit campfire within 14 blocks");
                    return false;
                }
                self.anchor = Some(at.get_center());
            }
            16 => {
                let running = book.running.lock();
                let Some(tent) = running.iter().find(|c| {
                    c.class == Survival
                        && c.id == 0
                        && c.owner.ptr_eq(&self.owner)
                        && c.level.ptr_eq(&self.level)
                        && c.end.distance_squared(p.position()) <= 16.
                }) else {
                    report(p, "Camp Host · stand inside your pitched Bedroll tent");
                    return false;
                };
                self.anchor = Some(tent.end);
                self.tent = Arc::downgrade(&tent.power);
            }
            _ => {}
        }
        true
    }
    pub(super) fn campsite(&mut self, p: &Arc<Player>, w: &Arc<World>, book: &PowerBook) {
        if self.id == 2 {
            if self.age == 0 {
                book.mark_camp(p, w, p.position());
                if pin(p, w) {
                    report(p, "Waymark · compass now points to camp");
                    w.play_block_sound(
                        &sound_events::ITEM_LODESTONE_COMPASS_LOCK,
                        p.block_position(),
                        1.,
                        1.,
                        None,
                    );
                } else {
                    report(
                        p,
                        "Waymark · saved camp. Hold one compass to bind its needle",
                    );
                }
                cue(w, "pin", p.position(), p.position(), 32.);
            }
            return;
        }
        let Some(at) = self.anchor else {
            return;
        };
        if self.id == 16 {
            if self.tent.strong_count() == 0 {
                self.duration = self.age;
                return;
            }
            if self.age.is_multiple_of(4) {
                for a in allies(w, at, 3.) {
                    if a.id() == p.id() {
                        continue;
                    }
                    if !self.seen.contains(&a.id()) {
                        if a.is_crouching() {
                            self.seen.push(a.id());
                            book.guests.lock().insert(
                                a.uuid(),
                                Guest {
                                    tent: self.tent.clone(),
                                    point: (Arc::downgrade(w), at),
                                },
                            );
                            report(&a, "Camp Host · Homeward returns here until the tent folds");
                            cue(w, "pin", a.position(), at, 32.);
                        } else if self.age.is_multiple_of(2 * SECOND) {
                            report(
                                &a,
                                "Camp Host · crouch in the tent to set a temporary return",
                            );
                        }
                    }
                }
                if self.age == 0 {
                    report(p, "Camp Host · guests can crouch inside to bind Homeward");
                }
            }
            return;
        }
        if !self.age.is_multiple_of(SECOND) {
            return;
        }
        let pos = BlockPos::from(at);
        if !lit(w, pos) {
            report(p, "Campfire out · signal ended");
            self.duration = self.age;
            return;
        }
        if self.id == 4 {
            cue(w, "signal", at, at, 192.);
            if self.age == 0 {
                report(p, "Smoke Signal · visible for 60s within 192 blocks");
            }
            return;
        }
        let mobs = nearby(w, at, 24.)
            .into_iter()
            .filter(|m| m.is_enemy() || m.is_monster())
            .collect::<Vec<_>>();
        let new = mobs.iter().find(|m| !self.seen.contains(&m.id()));
        if let Some(mob) = new {
            let delta = mob.position() - at;
            let dir = ["S", "SE", "E", "NE", "N", "NW", "W", "SW"][((delta.x.atan2(delta.z)
                / std::f64::consts::FRAC_PI_4)
                .round() as i32)
                .rem_euclid(8)
                as usize];
            let alert = format!(
                "Night Watch · {} hostile · {dir} {:.0} blocks from camp",
                mobs.len(),
                delta.length()
            );
            report(p, &alert);
            for a in allies(w, at, 24.) {
                if a.id() != p.id() {
                    report(&a, &alert);
                }
            }
            cue(w, "watch", at, mob.position() + DVec3::Y, 48.);
        } else if self.age == 0 {
            report(
                p,
                "Night Watch · guarding 24 blocks around this fire for 60s",
            );
        }
        self.seen = mobs.iter().map(|m| m.id()).collect();
    }
}

const BEDROLL: &str = "ancestry_bedroll";
fn packed(stack: &steel_registry::item_stack::ItemStack) -> bool {
    use steel_registry::data_components::vanilla_components::CUSTOM_DATA;
    (stack.is(&items::CAMPFIRE) || stack.is(&items::SOUL_CAMPFIRE))
        && stack
            .get(CUSTOM_DATA)
            .is_some_and(|data| data.as_compound().int(BEDROLL) == Some(1))
}
impl PowerBook {
    pub(super) fn pack_bedroll(&self, p: &Player, w: &Arc<World>) -> bool {
        use simdnbt::owned::NbtCompound;
        use steel_registry::data_components::{CustomData, vanilla_components::CUSTOM_NAME};
        let mut inv = p.inventory.lock();
        let held = inv.get_selected_item();
        if !(held.is(&items::CAMPFIRE) || held.is(&items::SOUL_CAMPFIRE)) || packed(held) {
            drop(inv);
            report(
                p,
                "Bedroll · hold a campfire to pack it, then place the Bedroll",
            );
            return false;
        }
        let mut roll = held.copy_with_count(1);
        let mut data = NbtCompound::new();
        data.insert(BEDROLL, 1);
        let Some(tag) = CustomData::try_from_compound(data) else {
            return false;
        };
        roll.set_custom_data(&tag);
        if !roll.has(CUSTOM_NAME) {
            roll.set(
                CUSTOM_NAME,
                text_components::TextComponent::plain("Bedroll"),
            );
        }
        if held.count() == 1 {
            inv.set_selected_item(roll);
            drop(inv);
        } else {
            inv.with_selected_item_mut(|s| s.shrink(1));
            drop(inv);
            super::field::give(p, w, roll);
        }
        report(p, "Bedroll · place the packed campfire to pitch your tent");
        true
    }

    pub(crate) fn pitch(
        &self,
        p: &Player,
        w: &Arc<World>,
        at: BlockPos,
        item: &steel_registry::item_stack::ItemStack,
    ) {
        if !packed(item)
            || !w
                .get_block_state(at)
                .get_block()
                .has_tag(&BlockTag::CAMPFIRES)
        {
            return;
        }
        let Some(owner) = w.players.get_by_entity_id(p.id()) else {
            return;
        };
        let mut tent = Cast::new(&owner, w, Survival, 0, 60 * SECOND);
        tent.anchor = Some(at.get_center());
        let center = at.get_center() - DVec3::new(1., 0.5, 0.5);
        tent.end = center;
        tent.landmark.shelter(w, center, false);
        self.mark_camp(p, w, center);
        cue(w, "pin", center, center, 48.);
        report(
            p,
            "Bedroll · crouch at the bed to rest or at the pot with four raw portions",
        );
        let mut active = self.running.lock();
        active.retain(|c| !(c.class == Survival && c.id == 0 && c.owner.ptr_eq(&tent.owner)));
        active.push(tent);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        behavior::init_behaviors,
        entity::{init_entities, next_entity_id},
        player::ResetReason,
        test_support::{TestPlayerBuilder, fresh_test_world, insert_ready_full_chunk},
    };
    use steel_registry::{init_vanilla_registry, item_stack::ItemStack, vanilla_blocks as b};
    use steel_utils::{ChunkPos, types::UpdateFlags};

    #[test]
    fn only_followers_on_the_leaves_get_tailwind_and_hearth_expires_on_dawn() {
        use super::super::{LivingEntity, effect};
        init_vanilla_registry();
        init_behaviors();
        init_entities();
        let fixture = fresh_test_world("tailwind_meal");
        let w = &fixture.world;
        insert_ready_full_chunk(w, ChunkPos::new(0, 0));
        let at = DVec3::new(7.5, 65., 7.5);
        let add = |name, loc| {
            let p = TestPlayerBuilder::new(Arc::clone(w), name, next_entity_id()).build();
            assert!(w.add_player(Arc::clone(&p), ResetReason::InitialJoin));
            let _ = p.mark_joined_world();
            p.teleport_to(loc).unwrap();
            p
        };
        let p = add("Leader", at);
        let a = add("Guest", at + DVec3::X);
        let b = add("Bystander", at + DVec3::X * 5.);
        let book = PowerBook::default();
        let mut wind = Cast::new(&p, w, Survival, 17, 300);
        p.set_on_ground(false);
        wind.field(&p, w, &book);
        assert!(!p.has_mob_effect(effect::SPEED));
        assert_eq!(a.mob_effect(effect::SPEED).unwrap().amplifier(), 2);
        assert!(!b.has_mob_effect(effect::SPEED));
        let fire = BlockPos::from(at).north();
        let clock = &steel_registry::vanilla_world_clocks::OVERWORLD;
        w.set_clock_total_ticks(clock, 16700).unwrap();
        w.set_block(fire, b::CAMPFIRE.default_state(), UpdateFlags::UPDATE_ALL);
        let mut hearth = Cast::new(&p, w, Survival, 13, 240);
        assert!(hearth.prepare_camp(&p, w, &book, fire, false));
        hearth.hearth(&p, w);
        book.running.lock().push(hearth);
        assert!(!a.has_mob_effect(effect::ABSORPTION));
        book.share_meal(&p, w);
        assert_eq!(a.get_absorption_amount(), 20.);
        a.set_absorption_amount(6.);
        book.share_meal(&p, w);
        assert_eq!(a.get_absorption_amount(), 6.);
        book.running.lock().clear();
        w.set_clock_total_ticks(clock, 24001).unwrap();
        book.expire_meals();
        a.refresh_dirty_attributes();
        assert!(!a.has_mob_effect(effect::ABSORPTION));
        assert_eq!(a.get_absorption_amount(), 0.);
    }

    #[test]
    fn camp_compass_fire_and_guest_return_follow_their_anchors() {
        init_vanilla_registry();
        init_behaviors();
        init_entities();
        let fixture = fresh_test_world("campcraft");
        let w = &fixture.world;
        insert_ready_full_chunk(w, ChunkPos::new(0, 0));
        let at = DVec3::new(7.5, 65., 7.5);
        let add = |name, loc| {
            let p = TestPlayerBuilder::new(Arc::clone(w), name, next_entity_id()).build();
            assert!(w.add_player(Arc::clone(&p), ResetReason::InitialJoin));
            let _ = p.mark_joined_world();
            p.teleport_to(loc).unwrap();
            p
        };
        let p = add("Host", at);
        let a = add("Guest", at + DVec3::X);
        let book = PowerBook::default();
        let original = at + DVec3::Z * 6.;
        book.mark_camp(&a, w, original);
        p.inventory
            .lock()
            .set_offhand_item(ItemStack::new(&items::COMPASS));
        Cast::new(&p, w, Survival, 2, 20).campsite(&p, w, &book);
        {
            let inv = p.inventory.lock();
            let tracker = inv.get_offhand_item().get(LODESTONE_TRACKER).unwrap();
            assert!(!tracker.tracked());
            let target = tracker.target().unwrap();
            assert_eq!(target.pos(), p.block_position());
            assert_eq!(target.dimension(), &w.key);
        }
        let fire = BlockPos::from(at).north();
        let mut signal = Cast::new(&p, w, Survival, 4, 1200);
        assert!(!signal.prepare_camp(&p, w, &book, fire, false));
        w.set_block(fire, b::CAMPFIRE.default_state(), UpdateFlags::UPDATE_ALL);
        assert!(signal.prepare_camp(&p, w, &book, fire, false));
        signal.campsite(&p, w, &book);
        assert_eq!(signal.duration, 1200);
        w.set_block(fire, b::AIR.default_state(), UpdateFlags::UPDATE_ALL);
        signal.age = SECOND;
        signal.campsite(&p, w, &book);
        assert_eq!(signal.duration, SECOND);
        let mut host = Cast::new(&p, w, Survival, 16, 1200);
        assert!(!host.prepare_camp(&p, w, &book, fire, false));
        w.set_block(fire, b::CAMPFIRE.default_state(), UpdateFlags::UPDATE_ALL);
        book.pitch(&p, w, fire, &ItemStack::new(&items::CAMPFIRE));
        assert!(book.running.lock().is_empty());
        p.inventory
            .lock()
            .set_selected_item(ItemStack::new(&items::CAMPFIRE));
        assert!(book.pack_bedroll(&p, w));
        let roll = p.inventory.lock().get_selected_item().clone();
        assert!(packed(&roll));
        assert!(!book.pack_bedroll(&p, w));
        let carried = steel_registry::ItemStackTemplate::from_stack(&roll)
            .unwrap()
            .create();
        book.pitch(&p, w, fire, &carried);
        let site = fire.get_center() - DVec3::new(1., 0.5, 0.5);
        assert_eq!(book.camp_at(&p, 0).unwrap().1, site);
        assert!(host.prepare_camp(&p, w, &book, fire, false));
        host.campsite(&p, w, &book);
        assert_eq!(book.camp_at(&a, 0).unwrap().1, original);
        a.set_crouching(true);
        host.campsite(&p, w, &book);
        assert_eq!(book.camp_at(&a, 0).unwrap().1, site);
        assert_eq!(book.camp_at(&a, 1).unwrap().1, original);
        let mut tent = book.running.lock().pop().unwrap();
        w.set_block(fire, b::AIR.default_state(), UpdateFlags::UPDATE_ALL);
        tent.age = 1;
        tent.camp(&p, w, &book);
        assert_eq!(tent.duration, 1);
        drop(tent);
        assert_eq!(book.camp_at(&a, 0).unwrap().1, original);
    }
}
