//! Ancestry playtest. Only the server decides who can use a talent, its aim, and its timing.
use super::{Class, Heritage, message};
use crate::{
    entity::{Entity, LivingEntity, MobEffectInstance, SharedEntity, damage::DamageSource},
    player::Player,
    world::{ClipBlockShape, ClipFluid, World},
};
use Tree::{
    Archer, Assassin, Bard, Cleric, Druid, Enchanting, Fighter, Mage, Mining, Paladin, Survival,
};
use glam::DVec3;
use rustc_hash::FxHashMap;
use std::sync::{Arc, Weak};
use steel_protocol::packets::game::CSetEntityMotion;
use steel_registry::{entity_type::EntityTypeRef, items::ItemRef};
use steel_registry::{
    mob_effect::{MobEffectCategory, MobEffectRef},
    vanilla_damage_types, vanilla_mob_effects as effect,
};
use steel_utils::{WorldAabb, locks::SyncMutex};
use uuid::Uuid;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tree {
    Archer,
    Assassin,
    Bard,
    Cleric,
    Druid,
    Fighter,
    Mage,
    Paladin,
    Mining,
    Survival,
    Enchanting,
}
impl From<Class> for Tree {
    fn from(class: Class) -> Tree {
        match class {
            Class::Archer => Archer,
            Class::Assassin => Assassin,
            Class::Bard => Bard,
            Class::Cleric => Cleric,
            Class::Druid => Druid,
            Class::Fighter => Fighter,
            Class::Mage => Mage,
            Class::Paladin => Paladin,
        }
    }
}
const TREE_SIZE: u8 = 32;
fn tree_for_slot(class: Class, slot: u8) -> Option<Tree> {
    match slot / TREE_SIZE {
        0 => Some(class.into()),
        1 => Some(Mining),
        2 => Some(Survival),
        3 => Some(Enchanting),
        _ => None,
    }
}

mod appendix;
mod archery;
mod barrage;
mod books;
pub(crate) use books::{clear_seal, sealed};
mod campcraft;
mod caravan;
mod drills;
mod echoes;
mod embers;
mod field;
mod fighter;
mod finale;
mod forms;
mod freight;
mod frost;
mod grove;
mod guardian;
pub(crate) mod inn;
mod island;
mod junction;
mod landmarks;
mod library;
mod light;
mod marks;
mod meals;
mod miners;
mod music;
mod parkour;
mod plague;
mod pocket;
mod prospecting;
mod quiver;
mod rampart;
mod reactions;
mod roots;
mod runes;
mod shadow;
mod shared;
mod storm;
mod summons;
mod techniques;
mod titan;
mod travel;
mod venom;
pub(crate) mod wand;
mod wild;
mod workshop;
const SECOND: u64 = 20;
const MIN_CAST_INTERVAL: u64 = 6;
const FX_RANGE: f64 = 96.;
const AURA_INTERVAL: u64 = SECOND;
const AURA_EXPIRY: u64 = AURA_INTERVAL + SECOND / 2;
const MAX_TARGETS: usize = 96;

type Routes = FxHashMap<(Uuid, u8), (Weak<World>, DVec3)>;

