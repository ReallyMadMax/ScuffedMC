//! Short-lived doubles, spectral eyes and spell imprints.
mod eyes;
mod flock;
use super::shared::{mark, report};
use super::{
    Arc, Archer, Assassin, Cast, DVec3, Entity, LivingEntity, Mage, Player, PowerBook, SECOND,
    Survival, Tree, Weak, World, effect, hit, nearby, techniques,
};
use crate::entity::{ENTITIES, RemovalReason};
use std::sync::atomic::Ordering;
use steel_protocol::packets::game::CSetCamera;
use steel_registry::{
    blocks::block_state_ext::BlockStateExt, entity_type::EntityTypeRef,
    vanilla_block_tags::BlockTag, vanilla_blocks as blocks, vanilla_entities as mobs,
};
use steel_utils::BlockPos;

pub(super) const fn seconds(tree: Tree, id: u8) -> Option<u64> {
    Some(match (tree, id) {
        (Archer, 13 | 15 | 16 | 19 | 20) => 30,
        (Archer, 14 | 18 | 22) => 30,
        (Archer, 21) => 8,
        (Mage, 0 | 2 | 10) => 20,
        (Assassin, 13 | 19) => 12,
        (Assassin, 15 | 20) => 30,
        (Survival, 15) => 60,
        _ => return None,
    })
}

#[derive(Default)]
pub(super) struct Echoes {
    cargo: Option<super::caravan::Cargo>,
    panniers: Vec<(super::landmarks::Landmark, DVec3)>,
    sight: eyes::Sight,
    flock: flock::Flock,
    bodies: Vec<Weak<dyn Entity>>,
    was_crouching: bool,
    camera: Option<Weak<Player>>,
    index: usize,
    charges: usize,
    spell: Option<super::reactions::Spell>,
    tapped: bool,
    last_tap: Option<u64>,
}
impl Drop for Echoes {
    fn drop(&mut self) {
        self.release();
        for e in self.bodies.iter().filter_map(Weak::upgrade) {
            if !e.is_removed() {
                e.set_removed(RemovalReason::Discarded);
            }
        }
    }
}
impl Echoes {
    fn release(&mut self) {
        if let Some(p) = self.camera.take().and_then(|v| v.upgrade()) {
            p.send_packet(super::message("eye 0"));
            p.send_packet(CSetCamera { camera_id: p.id() });
        }
    }
    pub(super) fn form(&mut self, w: &Arc<World>, p: &Player, kind: EntityTypeRef) {
        for previous in self.bodies.drain(..).filter_map(|weak| weak.upgrade()) {
            previous.set_removed(RemovalReason::Discarded);
        }
        self.create_body(w, p.position(), kind, false, Some(p.id()));
    }
    pub(super) fn follow_form(&self, p: &Player) {
        if let Some(body) = self.bodies.first().and_then(Weak::upgrade) {
            if let Err(err) = body.try_set_position(p.position()) {
                log::debug!("Shape follow cancelled: {err}");
            }
            body.set_rotation(p.rotation());
        }
    }
    pub(super) fn decoy(
        &mut self,
        w: &Arc<World>,
        at: DVec3,
        kind: EntityTypeRef,
    ) -> Option<super::SharedEntity> {
        let index = self.bodies.len();
        self.body(w, at, kind, true);
        let body = self.bodies.get(index)?.upgrade()?;
        body.set_invulnerable(false);
        Some(body)
    }
    pub(super) fn body(&mut self, w: &Arc<World>, at: DVec3, kind: EntityTypeRef, glow: bool) {
        self.create_body(w, at, kind, glow, None);
    }
    fn create_body(
        &mut self,
        w: &Arc<World>,
        at: DVec3,
        kind: EntityTypeRef,
        glow: bool,
        wearer: Option<i32>,
    ) {
        let Some(e) = ENTITIES.create(kind, at, Arc::downgrade(w)) else {
            return;
        };
        if let Some(m) = e.as_mob() {
            m.set_no_ai(true);
            m.set_can_pick_up_loot(false);
        }
        e.base().temporary_summon.store(true, Ordering::Relaxed);
        if let Some(id) = wearer {
            e.base().disguise_wearer.get_or_init(|| id);
        }
        e.set_invulnerable(true);
        e.set_no_gravity(true);
        e.set_silent(true);
        e.set_glowing_tag(glow);
        let weak = Arc::downgrade(&e);
        if w.try_add_entity(e).is_ok() {
            self.bodies.push(weak);
        }
    }
}
impl PowerBook {
    pub(crate) fn tap_spell(&self, p: &Player, w: &Arc<World>, pos: BlockPos) -> bool {
        if let Some(cast) = self.running.lock().iter_mut().find(|c| {
            c.class == Mage
                && matches!(c.id, 0 | 10)
                && c.owner.upgrade().is_some_and(|o| o.id() == p.id())
                && c.level
                    .upgrade()
                    .is_some_and(|world| Arc::ptr_eq(&world, w))
                && BlockPos::from(c.end + c.aim * 0.1) == pos
        }) {
            // Vanilla repeats held use every few ticks. A short quiet gap
            // distinguishes a deliberate second tap from holding the wand.
            if cast
                .echoes
                .last_tap
                .is_none_or(|age| cast.age.saturating_sub(age) >= 6)
            {
                cast.echoes.tapped = true;
            }
            cast.echoes.last_tap = Some(cast.age);
            return true;
        }
        false
    }

