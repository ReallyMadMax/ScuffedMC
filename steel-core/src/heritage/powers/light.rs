//! Linked healing and temporary sites of light. Keep endpoints in their original world.
use super::{
    Arc, Cast, Cleric, ClipBlockShape, ClipFluid, DVec3, Entity, LivingEntity, Player, PowerBook,
    SECOND, SyncMutex, Weak, World, allies, cleanse, effect, message, nearby, push, shared::report,
    techniques::blink,
};
use crate::inventory::container::Container;
use glam::Vec3;
use steel_registry::{REGISTRY, TaggedRegistryExt as _, vanilla_entity_type_tags::EntityTypeTag};
use steel_registry::{
    blocks::block_state_ext::BlockStateExt, sound_events as sounds, vanilla_block_tags::BlockTag,
    vanilla_blocks as b, vanilla_items as items,
};
use steel_utils::BlockPos;

fn radiance(w: &World, at: DVec3, kind: &str) {
    let msg = format!("light {kind} {:.2} {:.2} {:.2}", at.x, at.y, at.z);
    for viewer in allies(w, at, 48.) {
        viewer.send_packet(message(&msg));
    }
}
fn reaches(w: &World, at: DVec3, to: DVec3, storm: bool) -> bool {
    storm
        || w.clip(
            at + DVec3::Y * 0.85,
            to + DVec3::Y,
            ClipBlockShape::Collider,
            ClipFluid::None,
        )
        .miss
}

#[derive(Default)]
pub(super) struct Sunlight {
    listeners: Vec<Weak<SyncMutex<f32>>>,
    links: Vec<(i32, Weak<SyncMutex<f32>>)>,
    marks: Vec<(i32, i64)>,
}
impl Sunlight {
    fn prune(&mut self) {
        self.listeners.retain(|a| a.strong_count() > 0);
        self.links.retain(|(_, a)| a.strong_count() > 0);
        if self.listeners.is_empty() {
            self.marks.clear();
        }
    }
}
pub(super) struct Lamp {
    world: Weak<World>,
    pos: DVec3,
    fuel: Weak<SyncMutex<f32>>,
}
impl PowerBook {
    fn sunlight_link(&self, p: &Player, c: &Cast, players: &[i32]) {
        let mut map = self.sunlight.lock();
        let light = map.entry(p.uuid()).or_default();
        light.prune();
        for id in players {
            light.links.push((*id, Arc::downgrade(&c.power)));
        }
    }
    fn mark_undead(&self, p: &Player, ally: &Player) {
        let w = p.get_world();
        let mut map = self.sunlight.lock();
        let Some(light) = map.get_mut(&p.uuid()) else {
            return;
        };
        light.prune();
        if light.listeners.is_empty() {
            return;
        }
        drop(map);
        let mut marked = Vec::new();
        for e in nearby(&w, ally.position(), 16.) {
            if let Some(l) = e
                .as_living_entity()
                .filter(|l| l.is_inverted_heal_and_harm())
            {
                marked.push(e.id());
                effect(l, effect::GLOWING, 200, 0);
                radiance(&w, e.position(), "brand");
            }
        }
        if let Some(light) = self.sunlight.lock().get_mut(&p.uuid()) {
            for id in marked {
                light.marks.retain(|(old, _)| *old != id);
                light.marks.insert(0, (id, w.game_time() + 200));
            }
            light.marks.truncate(64);
        }
    }
    pub(super) fn marked_undead(&self, p: &Player, id: i32) -> bool {
        self.sunlight.lock().get(&p.uuid()).is_some_and(|s| {
            s.marks
                .iter()
                .any(|(mob, until)| *mob == id && *until > p.get_world().game_time())
        })
    }
    // Only the unused portion of a Cleric heal goes into their own lamp.
    pub(super) fn restore(&self, p: &Player, ally: &Player, amount: f32) {
        let before = ally.get_health();
        if before <= 0. || amount <= 0. {
            return;
        }
        ally.heal_from(p, amount);
        if p.id() != ally.id() && ally.get_health() > before {
            self.mark_undead(p, ally);
        }
        let spare = (amount - (ally.get_health() - before).max(0.)).max(0.);
        if spare <= 0. {
            return;
        }
        let w = p.get_world();
        let Some((fuel, pos)) = self.lamps.lock().get(&p.uuid()).and_then(|lamp| {
            if !Arc::ptr_eq(&lamp.world.upgrade()?, &w) {
                return None;
            }
            Some((lamp.fuel.upgrade()?, lamp.pos))
        }) else {
            return;
        };
        let mut charge = fuel.lock();
        let old = *charge;
        *charge = (old + spare).min(20.);
        let total = *charge;
        drop(charge);
        if total > old {
            radiance(&w, pos, "store");
            report(p, &format!("Lantern · {:.1} / 10 hearts", total / 2.));
        }
    }