#[derive(Default)]
pub(crate) struct PowerBook {
    pub(crate) wands: wand::Wands,
    appendices: SyncMutex<FxHashMap<Uuid, appendix::Appendix>>,
    workshops: SyncMutex<FxHashMap<Uuid, workshop::Workshop>>,
    carts: SyncMutex<FxHashMap<Uuid, freight::Link>>,
    brands: SyncMutex<FxHashMap<Uuid, guardian::Brands>>,
    bonds: SyncMutex<FxHashMap<Uuid, Weak<Player>>>,
    music: SyncMutex<FxHashMap<Uuid, music::Memory>>,
    faces: SyncMutex<FxHashMap<Uuid, Vec<EntityTypeRef>>>,
    spells: SyncMutex<FxHashMap<Uuid, reactions::Spell>>,
    last_magic: SyncMutex<FxHashMap<Uuid, u8>>,
    pins_table: SyncMutex<FxHashMap<Uuid, runes::Pin>>,
    arc_lamps: SyncMutex<FxHashMap<Uuid, (Weak<World>, steel_utils::BlockPos, u64)>>,
    libraries: SyncMutex<FxHashMap<Uuid, (Weak<World>, steel_utils::BlockPos)>>,
    bindings: SyncMutex<FxHashMap<Uuid, books::Binding>>,
    hot_swaps: SyncMutex<FxHashMap<Uuid, u64>>,
    feedback: SyncMutex<FxHashMap<i32, (u64, i32, ItemRef)>>,
    routes: SyncMutex<Routes>,
    hearth_buffs: SyncMutex<FxHashMap<Uuid, meals::Warmth>>,
    pantries: SyncMutex<FxHashMap<Uuid, meals::Pantry>>,
    guests: SyncMutex<FxHashMap<Uuid, campcraft::Guest>>,
    inns: inn::Lodging,
    camps: SyncMutex<FxHashMap<Uuid, Vec<travel::Point>>>,
    gates: SyncMutex<Vec<travel::Gate>>,
    enchantments: SyncMutex<FxHashMap<i32, shared::Enchantments>>,
    summons: SyncMutex<Vec<summons::Ally>>,
    marks: SyncMutex<FxHashMap<Uuid, marks::Marks>>,
    quivers: SyncMutex<FxHashMap<Uuid, quiver::History>>,
    pins: SyncMutex<FxHashMap<i32, u64>>,
    running: SyncMutex<Vec<Cast>>,
    waves: SyncMutex<Vec<fighter::Wave>>,
    timers: SyncMutex<FxHashMap<Uuid, Timers>>,
    trails: SyncMutex<FxHashMap<Uuid, (Weak<World>, DVec3)>>,
    sunlight: SyncMutex<FxHashMap<Uuid, light::Sunlight>>,
    lamps: SyncMutex<FxHashMap<Uuid, light::Lamp>>,
    wards: SyncMutex<FxHashMap<Uuid, Vec<Ward>>>,
    recalls: SyncMutex<Vec<(Weak<Player>, Weak<Player>, u8)>>,
}
#[derive(Default)]
struct Timers {
    next: u64,
    ready: FxHashMap<u8, u64>,
}
impl Timers {
    fn pause_others(&mut self, now: u64, except: u8) {
        for (slot, until) in &mut self.ready {
            if *slot != except && *until >= now {
                *until += 1;
            }
        }
    }
    fn reserve(&mut self, now: u64, id: u8, cooldown: u64) -> bool {
        if now < self.next || self.ready.get(&id).is_some_and(|end| *end > now) {
            return false;
        }
        self.next = now + MIN_CAST_INTERVAL;
        self.ready.insert(id, now + cooldown);
        true
    }
}
struct Ward {
    caster: Weak<Player>,
    recipient: Weak<Player>,
    until: u64,
    kind: Tree,
    id: u8,
    power: Weak<SyncMutex<f32>>,
}
struct Cast {
    owner: Weak<Player>,
    level: Weak<World>,
    class: Tree,
    id: u8,
    origin: DVec3,
    aim: DVec3,
    end: DVec3,
    age: u64,
    duration: u64,
    power: Arc<SyncMutex<f32>>,
    song: music::Song,
    fire: embers::Fire,
    frost: frost::Frost,
    venom: venom::Venom,
    shadow: shadow::Shadow,
    wild: wild::Wild,
    echoes: echoes::Echoes,
    wall: rampart::Wall,
    drill: drills::Drill,
    tracking: marks::Aim,
    pocket: pocket::Pocket,
    quiver: quiver::Quiver,
    shot: archery::Shot,
    motion: fighter::Motion,
    jumps: parkour::Jumps,
    recruits: u32,
    barrage: barrage::Barrage,
    bound: Weak<Player>,
    toxins: Vec<(MobEffectRef, i32)>,
    path: Vec<DVec3>,
    seen: Vec<i32>,
    inn_day: Option<i64>,
    grove: grove::Grove,
    tent: Weak<SyncMutex<f32>>,
    landmark: landmarks::Landmark,
    cloud_trail: landmarks::CloudTrail,
    island: island::Island,
    room: Option<inn::Room>,
    delivery: Option<freight::Delivery>,
    prospect: prospecting::Prospect,
    crystal_slot: Option<u8>,
    survey: shared::Survey,
    chords: Vec<reactions::Performance>,
    events: Vec<reactions::Action>,
    replays: Vec<reactions::Spell>,
    replayed: bool,
    anchor: Option<DVec3>,
}
fn effect(target: &dyn LivingEntity, kind: MobEffectRef, ticks: i32, level: i32) {
    if target.add_mob_effect(MobEffectInstance::with_duration(kind, ticks, level)) {
        reactions::accent(target.id(), reactions::Accent::Status(kind, ticks, level));
    }
}
fn push(target: &dyn Entity, velocity: DVec3) {
    if (target.is_enemy() || target.is_monster()) && velocity.length_squared() > 0.01 {
        reactions::accent(target.id(), reactions::Accent::Impulse(velocity));
    }
    target.set_velocity(velocity);
    target.mark_velocity_sync();
    if let Some(player) = target.as_player() {
        player.send_packet(CSetEntityMotion::new(target.id(), velocity));
    }
}
fn allies(world: &World, at: DVec3, r: f64) -> Vec<Arc<Player>> {
    let mut result = Vec::new();
    world.players.iter_players(|_, p| {
        if Entity::is_alive(p.as_ref())
            && !p.is_spectator()
            && p.position().distance_squared(at) <= r * r
        {
            result.push(Arc::clone(p));
        }
        true
    });
    result
}
fn nearby(world: &World, at: DVec3, r: f64) -> Vec<SharedEntity> {
    nearby_matching(world, at, r, |e| {
        !e.base()
            .temporary_summon
            .load(std::sync::atomic::Ordering::Relaxed)
            && (e.is_enemy() || e.is_monster() || e.as_projectile().is_some())
    })
}