    pub(crate) fn remember(&self, p: &Player, kind: EntityTypeRef) {
        let mut faces = self.faces.lock();
        let known = faces.entry(p.uuid()).or_default();
        known.retain(|k| *k != kind);
        known.insert(0, kind);
        known.truncate(2);
    }
}
impl Cast {
    pub(super) fn echoes(&mut self, p: &Arc<Player>, w: &Arc<World>, book: &PowerBook) {
        let echo = &mut self.echoes;
        let here = p.position();
        let start = self.age == 0;
        let pressed = p.is_crouching() && !echo.was_crouching;
        echo.was_crouching = p.is_crouching();
        match (self.class, self.id) {
            (Archer, 13 | 15 | 16 | 19 | 20) => self.eye_tick(p, w, pressed),
            (Archer, 14) => self.flockcaller(p, w),
            (Archer, 18 | 22) => self.skyhook(p, w),
            (Archer, 21) => self.raptor(p, w),
            (Mage, 0 | 2 | 10) => {
                let pos = BlockPos::from(self.end + self.aim * 0.1);
                if start {
                    let block = w.get_block_state(pos).get_block();
                    if (self.id == 2 && block != &blocks::REDSTONE_LAMP)
                        || (self.id == 10 && !block.has_tag(&BlockTag::CAMPFIRES))
                        || block == &blocks::AIR
                    {
                        report(p, "Aim at the required block to store the spell.");
                        self.duration = 0;
                        return;
                    }
                    echo.charges = if self.id == 10 { 2 } else { 1 };
                    echo.spell = book.spells.lock().get(&p.uuid()).cloned();
                    if echo.spell.is_none() {
                        report(p, "Cast a spell first, then store it here");
                        self.duration = 0;
                        return;
                    }
                    report(
                        p,
                        if self.id == 2 {
                            "Relay · spell repeats in one second"
                        } else {
                            "Spell stored · tap with a stick or blaze rod, or crouch"
                        },
                    );
                }
                if self.age.is_multiple_of(10) {
                    mark(p, pos);
                }
                if self.id == 2 && self.age == SECOND
                    || self.id != 2 && ((pressed && !start) || std::mem::take(&mut echo.tapped))
                {
                    if w.get_block_state(pos).is_air() {
                        self.duration = self.age;
                        return;
                    }
                    echo.tapped = false;
                    let Some(spell) = echo.spell.clone() else {
                        return;
                    };
                    self.replays.push(spell.at(self.end, self.age));
                    super::embers::trace(w, 4, self.end, self.end + DVec3::Y, 1.);
                    echo.charges = echo.charges.saturating_sub(1);
                    if echo.charges == 0 {
                        self.duration = self.age;
                    }
                }
            }
            (Assassin, 13 | 19) => {
                if start {
                    echo.body(w, here, &mobs::WITHER_SKELETON, true);
                    if self.id == 19 {
                        echo.body(w, here + DVec3::X * 2., &mobs::WITHER_SKELETON, true);
                    }
                }
                let count = if self.id == 19 { 2 } else { 1 };
                if pressed
                    && !start
                    && let Some(body) = echo.bodies.get(echo.index % count).and_then(Weak::upgrade)
                    && techniques::blink(p, body.position())
                {
                    echo.index += 1;
                    if echo.bodies.len() < 2 * count {
                        let previous = body.position();
                        if let Err(err) = body.try_set_position(previous + DVec3::Z * 1.35) {
                            log::debug!("Decoy step failed: {err}");
                        }
                        echo.body(w, here, &mobs::WITHER_SKELETON, true);
                        if count == 2 {
                            echo.body(w, here - DVec3::X * 2., &mobs::WITHER_SKELETON, true);
                        }
                    } else if let Err(err) = body.try_set_position(here) {
                        log::debug!("Body Double move failed: {err}");
                    }
                }
                if self.age.is_multiple_of(5) {
                    for enemy in nearby(w, here, 24.) {
                        if let Some(m) = enemy.as_mob()
                            && let Some(closest) = echo
                                .bodies
                                .iter()
                                .filter_map(Weak::upgrade)
                                .filter(|b| b.position().distance_squared(enemy.position()) < 256.)
                                .min_by(|a, b| {
                                    a.position()
                                        .distance_squared(enemy.position())
                                        .total_cmp(&b.position().distance_squared(enemy.position()))
                                })
                        {
                            m.set_target(Some(&closest));
                        }
                    }
                }
            }
            (Assassin, 15 | 20) => {
                if start || self.id == 20 && pressed {
                    let known = book.faces.lock();
                    let Some(faces) = known.get(&p.uuid()).filter(|f| !f.is_empty()) else {
                        report(p, "Defeat a hostile mob first to borrow its face.");
                        self.duration = 0;
                        return;
                    };
                    if !start {
                        echo.index = (echo.index + 1) % faces.len();
                    }
                    let kind = faces[echo.index];
                    let count = faces.len();
                    drop(known);
                    for previous in echo.bodies.drain(..).filter_map(|weak| weak.upgrade()) {
                        previous.set_removed(RemovalReason::Discarded);
                    }
                    echo.create_body(w, here, kind, false, Some(p.id()));
                    if self.id == 20 {
                        report(
                            p,
                            &format!(
                                "Mask Maker · face {}/{} · crouch to cycle",
                                echo.index + 1,
                                count
                            ),
                        );
                    }
                }
                if let Some(body) = echo.bodies.first().and_then(Weak::upgrade) {
                    if !self.events.is_empty() {
                        self.duration = self.age;
                        p.remove_mob_effect(effect::INVISIBILITY);
                        return;
                    }
                    let _ = body.try_set_position(here);
                    body.set_rotation(p.rotation());
                    if self.age.is_multiple_of(5) {
                        effect(p.as_ref(), effect::INVISIBILITY, 10, 0);
                        for e in nearby(w, here, 20.) {
                            if e.entity_type() == body.entity_type()
                                && let Some(m) = e.as_mob()
                                && m.target().is_some_and(|t| t.id() == p.id())
                            {
                                m.set_target(None);
                            }
                        }
                    }
                }
            }
            (Survival, 15) => {
                if start {
                    let origin = p.block_position();
                    let pack = book.camp_at(p, 0).filter(|(world, at)| {
                        world.ptr_eq(&Arc::downgrade(w)) && at.distance_squared(here) <= 4.
                    });
                    if let Some((_, at)) = pack {
                        match super::caravan::Cargo::pack(p, w, BlockPos::from(at)) {
                            Ok(cargo) if cargo.len() > 0 => echo.cargo = Some(cargo),
                            Err(reason) => {
                                report(p, reason);
                                self.duration = 0;
                                return;
                            }
                            _ => {}
                        }
                    }
                    let count = if let Some(cargo) = &echo.cargo {
                        report(
                            p,
                            &format!(
                                "Caravan · {} blocks linked. Crouch on clear ground to move camp",
                                cargo.len()
                            ),
                        );
                        3
                    } else {
                        report(
                            p,
                            "Caravan · empty. Crouch for shelter or use Waymark before casting to move a camp",
                        );
                        1
                    };
                    for i in 1..=count {
                        echo.body(w, here - DVec3::Z * (f64::from(i) * 2.), &mobs::LLAMA, true);
                    }
                    if echo.bodies.is_empty() {
                        self.duration = 0;
                        return;
                    }
                    if echo.cargo.is_some() {
                        // Display-only luggage cannot accept items that would vanish on timeout.
                        let packs = [&blocks::BARREL, &blocks::CRAFTING_TABLE, &blocks::HAY_BLOCK];
                        for (animal, block) in
                            echo.bodies.iter().filter_map(Weak::upgrade).zip(packs)
                        {
                            let mut pack = super::landmarks::Landmark::default();
                            let at = animal.position();
                            pack.part(
                                w,
                                at + DVec3::new(-0.34, 1.28, -0.34),
                                block,
                                glam::Vec3::splat(0.68),
                            );
                            echo.panniers.push((pack, at));
                        }
                    }
                    super::campcraft::cue(w, "caravan", origin.get_center(), here, 48.);
                }
                if echo.charges != 0 {
                    return;
                }
                let mut target = here;
                for llama in echo
                    .bodies
                    .iter()
                    .filter_map(Weak::upgrade)
                    .filter(|e| !e.is_removed())
                {
                    let delta = target - llama.position();
                    if delta.length() > 2.5 {
                        llama.set_rotation(((-delta.x).atan2(delta.z).to_degrees() as f32, 0.));
                        let _ =
                            llama.try_set_position(llama.position() + delta.clamp_length_max(0.5));
                    }
                    target = llama.position();
                }
                for ((pack, at), owner) in echo.panniers.iter_mut().zip(&echo.bodies) {
                    if let Some(animal) = owner.upgrade()
                        && animal.position() != *at
                    {
                        pack.shift(animal.position() - *at);
                        *at = animal.position();
                    }
                }
                if pressed && !start {
                    let Some(lead) =
                        echo.bodies.first().and_then(Weak::upgrade).filter(|e| {
                            !e.is_removed() && e.position().distance_squared(here) < 16.
                        })
                    else {
                        report(p, "Caravan · wait for your llamas to catch up");
                        return;
                    };
                    let at = if let Some(cargo) = &echo.cargo {
                        if let Err(reason) = cargo.land(p, w, p.block_position()) {
                            report(p, reason);
                            return;
                        }
                        report(p, &format!("Caravan · moved {} camp blocks", cargo.len()));
                        book.forget_carried_camp(p, w, cargo.origin);
                        here
                    } else {
                        self.landmark.shelter(w, lead.position(), false);
                        lead.position()
                    };
                    super::campcraft::cue(w, "caravan", at, lead.position(), 48.);
                    echo.panniers.clear();
                    book.mark_camp(p, w, at);
                    echo.charges = 1;
                }
            }
            _ => {}
        }
    }
}