    pub(super) fn lantern(&self, p: &Player) -> Option<DVec3> {
        let lamps = self.lamps.lock();
        let lamp = lamps.get(&p.uuid())?;
        (lamp
            .world
            .upgrade()
            .is_some_and(|w| Arc::ptr_eq(&w, &p.get_world()))
            && lamp.fuel.strong_count() > 0)
            .then_some(lamp.pos)
    }
    pub(crate) fn drink(&self, p: &Player) {
        for c in self.running.lock().iter_mut().filter(|c| {
            c.class == Cleric && c.id == 2 && c.owner.upgrade().is_some_and(|o| o.id() == p.id())
        }) {
            *c.power.lock() = 8.;
        }
    }
    pub(crate) fn ring_bell(&self, p: &Player, pos: BlockPos) {
        for c in self.running.lock().iter_mut().filter(|c| {
            c.class == Cleric
                && matches!(c.id, 18 | 21)
                && c.owner.upgrade().is_some_and(|o| o.id() == p.id())
                && c.path.is_empty()
        }) {
            c.end = pos.get_center();
            c.path.push(c.end);
            *c.power.lock() = 11.;
        }
    }
}

fn link(p: &Player, a: i32, b: i32, w: &World) {
    let msg = format!("hearts {} {a} {b}", p.id());
    for viewer in allies(w, p.position(), 48.) {
        viewer.send_packet(message(&msg));
    }
}
fn heal_wave(
    book: &PowerBook,
    p: &Player,
    w: &World,
    at: DVec3,
    amount: f32,
    stunned: &mut Vec<i32>,
) {
    radiance(w, at, "bell");
    for a in allies(w, at, 24.) {
        book.restore(p, &a, amount);
    }
    for e in nearby(w, at, 24.) {
        if let Some(l) = e.as_living_entity() {
            if !stunned.contains(&e.id()) {
                stunned.push(e.id());
            }
            effect(l, effect::SLOWNESS, 60, 10);
            if let Some(m) = e.as_mob() {
                m.set_target(None);
            }
        }
    }
    w.play_block_sound(
        &sounds::BLOCK_BELL_RESONATE,
        BlockPos::from(at),
        1.,
        if amount > 4. { 1. } else { 1.5 },
        None,
    );
}

