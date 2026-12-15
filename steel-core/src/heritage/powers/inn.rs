//! The inn is a secondary flat world in the same domain as the entrance.
//! Each live cast leases one enclosed room. Visitors save at their own exit.
use super::{
    Arc, DVec3, Entity, FxHashMap, Player, PowerBook, SECOND, SyncMutex, Uuid, Weak, World, allies,
    landmarks::Landmark,
    shared::report,
    travel::{self, Point},
};
use crate::config::{WorldEntryConfig, WorldsConfig};
use glam::Vec3;
use steel_registry::{blocks::block_state_ext::BlockStateExt, vanilla_blocks as b};
use steel_utils::{BlockPos, Identifier, types::UpdateFlags};

pub(crate) const WORLD: &str = "ancestry_wandering_inn";
const ROOM_Y: i32 = 128;
const STRIDE: i32 = 512;
const WIDTH: i32 = 5;
const CEILING: i32 = 6;
const ENTRY: f64 = 1.8;
const RETURN_INTERVAL: u64 = 10;
pub(crate) fn register(config: &mut WorldsConfig) -> Result<(), String> {
    for (domain, spec) in &mut config.domains {
        if spec.worlds.iter().any(|e| e.name == WORLD) {
            return Err(format!(
                "Ancestry reserves {domain}:{WORLD} for the Wandering Inn"
            ));
        }
        spec.worlds.push(WorldEntryConfig {
            name: WORLD.into(),
            generator: Identifier::vanilla_static("flat"),
            default: false,
            seed: None,
            default_gamemode: None,
            difficulty: Some(steel_utils::types::Difficulty::Peaceful),
            storage: None,
            nether_portal_target: None,
            end_portal_target: None,
            config: None,
        });
    }
    Ok(())
}

#[derive(Default)]
pub(super) struct Lodging {
    rooms: SyncMutex<Vec<Weak<()>>>,
    visitors: SyncMutex<FxHashMap<Uuid, Visit>>,
}
#[derive(Clone)]
struct Visit {
    guest: Weak<Player>,
    lease: Weak<()>,
    exit: Point,
    center: DVec3,
}
pub(super) struct Room {
    pub(super) world: Arc<World>,
    pub(super) center: DVec3,
    lease: Arc<()>,
    interior: Landmark,
    built: bool,
    held: Vec<i32>,
}

impl PowerBook {
    pub(crate) fn inn_exit(&self, p: &Player) -> Option<(String, DVec3)> {
        if p.get_world().key.path != WORLD {
            return None;
        }
        let visits = self.inns.visitors.lock();
        let visit = visits.get(&p.uuid())?;
        Some((visit.exit.0.upgrade()?.key.to_string(), visit.exit.1))
    }
}

impl Lodging {
    pub(super) fn reserve(&self, p: &Player, w: &Arc<World>) -> Option<Room> {
        let key = Identifier::new(w.domain().to_owned(), WORLD);
        let world = Arc::clone(p.server().worlds.get(&key)?);
        let lease = Arc::new(());
        let mut slots = self.rooms.lock();
        let index = slots
            .iter()
            .position(|old| old.strong_count() == 0)
            .unwrap_or(slots.len());
        if index == slots.len() {
            slots.push(Weak::new());
        }
        slots[index] = Arc::downgrade(&lease);
        // Put the whole room in one chunk, including the exterior wall.
        let center = BlockPos::new(8 + STRIDE * i32::try_from(index).ok()?, ROOM_Y, 8);
        world.place_portal_ticket(center);
        Some(Room {
            world,
            center: center.get_center() - DVec3::Y * 0.5,
            lease,
            interior: Landmark::default(),
            built: false,
            held: Vec::new(),
        })
    }
    pub(super) fn inside(&self, p: &Player, center: DVec3) -> bool {
        self.visitors
            .lock()
            .get(&p.uuid())
            .is_some_and(|v| v.center == center && v.lease.strong_count() > 0)
    }
    pub(super) fn depart(&self, p: &Player) {
        self.visitors.lock().remove(&p.uuid());
    }
    pub(super) fn leave(&self, p: &Arc<Player>) {
        let Some(visit) = self.visitors.lock().get(&p.uuid()).cloned() else {
            return;
        };
        if p.is_awaiting_teleport() {
            return;
        }
        p.close_container();
        if travel::check_out(p, &visit.exit) {
            self.depart(p);
            report(p, "Wandering Inn · returned to the entrance");
            return;
        }
    }
    pub(super) fn check_out(&self, now: u64) {
        if !now.is_multiple_of(RETURN_INTERVAL) {
            return;
        }
        let visits = self.visitors.lock().values().cloned().collect::<Vec<_>>();
        for v in visits {
            let Some(p) = v.guest.upgrade() else { continue };
            if !p.has_joined_world() {
                continue;
            }
            if p.get_world().key.path != WORLD {
                self.depart(&p);
            } else if v.lease.strong_count() == 0 || p.position().distance_squared(v.center) > 100.
            {
                self.leave(&p);
            }
        }
        self.visitors
            .lock()
            .retain(|_, v| v.guest.strong_count() > 0);
    }
}