impl Cast {
    pub(super) fn ride_sky(&mut self, p: &Arc<Player>, w: &Arc<World>) {
        if self.age == 0 && !p.is_passenger() {
            self.echoes
                .body(w, p.position() + DVec3::Y, &mobs::PHANTOM, true);
            if let Some(mount) = self.echoes.bodies.first().and_then(Weak::upgrade) {
                p.start_riding(&mount);
            }
        }
        let Some(mount) = self.echoes.bodies.first().and_then(Weak::upgrade) else {
            return;
        };
        if mount.is_removed() || !p.vehicle().is_some_and(|v| v.id() == mount.id()) {
            if !mount.is_removed() {
                mount.set_removed(RemovalReason::Discarded);
            }
            return;
        }
        mount.clear_fire();
        let delta = if self.age < 12 {
            DVec3::Y * 0.25
        } else {
            p.look_angle() * 0.6
        };
        let dest = mount.position() + delta;
        if w.is_loaded(BlockPos::from(dest))
            && dest.y < f64::from(w.get_max_y())
            && mount.is_free(delta)
            && p.is_free(delta)
        {
            let _ = mount.try_set_position(dest);
            mount.set_rotation(p.rotation());
        }
        if self.age.is_multiple_of(10) {
            effect(p.as_ref(), effect::SLOW_FALLING, 100, 0);
        }
    }
}