fn nearby_matching(
    world: &World,
    at: DVec3,
    r: f64,
    eligible: impl Fn(&dyn Entity) -> bool,
) -> Vec<SharedEntity> {
    let size = 2. * r;
    let mut targets = world
        .get_entities_in_aabb_matching(&WorldAabb::of_size(at, size, size, size), |e| {
            eligible(e) && e.is_alive() && e.position().distance_squared(at) <= r * r
        });
    targets.sort_unstable_by(|a, b| {
        a.position()
            .distance_squared(at)
            .total_cmp(&b.position().distance_squared(at))
    });
    targets.truncate(MAX_TARGETS);
    targets
}
fn hit(p: &Arc<Player>, w: &World, target: &dyn Entity, damage: f32) -> bool {
    target.hurt(
        w,
        &DamageSource::direct(&vanilla_damage_types::MAGIC, Arc::<Player>::clone(p)),
        damage,
    )
}
fn dispel(p: &dyn LivingEntity, kind: MobEffectRef) {
    if p.remove_mob_effect(kind) {
        reactions::accent(p.id(), reactions::Accent::Cleanse(kind));
    }
}
fn cleanse(p: &dyn LivingEntity) -> Vec<MobEffectInstance> {
    let effects: Vec<_> = p
        .active_mob_effects()
        .into_iter()
        .filter(|m| matches!(m.effect().category, MobEffectCategory::Harmful))
        .collect();
    for m in &effects {
        dispel(p, m.effect());
    }
    effects
}
fn lifetime(class: Tree, id: u8) -> Option<u64> {
    let seconds = match (class, id) {
        (Mining, id) if miners::seconds(id).is_some() => miners::seconds(id)?,
        (Enchanting, id) if books::seconds(id).is_some() => books::seconds(id)?,
        (Archer, 23) => 20,
        (Archer, 24..=26) => [12, 30, 60][usize::from(id - 24)],
        (Mage, 23..=26) => [10, 12, 40, 60][usize::from(id - 23)],
        (Fighter, 23..=26) => [15, 10, 45, 60][usize::from(id - 23)],
        (Assassin, 23..=26) => [15, 20, 60, 60][usize::from(id - 23)],
        (Cleric, 23..=26) => [20, 20, 60, 60][usize::from(id - 23)],
        (Paladin, 23..=26) => [15, 15, 60, 60][usize::from(id - 23)],
        (Druid, 23..=26) => [45, 60, 60, 300][usize::from(id - 23)],
        (Bard, 23..=26) => [24, 30, 45, 60][usize::from(id - 23)],
        (Bard, 1) => 3,
        (Bard, 9) => 5,
        (Druid, 5) => 5,
        (Mining, 0) => 30,
        (Mining, 15) => 11,
        (Mining, 1 | 9 | 16 | 19) => 3,
        (Mining, 2 | 7 | 8) => 10,
        (Mining, 6 | 13 | 26 | 28 | 30) => 1,
        (Mining, 25) => 60,
        (Mining, 14) => 2,
        (Mining, 31) => 20,
        (Mining, 18) => 12,
        (Mining, 23) => 30,
        (Mining, 24) => 52,
        (Survival, 2 | 6) => 1,
        (Survival, 11) => 4,
        (Survival, 12 | 22) => 8,
        (Survival, 18 | 21) => 20,
        (Survival, 8 | 13) => 12,
        (Survival, 4 | 16 | 20) => 60,
        (Survival, 23) => travel::GATE_SECONDS,
        (Survival, 0) => 1,
        (Survival, 24) => 60,
        (Survival, 25) => 180,
        (Survival, 26) => 300,
        (Enchanting, 1) => 1,
        (Enchanting, 18 | 24) => 45,
        (Enchanting, 21) => 15,
        (Enchanting, 29) => 30,
        (Enchanting, 25 | 26) => 90,
        _ => echoes::seconds(class, id)
            .or_else(|| field::seconds(class, id))
            .or_else(|| techniques::seconds(class, id))?,
    };
    Some(seconds * SECOND)
}
impl Heritage {
    pub(super) fn available(class: Class) -> String {
        let mut msg = format!("powers {class:?}");
        for tree in [class.into(), Mining, Survival, Enchanting] {
            let mut bits = 0_u32;
            for id in 0..TREE_SIZE {
                if lifetime(tree, id).is_some() {
                    bits |= 1 << id;
                }
            }
            msg.push(' ');
            msg.push_str(&bits.to_string());
        }
        msg
    }
    pub(crate) fn cast(&self, p: &Arc<Player>, bytes: &[u8]) {
        if bytes.len() > 10
            || !Entity::is_alive(p.as_ref())
            || p.is_spectator()
            || !p.can_interact_with_level()
        {
            return;
        }
        if p.get_world().key.path == inn::WORLD {
            shared::report(p, "Wandering Inn · crouch at the silver exit to return");
            return;
        }
        if bytes == b"wand" {
            if self.get(p.uuid()).is_some() {
                self.powers.wands.cast(p, p.server().current_tick());
            }
            return;
        }
        if bytes == b"miss" {
            self.powers.missed(p);
            return;
        }
        let Some(id) = std::str::from_utf8(bytes)
            .ok()
            .and_then(|s| s.strip_prefix("cast "))
            .and_then(|s| s.parse::<u8>().ok())
        else {
            return;
        };
        let uuid = p.gameprofile.id();
        let Some(character) = self.get(uuid) else {
            return;
        };
        let slot = id;
        let Some(class) = tree_for_slot(character.class, slot) else {
            return;
        };
        let id = slot % TREE_SIZE;
        let Some(duration) = lifetime(class, id) else {
            return;
        };
        if class == Mining && matches!(id, 10 | 13 | 14 | 18 | 24 | 31) && !shared::ready_to_mine(p)
        {
            return;
        }
        if class == Enchanting && id == 29 {
            let inv = p.inventory.lock();
            let shard = inv.get_offhand_item();
            if !shard.is(&steel_registry::vanilla_items::AMETHYST_SHARD) || shard.count() != 1 {
                drop(inv);
                shared::report(p, "Capacitor · put one amethyst shard in your offhand");
                return;
            }
        }
        let now = p.server().current_tick();
        // Short recovery for testing, without permitting duplicate ongoing fields.
        let cooldown = if (class, id) == (Archer, 6) {
            duration + 60 * SECOND
        } else {
            duration
        };
        let cooldown = cooldown
            + if (23..=26).contains(&id) {
                5 * SECOND
            } else {
                SECOND
            };
        let cooldown = if (class, id) == (Enchanting, 24) {
            5 * 60 * SECOND
        } else if (class, id) == (Mage, 13) {
            SECOND
        } else {
            cooldown
        };
        if !self
            .powers
            .timers
            .lock()
            .entry(uuid)
            .or_default()
            .reserve(now, slot, cooldown)
        {
            return;
        }
        let world = p.get_world();
        let eye = p.position() + DVec3::Y * p.get_eye_height();
        let aim = p.look_angle();
        let starfall = (class, id) == (Archer, 25);
        let reach = if starfall {
            // Include the diagonal of the visible chunk range and vertical sight lines.
            ((f64::from(p.view_distance()) + 1.) * 24.).hypot(384.)
        } else {
            14.
        };
        let sight = world.clip(
            eye,
            eye + aim * reach,
            if (class, id) == (Mining, 31) {
                ClipBlockShape::Outline
            } else {
                ClipBlockShape::Collider
            },
            ClipFluid::None,
        );
        if starfall && (sight.miss || sight.world_border_hit || !world.is_loaded(sight.block_pos)) {
            if let Some(timer) = self.powers.timers.lock().get_mut(&uuid) {
                timer.ready.remove(&slot);
            }
            shared::report(p, "Starfall · aim at a visible block");
            return;
        }
        let end = sight.location;
        if (class, id) == (Survival, 0) {
            if self.powers.pack_bedroll(p, &world) {
                p.send_packet(message(&format!("cool {slot} {cooldown}")));
            } else if let Some(timer) = self.powers.timers.lock().get_mut(&uuid) {
                timer.ready.remove(&slot);
            }
            return;
        }
        if (class, id) == (Survival, 23) {
            if self.powers.homeward(p, &world, now) {
                p.send_packet(message(&format!("cool {slot} {cooldown}")));
            } else if let Some(timer) = self.powers.timers.lock().get_mut(&uuid) {
                timer.ready.remove(&slot);
            }
            return;
        }
        if (class, id) == (Enchanting, 24) && !shared::pay_overchannel(p) {
            if let Some(timer) = self.powers.timers.lock().get_mut(&uuid) {
                timer.ready.remove(&slot);
            }
            shared::report(p, "Overchannel · you need 10 XP levels");
            return;
        }
        let mut cast = Cast::new(p, &world, class, id, duration);
        if class == Survival
            && !cast.prepare_camp(
                p,
                &world,
                &self.powers,
                sight.block_pos,
                sight.miss || sight.world_border_hit,
            )
        {
            if let Some(timer) = self.powers.timers.lock().get_mut(&uuid) {
                timer.ready.remove(&slot);
            }
            return;
        }
        if class == Mining
            && matches!(id, 5 | 11 | 20)
            && !cast.prepare_workshop(
                p,
                &world,
                &self.powers,
                sight.block_pos,
                sight.miss || sight.world_border_hit,
            )
        {
            if let Some(timer) = self.powers.timers.lock().get_mut(&uuid) {
                timer.ready.remove(&slot);
            }
            return;
        }
        if class == Mining
            && !cast.prepare_survey(
                p,
                &world,
                sight.block_pos,
                sight.direction,
                sight.miss || sight.world_border_hit,
            )
        {
            if let Some(timer) = self.powers.timers.lock().get_mut(&uuid) {
                timer.ready.remove(&slot);
            }
            return;
        }
        if class == Paladin && matches!(id, 0 | 1 | 3 | 5 | 10 | 11 | 13 | 16 | 24 | 27) {
            let chosen = self
                .powers
                .bonds
                .lock()
                .get(&uuid)
                .and_then(Weak::upgrade)
                .filter(|a| id != 0 && a.has_joined_world() && Arc::ptr_eq(&a.get_world(), &world));
            if let Some(ally) = chosen.or_else(|| {
                allies(&world, p.position(), 24.)
                    .into_iter()
                    .filter(|a| a.id() != p.id())
                    .min_by_key(|a| {
                        (
                            !a.is_crouching(),
                            (a.position().distance_squared(p.position()) * 100.) as u64,
                        )
                    })
            }) {
                cast.bound = Arc::downgrade(&ally);
                if id == 0 {
                    self.powers
                        .bonds
                        .lock()
                        .insert(uuid, Weak::clone(&cast.bound));
                }
                shared::report(p, &format!("Bound to {}", ally.gameprofile.name()));
            }
        }
        cast.origin = if (class, id) == (Paladin, 25) {
            p.position()
        } else {
            eye
        };
        cast.aim = aim;
        cast.end = if (class, id) == (Mining, 23) {
            sight.block_pos.get_center()
        } else {
            end
        };
        if (class == Mage && !matches!(id, 0 | 2 | 10))
            || matches!(
                (class, id),
                (Fighter, 26) | (Druid, 13 | 15 | 19 | 23 | 25 | 27 | 28)
            )
        {
            self.powers.record_spell(p, &cast);
        }
        p.send_packet(message(&format!("cool {slot} {cooldown}")));
        if class == Mage {
            if !matches!(id, 0 | 2 | 10 | 28) {
                self.powers.last_magic.lock().insert(uuid, id);
            }
            if reactions::imprintable(id) {
                self.powers
                    .spells
                    .lock()
                    .insert(uuid, reactions::Spell::capture(&cast, 0));
            }
        }
        if class == Mage && self.powers.bank_spell(p, &world, &cast) {
            return;
        }
        cast.begin_form(p);

        cast.summon_allies(p, &world, &self.powers, now);
        cast.apply(p, &world, &self.powers, now);
        if matches!((class, id), (Enchanting, 15 | 23) | (Survival, 15 | 26)) && cast.duration == 0
        {
            if let Some(timers) = self.powers.timers.lock().get_mut(&uuid) {
                timers.ready.remove(&slot);
            }
            p.send_packet(message(&format!("cool {slot} 0")));
        }
        if (class, id) == (Mining, 17) && cast.duration == 0 {
            self.powers.finish_delivery(p, now);
        }
        if cast.duration > 0 {
            if class == Mage && matches!(id, 0 | 2 | 10) {
                self.powers.record_spell(p, &cast);
                self.powers.last_magic.lock().insert(uuid, id);
            }
            if (class, id) != (Archer, 23) {
                cast.emit(p, &world);
                if class == Assassin && matches!(id, 24 | 26) {
                    cast.plague_targets(p, &world);
                }
            }
            let mut running = self.powers.running.lock();
            if class == Druid && matches!(id, 13 | 15 | 19 | 27 | 28) {
                running.retain(|old| {
                    old.class != Druid
                        || !matches!(old.id, 13 | 15 | 19 | 27 | 28)
                        || !old.owner.ptr_eq(&cast.owner)
                });
            }
            if class == Assassin && matches!(id, 15 | 20) {
                running.retain(|old| {
                    old.class != Assassin
                        || !matches!(old.id, 15 | 20)
                        || !old.owner.ptr_eq(&cast.owner)
                });
            }
            if cast.is_eye() {
                running.retain(|old| !old.is_eye() || !old.owner.ptr_eq(&cast.owner));
            }
            if (class, id) == (Survival, 13) {
                running.retain(|old| {
                    !(old.class == Survival && old.id == 13 && old.owner.ptr_eq(&cast.owner))
                });
            }
            if (class, id) == (Survival, 25) {
                // Recasting relocates the inn, even when daylight is paused.
                running.retain(|old| {
                    !(old.class == Survival && old.id == 25 && old.owner.ptr_eq(&cast.owner))
                });
            }
            running.push(cast);
        }
    }
}
impl Cast {
    fn new(p: &Arc<Player>, world: &Arc<World>, class: Tree, id: u8, duration: u64) -> Self {
        Self {
            owner: Arc::downgrade(p),
            level: Arc::downgrade(world),
            class,
            id,
            origin: p.position(),
            aim: p.look_angle(),
            end: p.position(),
            age: 0,
            duration,
            power: Arc::default(),
            song: music::Song::default(),
            fire: embers::Fire::default(),
            frost: frost::Frost::default(),
            venom: venom::Venom::default(),
            shadow: shadow::Shadow::default(),
            wild: wild::Wild::default(),
            echoes: echoes::Echoes::default(),
            wall: rampart::Wall::default(),
            drill: drills::Drill::default(),
            tracking: marks::Aim::default(),
            pocket: pocket::Pocket::default(),
            quiver: quiver::Quiver::default(),
            shot: archery::Shot::default(),
            motion: fighter::Motion::default(),
            jumps: parkour::Jumps::default(),
            recruits: 0,
            barrage: barrage::Barrage::default(),
            bound: Weak::new(),
            toxins: Vec::new(),
            path: Vec::new(),
            seen: Vec::new(),
            inn_day: None,
            grove: grove::Grove::default(),
            tent: Weak::new(),
            landmark: landmarks::Landmark::default(),
            cloud_trail: landmarks::CloudTrail::default(),
            island: island::Island::default(),
            room: None,
            delivery: None,
            prospect: prospecting::Prospect::default(),
            crystal_slot: None,
            survey: shared::Survey::default(),
            chords: Vec::new(),
            events: Vec::new(),
            replays: Vec::new(),
            replayed: false,
            anchor: None,
        }
    }
    fn aura_anchor(&self) -> Option<DVec3> {
        match (self.class, self.id) {
            (Druid, 24 | 26) | (Archer, 21 | 25) | (Mage, 11 | 23 | 25) | (Survival, 25) => {
                Some(self.end)
            }
            (Paladin, 25) | (Mage, 24 | 26) => Some(self.origin),
            _ => None,
        }
    }