impl Cast {
    pub(super) fn light(&mut self, p: &Arc<Player>, w: &Arc<World>, book: &PowerBook, now: u64) {
        if self.age >= self.duration {
            return;
        }
        let first = self.age == 0;
        let here = p.position();
        if first {
            let mut group = allies(w, here, 24.);
            group.sort_by_key(|a| {
                (
                    a.id() == p.id(),
                    !a.is_crouching(),
                    (a.position().distance_squared(here) * 100.) as u64,
                )
            });
            let Some(friend) = group.first() else {
                return;
            };
            match self.id {
                0 | 2 | 6 | 9 => {
                    if friend.id() == p.id() {
                        report(p, "Find a nearby ally first");
                        self.duration = 0;
                        return;
                    }
                    self.bound = Arc::downgrade(friend);
                    self.seen.push(friend.id());
                    self.seen.push(if self.id == 9 {
                        group.get(1).map_or(p.id(), |a| a.id())
                    } else {
                        p.id()
                    });
                    book.sunlight_link(p, self, &self.seen);
                    if self.id != 2 {
                        book.restore(p, friend, 6.);
                    }
                    if self.id == 9
                        && let Some(a) = group.get(1)
                    {
                        book.restore(p, a, 6.);
                    }
                    report(p, &format!("Linked · {}", friend.gameprofile.name()));
                    report(friend, "Linked to a Cleric");
                }
                1 => {
                    if !p.has_infinite_materials() {
                        let mut inv = p.inventory.lock();
                        let Some(slot) = (0..36).find(|&i| inv.get_item(i).is(&items::PAPER))
                        else {
                            drop(inv);
                            report(p, "Bandage · carry paper");
                            return;
                        };
                        inv.remove_item(slot, 1);
                    }
                    friend.clear_fire();
                    report(p, "Bandage · dressing applied");
                    book.restore(p, friend, 2.);
                }
                3 | 11 | 17 => {
                    self.origin = here;
                    report(p, "Walk to heal a nearby ally and leave light");
                }
                4 => {
                    if let Some(a) = group
                        .iter()
                        .find(|a| a.id() != p.id() && a.get_health() < 4.)
                    {
                        for side in [DVec3::X, -DVec3::X, DVec3::Z, -DVec3::Z] {
                            if blink(p, a.position() + side) {
                                book.restore(p, a, 8.);
                                report(p, "First Aid · reached ally");
                                break;
                            }
                        }
                    } else {
                        report(p, "First Aid · no ally below two hearts");
                    }
                }
                5 => {
                    let at = BlockPos::from(self.end + self.aim * 0.1);
                    if !w
                        .get_block_state(at)
                        .get_block()
                        .has_tag(&BlockTag::CAMPFIRES)
                    {
                        report(p, "Aim at a campfire");
                        self.duration = 0;
                        return;
                    }
                    self.end = at.get_center();
                    self.landmark
                        .trail_dot(w, self.end + DVec3::Y, &b::SEA_LANTERN);
                }
                7 => {
                    let trail = book.trails.lock().get(&p.uuid()).cloned();
                    if let Some((world, at)) = trail
                        && world.upgrade().is_some_and(|world| Arc::ptr_eq(&world, w))
                        && at.distance(here) <= 32.
                        && blink(p, at)
                    {
                        report(p, "Beacon Step · returned to trail");
                    } else {
                        report(p, "Start a Pilgrim trail within 32 blocks");
                    }
                }
                10 => {
                    for a in group {
                        a.set_ticks_frozen(0);
                        super::dispel(a.as_ref(), effect::POISON);
                    }
                }
                13 | 15 | 20 => {
                    let base = self.end;
                    self.landmark.part(
                        w,
                        base - DVec3::new(0.35, 0., 0.35),
                        &b::GILDED_BLACKSTONE,
                        Vec3::new(0.7, 0.4, 0.7),
                    );
                    self.landmark.part(
                        w,
                        base + DVec3::new(-0.55, 0.37, -0.55),
                        if self.id == 15 {
                            &b::SOUL_LANTERN
                        } else {
                            &b::LANTERN
                        },
                        Vec3::splat(1.1),
                    );
                    if self.id != 15 {
                        *self.power.lock() = 0.;
                        let old = book.lamps.lock().insert(
                            p.uuid(),
                            Lamp {
                                world: Arc::downgrade(w),
                                pos: base,
                                fuel: Arc::downgrade(&self.power),
                            },
                        );
                        if let Some(fuel) = old.and_then(|lamp| lamp.fuel.upgrade()) {
                            *fuel.lock() = 0.;
                        }
                        // Opening prayer heals the caster. Only overflow is banked.
                        book.restore(p, p, 6.);
                        if *self.power.lock() == 0. {
                            report(p, "Lantern empty · overheal with Bandage or Lifeline");
                        }
                    }
                }
                14 | 22 => {
                    {
                        let mut map = book.sunlight.lock();
                        let light = map.entry(p.uuid()).or_default();
                        light.prune();
                        light.listeners.push(Arc::downgrade(&self.power));
                    }
                    if let Some(a) = group
                        .iter()
                        .find(|a| a.id() != p.id() && a.get_health() < a.get_max_health())
                    {
                        if self.id == 14 {
                            book.sunlight_link(p, self, &[p.id(), a.id()]);
                        }
                        book.restore(p, a, 6.);
                        link(p, p.id(), a.id(), w);
                    }
                    report(p, "Heal an injured ally, then strike glowing undead");
                }
                16 => {
                    if let Some(lamp) = book
                        .lamps
                        .lock()
                        .remove(&p.uuid())
                        .and_then(|lamp| lamp.fuel.upgrade())
                    {
                        let left = std::mem::take(&mut *lamp.lock());
                        p.heal(left);
                        report(
                            p,
                            &format!("Hearthbound · reclaimed {:.1} hearts", left / 2.),
                        );
                    } else {
                        report(p, "Place a Soul Lantern first");
                    }
                }
                18 | 21 => report(p, "Ring a bell within 20 seconds"),
                19 => {
                    book.ward(friend, self, now + self.duration);
                    report(p, "Second Breath · ally protected");
                }
                _ => {}
            }
        }
        match self.id {
            0 | 2 | 6 | 9 if self.seen.len() == 2 => {
                let Some(a) = self.bound.upgrade().filter(|a| {
                    a.has_joined_world()
                        && Arc::ptr_eq(&a.get_world(), w)
                        && a.position().distance_squared(here) < 32. * 32.
                }) else {
                    return;
                };
                if self.age.is_multiple_of(5) {
                    link(p, a.id(), self.seen[1], w);
                }
                if self.id == 2 && *self.power.lock() > 0. {
                    book.restore(p, &a, 8.);
                    self.duration = self.age;
                    report(p, "Shared Cup · ally healed");
                }
                if self.id == 6
                    && let Some(next) = allies(w, a.position(), 2.)
                        .into_iter()
                        .find(|t| t.id() != a.id() && t.get_health() < t.get_max_health())
                {
                    book.restore(p, &next, 6.);
                    self.duration = self.age;
                    report(p, "Relay Heal · charge passed");
                }
            }
            3 | 11 | 17 if self.age.is_multiple_of(4) => {
                let moved = here.distance_squared(self.origin) > 0.09;
                self.origin = here;
                if moved
                    && self.path.len() < 64
                    && self
                        .path
                        .last()
                        .is_none_or(|at| at.distance_squared(here) > 0.5)
                {
                    if self.path.is_empty() || *self.power.lock() <= self.age as f32 {
                        let ally = allies(w, here, 12.)
                            .into_iter()
                            .filter(|a| a.get_health() < a.get_max_health())
                            .min_by(|a, b| a.get_health().total_cmp(&b.get_health()))
                            .unwrap_or_else(|| Arc::clone(p));
                        book.restore(p, &ally, 1.);
                        *self.power.lock() = (self.age + SECOND) as f32;
                        radiance(w, ally.position(), "heart");
                    }
                    if self.path.is_empty() {
                        book.trails
                            .lock()
                            .insert(p.uuid(), (Arc::downgrade(w), here));
                    }
                    self.path.push(here);
                    self.landmark
                        .trail_dot(w, here + DVec3::Y * 0.15, &b::OCHRE_FROGLIGHT);
                    radiance(w, here, "trail");
                }
                if self.id == 3 || self.path.is_empty() {
                    return;
                }
                if self.id == 17
                    && (!moved || !self.path.iter().any(|at| at.distance_squared(here) < 1.))
                {
                    return;
                }
                for e in nearby(w, here, if self.id == 17 { 4. } else { 32. }) {
                    if self.id == 17 {
                        if e.as_living_entity()
                            .is_some_and(|l| l.is_inverted_heal_and_harm())
                        {
                            e.ignite_for_ticks(60);
                        }
                    } else if REGISTRY
                        .entity_types
                        .is_in_tag(e.entity_type(), &EntityTypeTag::ZOMBIES)
                        && let Some(pos) = self.path.iter().min_by(|a, b| {
                            a.distance_squared(e.position())
                                .total_cmp(&b.distance_squared(e.position()))
                        })
                        && pos.distance_squared(e.position()) < 6.25
                    {
                        let away = (e.position() - *pos).with_y(0.).normalize_or(DVec3::X);
                        push(e.as_ref(), away * 0.8 + DVec3::Y * 0.2);
                        radiance(w, *pos, "repel");
                    }
                }
            }
            5 if self.age.is_multiple_of(5) => {
                if !w
                    .get_block_state(BlockPos::from(self.end))
                    .get_block()
                    .has_tag(&BlockTag::CAMPFIRES)
                {
                    self.duration = self.age;
                    return;
                }
                for a in allies(w, self.end, 3.) {
                    if !cleanse(a.as_ref()).is_empty() {
                        self.duration = self.age;
                        report(&a, "Refuge · campfire cleansed you");
                        break;
                    }
                }
            }
            12 if self.age.is_multiple_of(10) => {
                for a in allies(w, here, 32.) {
                    if a.get_health() < a.get_max_health() / 2. {
                        effect(a.as_ref(), effect::GLOWING, 15, 0);
                    }
                }
            }
            13 | 20 if self.age.is_multiple_of(SECOND) => {
                if !book
                    .lamps
                    .lock()
                    .get(&p.uuid())
                    .is_some_and(|lamp| lamp.fuel.ptr_eq(&Arc::downgrade(&self.power)))
                {
                    self.duration = self.age;
                    return;
                }
                let storm = self.id == 20 && w.is_raining();
                for a in allies(w, self.end, if storm { 24. } else { 6. }) {
                    let missing = a.get_max_health() - a.get_health();
                    if missing <= 0. || !reaches(w, self.end, a.position(), storm) {
                        continue;
                    }
                    let points = {
                        let mut fuel = self.power.lock();
                        let n = missing.min(2.).min(*fuel);
                        *fuel -= n;
                        n
                    };
                    if points <= 0. {
                        break;
                    }
                    book.restore(p, &a, points);
                    radiance(w, a.position(), "heart");
                    report(
                        p,
                        &format!("Lantern · {:.1} hearts left", *self.power.lock() / 2.),
                    );
                }
            }
            14 | 22 if *self.power.lock() > 0. => {
                *self.power.lock() = 0.;
                let links = book
                    .sunlight
                    .lock()
                    .get_mut(&p.uuid())
                    .map(|s| {
                        s.prune();
                        s.links.iter().map(|(id, _)| *id).collect::<Vec<_>>()
                    })
                    .unwrap_or_default();
                for a in allies(w, here, if self.id == 14 { 32. } else { 16. }) {
                    if self.id == 14 {
                        if !links.contains(&a.id()) {
                            continue;
                        }
                        book.restore(p, &a, 4.);
                    } else {
                        cleanse(a.as_ref());
                    }
                    radiance(w, a.position(), "heart");
                }
                report(
                    p,
                    if self.id == 14 {
                        "Sun Brand · healing pulse"
                    } else {
                        "Sunburst · allies cleansed"
                    },
                );
            }
            15 => {
                if *self.power.lock() > 0. {
                    self.duration = self.age;
                    return;
                }
                for a in allies(w, self.end, 5.) {
                    book.ward(&a, self, now + 2);
                }
            }
            18 | 21 if !self.path.is_empty() => {
                let ticks = *self.power.lock();
                if ticks == 11. || (ticks == 1. && self.id == 21) {
                    let first = ticks == 11.;
                    heal_wave(
                        book,
                        p,
                        w,
                        self.end,
                        if first { 8. } else { 4. },
                        &mut self.seen,
                    );
                    self.duration = self.age + 60;
                    report(
                        p,
                        if first {
                            "Bell Tower · healing wave"
                        } else {
                            "Chimes · second wave"
                        },
                    );
                }
                if ticks > 0. {
                    *self.power.lock() -= 1.;
                }
                w.entity_manager()
                    .stasis
                    .write()
                    .extend(self.seen.iter().copied());
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        behavior::init_behaviors,
        entity::{entities::ZombieEntity, init_entities, next_entity_id},
        player::ResetReason,
        test_support::{TestPlayerBuilder, TestWorld, fresh_test_world, insert_ready_full_chunk},
    };
    use steel_registry::{init_vanilla_registry, vanilla_entities};
    use steel_utils::{ChunkPos, types::UpdateFlags};
    const AT: DVec3 = DVec3::new(5.5, 64., 5.5);
    fn chapel(key: &'static str) -> (TestWorld, Arc<Player>, Arc<Player>) {
        init_vanilla_registry();
        init_behaviors();
        init_entities();
        let fixture = fresh_test_world(key);
        let w = &fixture.world;
        insert_ready_full_chunk(w, ChunkPos::new(0, 0));
        let add = |name, at| {
            let p = TestPlayerBuilder::new(Arc::clone(w), name, next_entity_id()).build();
            assert!(w.add_player(Arc::clone(&p), ResetReason::InitialJoin));
            let _ = p.mark_joined_world();
            p.teleport_to(at).unwrap();
            p
        };
        let p = add("Cleric", AT);
        let a = add("Ally", AT + DVec3::X * 4.);
        (fixture, p, a)
    }

    #[test]
    fn lamp_stores_only_overflow_and_requires_clear_sight_until_storm() {
        let (fixture, p, a) = chapel("cleric_overflow");
        let w = &fixture.world;
        let book = PowerBook::default();
        let mut lamp = Cast::new(&p, w, Cleric, 20, 400);
        p.set_health(14.);
        lamp.light(&p, w, &book, 0);
        assert_eq!(*lamp.power.lock(), 0.);
        a.set_health(18.);
        book.restore(&p, &a, 6.);
        assert_eq!(*lamp.power.lock(), 4.);
        book.restore(&p, &a, 24.);
        assert_eq!(*lamp.power.lock(), 20.);
        a.set_health(12.);
        let wall = BlockPos::new(7, 64, 5);
        w.set_block(wall, b::STONE.default_state(), UpdateFlags::UPDATE_NONE);
        assert!(!reaches(w, AT, a.position(), false));
        assert!(reaches(w, AT, a.position(), true));
        lamp.age = 20;
        lamp.light(&p, w, &book, 20);
        assert_eq!(a.get_health(), 12.);
        w.set_block(wall, b::AIR.default_state(), UpdateFlags::UPDATE_NONE);
        lamp.age = 40;
        lamp.light(&p, w, &book, 40);
        assert_eq!(a.get_health(), 14.);
        assert_eq!(*lamp.power.lock(), 18.);
    }
    #[test]
    fn sunlight_needs_an_actual_ally_heal_and_a_marked_target() {
        let (fixture, p, a) = chapel("cleric_brand");
        let w = &fixture.world;
        let z = Arc::new(ZombieEntity::new(
            &vanilla_entities::ZOMBIE,
            next_entity_id(),
            AT + DVec3::Z,
            Arc::downgrade(w),
        ));
        w.try_add_entity(Arc::<ZombieEntity>::clone(&z)).unwrap();
        let book = PowerBook::default();
        let mut brand = Cast::new(&p, w, Cleric, 14, 200);
        brand.light(&p, w, &book, 0);
        book.restore(&p, &a, 4.);
        assert!(!book.marked_undead(&p, z.id()));
        let mut life = Cast::new(&p, w, Cleric, 0, 160);
        a.set_health(6.);
        life.light(&p, w, &book, 1);
        assert!(book.marked_undead(&p, z.id()));
        book.running.lock().push(brand);
        book.record(&p, p.id(), 1., false);
        assert_eq!(*book.running.lock()[0].power.lock(), 0.);
        book.record(&p, z.id(), 1., false);
        let mut brand = book.running.lock().pop().unwrap();
        brand.age = 2;
        brand.light(&p, w, &book, 2);
        assert_eq!(a.get_health(), 16.);
        let mut burst = Cast::new(&p, w, Cleric, 22, 200);
        a.set_health(20.);
        burst.light(&p, w, &book, 3);
        effect(a.as_ref(), effect::POISON, 200, 0);
        book.running.lock().push(burst);
        book.record(&p, z.id(), 1., false);
        let mut burst = book.running.lock().pop().unwrap();
        burst.age = 1;
        burst.light(&p, w, &book, 4);
        assert!(cleanse(a.as_ref()).is_empty());
        book.sunlight.lock().get_mut(&p.uuid()).unwrap().marks[0].1 = w.game_time();
        assert!(!book.marked_undead(&p, z.id()));
    }
    #[test]
    fn stationary_pilgrim_leaves_no_trail_and_bell_stuns_through_stone() {
        let (fixture, p, a) = chapel("cleric_trail");
        let w = &fixture.world;
        let book = PowerBook::default();
        let mut trail = Cast::new(&p, w, Cleric, 3, 200);
        trail.light(&p, w, &book, 0);
        assert!(trail.path.is_empty());
        a.set_health(5.);
        p.teleport_to(AT + DVec3::Z).unwrap();
        trail.age = 4;
        trail.light(&p, w, &book, 4);
        assert_eq!(trail.path.len(), 1);
        assert_eq!(a.get_health(), 6.);
        let z = Arc::new(ZombieEntity::new(
            &vanilla_entities::ZOMBIE,
            next_entity_id(),
            a.position(),
            Arc::downgrade(w),
        ));
        w.try_add_entity(Arc::<ZombieEntity>::clone(&z)).unwrap();
        w.set_block(
            BlockPos::new(7, 64, 5),
            b::STONE.default_state(),
            UpdateFlags::UPDATE_NONE,
        );
        book.running.lock().push(Cast::new(&p, w, Cleric, 18, 400));
        book.ring_bell(&p, BlockPos::from(AT));
        let mut bell = book.running.lock().pop().unwrap();
        bell.age = 20;
        bell.light(&p, w, &book, 20);
        assert_eq!(a.get_health(), 14.);
        assert!(w.entity_manager().stasis.read().contains(&z.id()));
        assert_eq!(bell.duration, 80);
    }
}