impl Echoes {
    pub(super) fn guide(
        &mut self,
        w: &Arc<World>,
        from: DVec3,
        to: DVec3,
        kind: EntityTypeRef,
        speed: f64,
    ) -> Option<DVec3> {
        if self.bodies.is_empty() {
            self.body(w, from, kind, true);
        }
        let body = self.bodies.first()?.upgrade()?;
        let delta = to - body.position();
        if delta.with_y(0.).length_squared() > 0.01 {
            body.set_rotation(((-delta.x).atan2(delta.z).to_degrees() as f32, 0.));
        }
        let next = body.position() + delta.clamp_length_max(speed);
        body.try_set_position(next).ok()?;
        Some(next)
    }
}

impl PowerBook {
    /// Preserve the existing animals, including carried items and equipment.
    pub(super) fn recall_train(&self, p: &Player, w: &Arc<World>) {
        use crate::{entity::aabb_contains_any_liquid, world::ServerLevelAccessor as _};
        use steel_utils::{Direction, WorldAabb};
        let Some((world, home)) = self.camp_at(p, 0) else {
            report(p, "Pack Train · mark a campsite first");
            return;
        };
        if !world.ptr_eq(&Arc::downgrade(w)) || !w.is_loaded(BlockPos::from(home)) {
            report(p, "Pack Train · camp must be loaded in this dimension");
            return;
        }
        let mut mounts =
            w.get_entities_in_aabb_matching(&WorldAabb::of_size(home, 256., 128., 256.), |e| {
                e.as_abstract_horse().is_some_and(|m| {
                    m.is_tamed()
                        && m.owner_reference()
                            .is_some_and(|owner| owner.uuid() == p.uuid())
                })
            });
        let caravan = |c: &Cast| {
            c.class == Survival
                && c.id == 15
                && c.owner.upgrade().is_some_and(|owner| owner.id() == p.id())
                && c.level.ptr_eq(&world)
        };
        if let Some(c) = self.running.lock().iter().find(|c| caravan(c)) {
            mounts.extend(c.echoes.bodies.iter().filter_map(Weak::upgrade));
        }
        let mut count = 0;
        let mut occupied = Vec::new();
        for animal in mounts {
            if !animal.is_alive()
                || animal.is_vehicle()
                || animal.is_passenger()
                || animal.as_leashable().is_some_and(|m| m.is_leashed())
                || animal.position().distance_squared(home) < 16.
            {
                continue;
            }
            let Some(at) = (0..16).find_map(|i| {
                let angle = std::f64::consts::TAU * f64::from(i % 8) / 8.;
                let at = home
                    + DVec3::new(angle.cos(), 0., angle.sin()) * (if i < 8 { 2. } else { 3.8 });
                let floor = BlockPos::from(at).below();
                let bounds = animal.bounding_box().translate(at - animal.position());
                (w.is_loaded(floor)
                    && p.may_interact(w, floor)
                    && w.world_border_snapshot().is_within_bounds(bounds)
                    && w.get_block_state(floor)
                        .is_face_sturdy_at(floor, Direction::Up)
                    && w.no_collision(bounds)
                    && !aabb_contains_any_liquid(w.as_ref(), bounds)
                    && occupied.iter().all(|prev| !bounds.intersects(*prev))
                    && w.get_entities_in_aabb_matching(&bounds, |e| {
                        e.is_living_entity() && e.id() != animal.id()
                    })
                    .is_empty())
                .then_some(at)
            }) else {
                continue;
            };
            if animal.try_set_position(at).is_err() {
                continue;
            }
            animal.set_velocity(DVec3::ZERO);
            animal.reset_fall_distance();
            occupied.push(animal.bounding_box());
            if let Some(c) = self.running.lock().iter_mut().find(|c| {
                caravan(c)
                    && c.echoes
                        .bodies
                        .iter()
                        .filter_map(Weak::upgrade)
                        .any(|e| e.id() == animal.id())
            }) {
                c.echoes.charges = 1;
            }
            super::campcraft::cue(w, "train", at, home, 48.);
            count += 1;
            if count == 8 {
                break;
            }
        }
        let noun = if count == 1 { "animal" } else { "animals" };
        report(p, &format!("Pack Train · {count} {noun} returned to camp"));
    }
}