    // A short expiry covers missed stops and unloaded players. Refreshes never replay the cast.
    fn sustain(&self, p: &Player, w: &World) {
        if self.duration <= SECOND || self.age >= self.duration || self.age % AURA_INTERVAL != 1 {
            return;
        }
        if (self.class, self.id) == (Archer, 23) && !self.shot.launched {
            return;
        }
        let fixed = self.aura_anchor();
        let at = fixed.unwrap_or_else(|| p.position());
        let ticks = (self.duration - self.age).min(AURA_EXPIRY);
        let msg = format!(
            "sustain {:?} {} {} {:.2} {:.2} {:.2} {} {ticks} {}",
            self.class,
            self.id,
            p.id(),
            at.x,
            at.y,
            at.z,
            self.age,
            u8::from(fixed.is_some()),
        );
        for other in allies(w, at, FX_RANGE) {
            other.send_packet(message(&msg));
        }
    }

    fn stop_effect(&self, p: &Player, w: &World) {
        let msg = format!("endfx {:?} {} {}", self.class, self.id, p.id());
        let at = self.aura_anchor().unwrap_or_else(|| p.position());
        for other in allies(w, at, FX_RANGE) {
            other.send_packet(message(&msg));
        }
        // The original audience may still be rendering a cast that has moved.
        if at != self.origin {
            for other in allies(w, self.origin, FX_RANGE) {
                if other.position().distance_squared(at) > FX_RANGE * FX_RANGE {
                    other.send_packet(message(&msg));
                }
            }
        }
    }
    fn emit(&self, p: &Player, w: &World) {
        if self.class == Mage && matches!(self.id, 13..=20 | 22 | 27) {
            return;
        }
        let pos = match (self.class, self.id) {
            (Mage, 0..=23 | 25 | 27..=28) | (Druid, 24 | 26) | (Archer, 0..=22 | 25) => self.end,
            (Archer, 23) => self.origin + self.aim * 32.,
            (Survival, 11) | (Mining, 23) => self.end,
            _ => p.position(),
        };
        let msg = format!(
            "fx {:?} {} {} {:.2} {:.2} {:.2} {}",
            self.class,
            self.id,
            p.id(),
            pos.x,
            pos.y,
            pos.z,
            self.duration
        );
        for other in allies(w, p.position(), FX_RANGE) {
            other.send_packet(message(&msg));
        }
    }
}
impl PowerBook {
    pub(super) fn reset(&self, id: Uuid) {
        self.wands.reset(id);
        self.marks.lock().remove(&id);
        self.quivers.lock().remove(&id);
        self.timers.lock().remove(&id);
        self.enchantments
            .lock()
            .retain(|_, state| state.recipient().is_none_or(|owner| owner.uuid() != id));
        self.wards.lock().remove(&id);
        self.faces.lock().remove(&id);
        self.music.lock().remove(&id);
        self.hot_swaps.lock().remove(&id);
        self.arc_lamps.lock().remove(&id);
        self.pins_table.lock().remove(&id);
        self.appendices.lock().remove(&id);
        self.libraries.lock().remove(&id);
        self.bindings.lock().remove(&id);
        self.sunlight.lock().remove(&id);
        self.lamps.lock().remove(&id);
        self.trails.lock().remove(&id);
        self.brands.lock().remove(&id);
        self.bonds.lock().remove(&id);
        self.workshops.lock().remove(&id);
        self.carts.lock().remove(&id);
        self.spells.lock().remove(&id);
        self.last_magic.lock().remove(&id);
        self.pantries.lock().remove(&id);
        self.guests.lock().remove(&id);
        self.camps.lock().remove(&id);
        self.routes.lock().retain(|(owner, _), _| *owner != id);
    }
    pub(super) fn sync_timers(&self, p: &Player, now: u64) {
        self.wands.sync(p, now);
        let remaining: Vec<_> = self
            .timers
            .lock()
            .get(&p.gameprofile.id())
            .into_iter()
            .flat_map(|t| {
                t.ready
                    .iter()
                    .filter_map(|(&id, &end)| (end > now).then(|| (id, end - now)))
            })
            .collect();
        for (id, left) in remaining {
            p.send_packet(message(&format!("cool {id} {left}")));
        }
    }
    pub(crate) fn tick(&self, now: u64) {
        if now.is_multiple_of(SECOND) {
            self.pulse_lecterns();
        }
        if now.is_multiple_of(5) {
            self.expire_meals();
        }
        self.update_allies(now);
        self.inns.check_out(now);
        self.wands.tick(now);
        self.advance_waves();
        self.tick_gates(now);
        let recalls = std::mem::take(&mut *self.recalls.lock());
        for (source, recipient, id) in recalls {
            if let (Some(caster), Some(ally)) = (source.upgrade(), recipient.upgrade())
                && caster.has_joined_world()
                && ally.has_joined_world()
                && Arc::ptr_eq(&caster.get_world(), &ally.get_world())
            {
                let lamp = if id == 23 {
                    self.lantern(&caster)
                } else {
                    None
                };
                if caster.id() != ally.id() || lamp.is_some() {
                    let world = caster.get_world();
                    for offset in [DVec3::X, -DVec3::X, DVec3::Z, -DVec3::Z] {
                        let dest = lamp.unwrap_or_else(|| caster.position()) + offset * 1.5;
                        if world.is_loaded(steel_utils::BlockPos::from(dest))
                            && techniques::blink(&ally, dest)
                        {
                            effect(ally.as_ref(), effect::SLOW_FALLING, 60, 0);
                            break;
                        }
                    }
                }
                let at = ally.position();
                let cue = format!("fx Cleric {id} -1 {:.2} {:.2} {:.2} 28", at.x, at.y, at.z);
                for viewer in allies(&caster.get_world(), at, FX_RANGE) {
                    viewer.send_packet(message(&cue));
                }
            }
        }
        // Keep the orchestra listening while other active powers deal damage
        // or heal. Detach all musicians together before playing their echoes.
        let orchestra = |c: &Cast| c.class == Bard && matches!(c.id, 23 | 25);
        let mut casts = self
            .running
            .lock()
            .extract_if(.., |c| !orchestra(c))
            .collect::<Vec<_>>();
        for cast in &casts {
            if let Some(w) = cast.level.upgrade() {
                w.entity_manager().stasis.write().clear();
            }
        }
        let escaped = casts
            .iter()
            .filter(|c| c.class == Assassin && c.id == 16 && *c.power.lock() > 0.)
            .filter_map(|c| c.owner.upgrade())
            .map(|p| p.id())
            .collect::<Vec<_>>();
        let mut repeated = Vec::new();
        let mut tick_cast = |cast: &mut Cast| {
            let (Some(p), Some(w)) = (cast.owner.upgrade(), cast.level.upgrade()) else {
                return false;
            };
            if !p.has_joined_world()
                || !Entity::is_alive(p.as_ref())
                || p.is_spectator()
                || (!Arc::ptr_eq(&w, &p.get_world())
                    && (!matches!((cast.class, cast.id), (Druid, 26) | (Survival, 25))
                        || w.domain() != p.get_world().domain()))
            {
                cast.stop_effect(&p, &w);
                cast.end_form(&p);
                return false;
            }
            if cast.class == Assassin
                && matches!(cast.id, 15 | 16 | 20)
                && escaped.contains(&p.id())
            {
                if cast.id == 16 {
                    shared::report(&p, "Fugitive · escaped with one heart");
                } else {
                    p.remove_mob_effect(effect::INVISIBILITY);
                }
                cast.stop_effect(&p, &w);
                return false;
            }
            cast.age += 1;
            {
                let _spell = (cast.class == Mage).then(reactions::SpellScope::enter);
                cast.react(&p, &w, self, now);
            }
            if (cast.class, cast.id) == (Mage, 26)
                && !cast.replayed
                && let Some(t) = self.timers.lock().get_mut(&p.uuid())
            {
                t.pause_others(now, 26);
                if cast.age % SECOND == 1 {
                    p.send_packet(message("hold 20"));
                }
            }
            if cast.age <= cast.duration {
                cast.intercede(&p, &w, self, now);
                cast.apply(&p, &w, self, now);
                cast.sustain(&p, &w);
            }
            // Shatters and block taps can enqueue a replay on their very last tick.
            repeated.extend(
                cast.replays
                    .extract_if(.., |spell| spell.due <= cast.age)
                    .map(|spell| (Arc::clone(&w), spell)),
            );
            if cast.age >= cast.duration {
                if (cast.class, cast.id) == (Mining, 17) {
                    self.finish_delivery(&p, now);
                }
                if cast.age == cast.duration || (cast.class, cast.id) != (Bard, 25) {
                    cast.stop_effect(&p, &w);
                    cast.end_form(&p);
                }
                // Finish already scheduled notes after the 45s recording window.
                return (cast.class, cast.id) == (Bard, 25)
                    && (!cast.events.is_empty()
                        || !cast.chords.is_empty()
                        || !cast.replays.is_empty());
            }
            true
        };
        casts.retain_mut(&mut tick_cast);
        let mut musicians = self
            .running
            .lock()
            .extract_if(.., |c| orchestra(c))
            .collect::<Vec<_>>();
        musicians.retain_mut(tick_cast);
        casts.append(&mut musicians);
        embers::share_damage(&mut casts);
        if !casts.is_empty() {
            self.running.lock().extend(casts);
        }

        // Reinsert active fuses before resolving spells. A second Wildfire
        // must see both existing fuses and those lit earlier in this batch.
        for (w, spell) in repeated {
            let Some(actor) = spell.actor.upgrade() else {
                continue;
            };
            if !actor.has_joined_world()
                || actor.is_spectator()
                || !Entity::is_alive(actor.as_ref())
                || !Arc::ptr_eq(&actor.get_world(), &w)
            {
                continue;
            }
            if spell.renew_form(self, &actor, &w, now) {
                continue;
            }
            // Resolve each spell independently on the frozen target even
            // when several arrive in a single vanilla damage immunity window.
            let target = spell.shell.and_then(|id| w.get_entity_by_id(id));
            let body = target.as_ref().and_then(|e| e.as_living_entity());
            let previous = body.map_or(0, |l| l.invulnerable_time());
            if let Some(l) = body {
                l.set_invulnerable_time(0);
            }
            let mut replay = spell.restore(&actor, &w);
            replay.apply(&actor, &w, self, now);
            if let Some(l) = body {
                l.set_invulnerable_time(previous.max(l.invulnerable_time()));
            }
            if replay.duration > 0 {
                replay.emit(&actor, &w);
                self.running.lock().push(replay);
            }
        }
        if now.is_multiple_of(SECOND) {
            self.timers
                .lock()
                .retain(|_, t| t.ready.values().any(|end| *end > now));
            self.brands.lock().retain(|_, m| m.live(now));
            self.marks.lock().retain(|_, m| m.live(now));
            self.quivers.lock().retain(|_, h| h.live());
            self.pins.lock().retain(|_, end| *end > now);
            self.feedback.lock().retain(|_, (end, _, _)| *end > now);
            let mut expired = Vec::new();
            self.enchantments.lock().retain(|_, buffs| {
                if let Some(player) = buffs.expire_script() {
                    expired.push(player);
                }
                buffs.active(now)
            });
            for player in expired {
                player.send_packet(message("surge 1 0 0 0"));
                shared::report(&player, "Sunrise · Worldscript faded");
            }
            self.wards.lock().retain(|_, wards| {
                wards.retain(|ward| ward.until > now && ward.power.strong_count() > 0);
                !wards.is_empty()
            });
        }
        if now.is_multiple_of(5) {
            let previews: Vec<_> = self
                .enchantments
                .lock()
                .values()
                .filter_map(|buffs| Some((buffs.recipient()?, buffs.clone())))
                .collect();
            for (p, buffs) in previews {
                buffs.preview(&p, now);
            }
        }
    }
    fn ward(&self, p: &Arc<Player>, cast: &Cast, until: u64) {
        let mut all = self.wards.lock();
        let slots = all.entry(p.uuid()).or_default();
        let power = Arc::downgrade(&cast.power);
        if let Some(existing) = slots.iter_mut().find(|ward| ward.power.ptr_eq(&power)) {
            existing.until = until;
        } else {
            slots.push(Ward {
                recipient: Arc::downgrade(p),
                caster: Weak::clone(&cast.owner),
                kind: cast.class,
                id: cast.id,
                power,
                until,
            });
        }
    }
    pub(crate) fn protect(
        &self,
        p: &Player,
        damage: f32,
        now: u64,
        projectile: bool,
    ) -> Option<f32> {
        let health = p.get_health();
        let max = p.get_max_health();
        let mut wards = self.wards.lock();
        let active = wards.get_mut(&p.uuid())?;
        active.retain(|w| {
            w.until > now
                && w.power.strong_count() > 0
                && w.caster
                    .upgrade()
                    .is_some_and(|c| Arc::ptr_eq(&c.get_world(), &p.get_world()))
        });
        // Absorb damage before consuming an ally's one-use resurrection.
        let ward = active
            .iter_mut()
            .filter(|w| match w.kind {
                Cleric if w.id == 15 => {
                    health <= damage && w.power.upgrade().is_some_and(|power| *power.lock() == 0.)
                }
                Druid => health - damage <= max * 0.5,
                Fighter => true,
                Paladin if w.id == 0 => projectile,
                Paladin if matches!(w.id, 13 | 16) => true,
                Paladin => w.id == 25 || health - damage < 2.,
                _ => health <= damage,
            })
            .min_by_key(|w| match w.kind {
                Fighter => 0,
                Paladin if w.id == 25 => 1,
                Paladin => 2,
                Cleric if w.id == 25 => 3,
                _ => 4,
            })?;
        let power = ward.power.upgrade()?;
        match ward.kind {
            Fighter => {
                *power.lock() += damage;
                Some(health)
            }
            Druid => {
                ward.until = now;
                shared::report(p, "Seed Vault · stored fruit consumed");
                Some((health - damage + *power.lock()).min(max))
            }
            Paladin if ward.id == 25 => Some(health),
            Paladin if matches!(ward.id, 13 | 16) => {
                ward.until = now;
                *power.lock() = damage;
                Some(health)
            }
            Paladin if ward.id == 0 => {
                ward.until = now;
                Some(health)
            }
            Paladin => {
                if damage >= health {
                    *power.lock() += 1.;
                }
                Some(health.min(2.))
            }
            Assassin if ward.id == 16 => {
                ward.until = now;
                *power.lock() = 1.;
                Some(2.)
            }
            Cleric if matches!(ward.id, 15 | 19) => {
                *power.lock() = 1.;
                if ward.id == 19 {
                    effect(p, effect::ABSORPTION, 200, 2);
                }
                ward.until = now;
                Some(2.)
            }
            Cleric => {
                if ward.id == 23 {
                    ward.until = now;
                }
                self.recalls.lock().push((
                    Weak::clone(&ward.caster),
                    Weak::clone(&ward.recipient),
                    ward.id,
                ));
                Some(max)
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slot_scope_depends_on_server_character() {
        assert_eq!(tree_for_slot(Class::Mage, 23), Some(Mage));
        assert_eq!(tree_for_slot(Class::Archer, 23), Some(Archer));
        assert_eq!(tree_for_slot(Class::Archer, 55), Some(Mining));
        assert_eq!(tree_for_slot(Class::Archer, 87), Some(Survival));
        assert_eq!(tree_for_slot(Class::Archer, 119), Some(Enchanting));
        for slot in 128..=u8::MAX {
            assert_eq!(tree_for_slot(Class::Mage, slot), None);
        }
    }
    #[test]
    fn every_tree_exposes_both_masteries_and_crowns() {
        for tree in [
            Archer, Assassin, Bard, Cleric, Druid, Fighter, Mage, Paladin, Mining, Survival,
            Enchanting,
        ] {
            for id in 23..=26 {
                assert!(
                    lifetime(tree, id).is_some_and(|duration| duration > 0),
                    "{tree:?} #{id}"
                );
            }
        }
    }
    #[test]
    fn lost_minute_freezes_only_other_live_cooldowns() {
        let mut timers = Timers::default();
        timers.ready.extend([(26, 30), (4, 12), (8, 9)]);
        for now in 10..20 {
            timers.pause_others(now, 26);
        }
        assert_eq!(timers.ready[&26], 30);
        assert_eq!(timers.ready[&4], 22);
        assert_eq!(timers.ready[&8], 9);
    }
    #[test]
    fn recovery_is_per_player_and_slot() {
        let mut first = Timers::default();
        let mut other = Timers::default();
        assert!(first.reserve(10, 23, 200));
        assert!(other.reserve(10, 23, 200));
        assert!(!first.reserve(10, 55, 40));
        assert!(first.reserve(10 + MIN_CAST_INTERVAL, 55, 40));
        assert!(!first.reserve(209, 23, 200));
        assert!(first.reserve(210, 23, 200));
    }
}

#[cfg(test)]
mod catalog_tests {
    use super::*;

    #[test]
    fn playable_slots_are_exactly_the_published_nodes() {
        for (tree, highest, gaps) in [
            (Archer, 26, &[][..]),
            (Fighter, 26, &[8, 11, 12]),
            (Mage, 28, &[6]),
            (Assassin, 26, &[3, 6, 7, 11, 12]),
            (Cleric, 26, &[8]),
            (Paladin, 27, &[]),
            (Druid, 30, &[]),
            (Bard, 26, &[7, 8, 10, 11, 12]),
            (Mining, 31, &[]),
            (Survival, 26, &[7]),
            (Enchanting, 29, &[8]),
        ] {
            for id in 0..TREE_SIZE {
                assert_eq!(
                    lifetime(tree, id).is_some(),
                    id <= highest && !gaps.contains(&id),
                    "{tree:?} #{id}"
                );
            }
        }
    }
}