impl Room {
    fn furnish(&mut self) {
        let w = &self.world;
        let origin = BlockPos::from(self.center);
        // The invisible shell is permanent infrastructure. All furnishings
        // are display entities and are discarded with the cast.
        for y in -1..=CEILING {
            for x in -WIDTH..=WIDTH {
                for z in -WIDTH..=WIDTH {
                    if y != -1 && y != CEILING && x.abs() != WIDTH && z.abs() != WIDTH {
                        continue;
                    }
                    let pos = origin.offset(x, y, z);
                    let material = if y == CEILING && x.abs() == 2 && z.abs() == 2 {
                        &b::SEA_LANTERN
                    } else {
                        &b::BARRIER
                    };
                    if w.get_block_state(pos).is_air() {
                        w.set_block(pos, material.default_state(), UpdateFlags::UPDATE_CLIENTS);
                    }
                }
            }
        }
        self.interior.shelter(w, self.center, true);
        let mut add =
            |delta, block, scale| self.interior.part(w, self.center + delta, block, scale);
        add(
            DVec3::new(-4.5, -0.98, -4.5),
            &b::SPRUCE_PLANKS,
            Vec3::new(9., 1., 9.),
        );
        add(
            DVec3::new(-1., 0.025, -3.4),
            &b::CYAN_WOOL,
            Vec3::new(2., 0.04, 6.),
        );
        add(
            DVec3::new(-1., 0.08, -3.7),
            &b::IRON_BLOCK,
            Vec3::new(2., 0.06, 1.3),
        );
        for x in [-1., 0.8] {
            add(
                DVec3::new(x, 0., -3.7),
                &b::IRON_BLOCK,
                Vec3::new(0.2, 2.6, 0.3),
            );
        }
        add(
            DVec3::new(-1., 2.6, -3.7),
            &b::SEA_LANTERN,
            Vec3::new(2., 0.25, 0.3),
        );
        for (x, glass) in [
            (-2.25, &b::LIME_STAINED_GLASS),
            (0., &b::YELLOW_STAINED_GLASS),
            (2.25, &b::CYAN_STAINED_GLASS),
        ] {
            add(
                DVec3::new(x - 0.8, 0., 3.54),
                glass,
                Vec3::new(1.6, 2.45, 0.08),
            );
        }
        for x in [-3.5, 1.5] {
            add(
                DVec3::new(x, 0., -3.95),
                &b::BOOKSHELF,
                Vec3::new(2., 2., 0.6),
            );
            add(DVec3::new(x + 0.5, 2., -3.98), &b::LANTERN, Vec3::ONE);
        }
        self.built = true;
    }
    pub(super) fn receive(
        &mut self,
        book: &PowerBook,
        source: &Arc<World>,
        at: DVec3,
        age: u64,
    ) -> bool {
        let room = BlockPos::from(self.center);
        if age.is_multiple_of(SECOND) {
            self.world.place_portal_ticket(room);
            source.place_portal_ticket(BlockPos::from(at));
        }
        if !self.built && self.world.is_block_ticking_chunk_loaded(room) {
            self.furnish();
        }
        let near = allies(source, at, ENTRY);
        self.held.retain(|id| {
            source
                .players
                .get_by_entity_id(*id)
                .is_none_or(|p| p.is_crouching())
        });
        for p in near {
            if !p.is_crouching() || self.held.contains(&p.id()) {
                continue;
            }
            if !self.built {
                if age.is_multiple_of(SECOND) {
                    report(&p, "Inn · opening the pocket world…");
                }
                continue;
            }
            if p.is_passenger() || p.is_awaiting_teleport() {
                continue;
            }
            let exit = BlockPos::from(p.position());
            if !source.get_block_state(exit.below()).is_solid() {
                report(&p, "Inn · stand on solid ground to enter");
                continue;
            }
            let visit = Visit {
                guest: Arc::downgrade(&p),
                lease: Arc::downgrade(&self.lease),
                exit: (Arc::downgrade(source), exit.get_center() - DVec3::Y * 0.5),
                center: self.center,
            };
            book.inns.visitors.lock().insert(p.uuid(), visit);
            if travel::travel(&p, &(Arc::downgrade(&self.world), self.center), false) {
                self.held.push(p.id());
                self.world.play_block_sound(
                    &steel_registry::sound_events::BLOCK_BELL_RESONATE,
                    room,
                    0.65,
                    1.35,
                    None,
                );
                let camps = book
                    .camps
                    .lock()
                    .get(&p.uuid())
                    .cloned()
                    .unwrap_or_default();
                for (world, pos) in camps {
                    if let Some(w) = world.upgrade() {
                        w.place_portal_ticket(BlockPos::from(pos));
                    }
                }
                report(
                    &p,
                    "Inn · silver exit · red bed · purple vault · three camp doors",
                );
            } else {
                book.inns.depart(&p);
            }
        }
        self.built
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn registration_preserves_existing_worlds_and_rejects_collisions() {
        let mut config: WorldsConfig = toml::from_str(
            r#"
[domains.minecraft]
default = true
[[domains.minecraft.worlds]]
name = "overworld"
generator = "minecraft:overworld"
default = true
"#,
        )
        .unwrap();
        register(&mut config).unwrap();
        let worlds = &config.domains["minecraft"].worlds;
        assert_eq!(worlds[0].name, "overworld");
        assert!(worlds[0].default);
        assert_eq!(worlds[1].name, WORLD);
        assert!(!worlds[1].default);
        assert!(register(&mut config).is_err());
    }
    #[test]
    fn sunrise_includes_clock_reset_after_night() {
        use super::super::meals::dawn;
        assert!(!dawn(14000, 23999));
        assert!(dawn(14000, 24000));
        assert!(dawn(14000, 0));
        assert!(!dawn(100, 500));
    }
}