#[test]
fn pack_train_returns_only_owned_animals_and_preserves_cargo() {
    use crate::{
        behavior::init_behaviors,
        entity::{SharedEntity, init_entities, next_entity_id},
        inventory::container::Container,
        player::ResetReason,
        test_support::{TestPlayerBuilder, fresh_test_world, insert_ready_full_chunk},
    };
    use steel_registry::{init_vanilla_registry, item_stack::ItemStack, vanilla_items};
    use steel_utils::{ChunkPos, types::UpdateFlags};
    init_vanilla_registry();
    init_behaviors();
    init_entities();
    let fixture = fresh_test_world("pack_train");
    let w = &fixture.world;
    insert_ready_full_chunk(w, ChunkPos::new(0, 0));
    let p = TestPlayerBuilder::new(Arc::clone(w), "Driver", next_entity_id()).build();
    assert!(w.add_player(Arc::clone(&p), ResetReason::InitialJoin));
    let _ = p.mark_joined_world();
    let home = DVec3::new(9.5, 65., 9.5);
    let old = DVec3::new(2.5, 65., 2.5);
    let book = PowerBook::default();
    p.teleport_to(old + DVec3::X * 2.).unwrap();
    book.mark_camp(&p, w, home);
    let owned = ENTITIES
        .create(&mobs::LLAMA, old, Arc::downgrade(w))
        .unwrap();
    let wild = ENTITIES
        .create(&mobs::LLAMA, old + DVec3::Z * 2., Arc::downgrade(w))
        .unwrap();
    w.try_add_entity(Arc::clone(&owned)).unwrap();
    w.try_add_entity(Arc::clone(&wild)).unwrap();
    let owner: SharedEntity = p.clone();
    owned.as_llama().unwrap().set_strength(3);
    let pack = owned.as_abstract_chested_horse().unwrap();
    pack.set_owner(Some(&owner));
    pack.set_tamed(true);
    pack.set_chest(true);
    pack.create_inventory();
    pack.inventory()
        .lock()
        .set_item(0, ItemStack::with_count(&vanilla_items::DIAMOND, 7));
    book.recall_train(&p, w);
    assert_eq!(owned.position(), old);
    for x in -4..=4 {
        for z in -4..=4 {
            w.set_block(
                BlockPos::from(home).offset(x, -1, z),
                blocks::STONE.default_state(),
                UpdateFlags::UPDATE_NONE,
            );
        }
    }
    book.recall_train(&p, w);
    assert!(owned.position().distance(home) < 4.);
    assert_eq!(wild.position(), old + DVec3::Z * 2.);
    let inventory = pack.inventory();
    let inv = inventory.lock();
    assert_eq!(inv.get_item(0).count(), 7);
    assert!(inv.get_item(0).is(&vanilla_items::DIAMOND));
}
