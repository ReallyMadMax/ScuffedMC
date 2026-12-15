//! Completed rail links persist with the character. Gate users opt in
//! by crouching on foot or pressing jump while steering a mount.
use super::{
    Arc, DVec3, Entity, FxHashMap, LivingEntity, Mining, Player, PowerBook, SECOND, Weak, World,
    allies, message, shared::report, techniques,
};
use crate::{
    entity::{aabb_contains_any_liquid, change_entity_world},
    portal::{TeleportPostTransition, TeleportTransition},
    world::ServerLevelAccessor as _,
};
use std::mem;
use steel_protocol::packets::game::RelativeMovement;
use steel_registry::{blocks::block_state_ext::BlockStateExt as _, vanilla_block_tags::BlockTag};
use steel_utils::{BlockPos, Direction, WorldAabb};

pub(super) type Point = (Weak<World>, DVec3);
use crate::heritage::Station;

impl Station {
    fn at(world: &World, pos: DVec3) -> Self {
        Self {
            domain: world.domain().to_owned(),
            world: world.key.to_string(),
            position: pos.to_array(),
        }
    }
    fn matches(&self, w: &World, pos: DVec3) -> bool {
        self.domain == w.domain()
            && self.world == w.key.to_string()
            && DVec3::from_array(self.position).distance_squared(pos) < 2.25
    }
}
const MAX_LINKS: usize = 5;
pub(super) const GATE_SECONDS: u64 = 60;

pub(super) struct Gate {
    owner: Weak<Player>,
    ends: [Point; 2],
    until: u64,
    held: FxHashMap<i32, u64>,
}

fn matches_point(point: &Point, w: &Arc<World>, pos: DVec3) -> bool {
    point
        .0
        .upgrade()
        .is_some_and(|world| Arc::ptr_eq(w, &world))
        && pos.distance_squared(point.1) < 2.25
}
fn rail(w: &World, at: DVec3) -> bool {
    let pos = BlockPos::from(at);
    [pos, pos.below()]
        .iter()
        .any(|&b| w.get_block_state(b).get_block().has_tag(&BlockTag::RAILS))
}

pub(super) fn travel(p: &Arc<Player>, point: &Point, station: bool) -> bool {
    travel_inner(p, point, station, false)
}

pub(super) fn check_out(p: &Arc<Player>, point: &Point) -> bool {
    travel_inner(p, point, false, true)
}

fn travel_inner(p: &Arc<Player>, point: &Point, station: bool, returning: bool) -> bool {
    let vehicle = p.root_vehicle();
    if (station && vehicle.is_some()) || p.is_sleeping() || p.is_awaiting_teleport() {
        report(p, "Dismount and stand up before travelling.");
        return false;
    }
    if let Some(root) = &vehicle {
        if !root.is_alive()
            || root
                .first_passenger()
                .is_none_or(|driver| driver.id() != p.id())
            || root.passengers().iter().any(|rider| {
                rider.is_vehicle()
                    || rider
                        .as_player()
                        .is_some_and(|user| user.is_awaiting_teleport() || user.is_sleeping())
            })
        {
            report(
                p,
                "Only the driver can cross. Wait until all riders are ready.",
            );
            return false;
        }
    }
    let Some(world) = point.0.upgrade() else {
        return false;
    };
    let origin = p.get_world();
    let dest = point.1;
    let block = BlockPos::from(dest);
    let root: &dyn Entity = vehicle.as_deref().unwrap_or(p.as_ref());
    let bounds = root.bounding_box().translate(dest - root.position());
    if origin.domain() != world.domain()
        || !world.is_in_world_bounds(block)
        || !world.world_border_snapshot().is_within_bounds(bounds)
    {
        report(p, "Destination outside this world border or Steel domain.");
        return false;
    }
    world.place_portal_ticket(block);
    if !world.is_loaded(block) {
        report(p, "Destination loading. Try again shortly.");
        return false;
    }
    if station && !rail(&world, dest) {
        report(p, "Destination rail missing.");
        return false;
    }
    // Multiple arrivals can share a portal without landing inside each other.
    let occupants = allies(&world, dest, 6.);
    let mut group = vec![root.bounding_box()];
    // Boat seats put the rider's feet below the hull. Only check the
    // portion above the vehicle floor, keeping full head and side clearance.
    group.extend(root.passengers().iter().map(|e| {
        let seat = e.bounding_box();
        let mut min = seat.min_corner();
        min.y = min.y.max(root.bounding_box().min_y());
        WorldAabb::from_min_max(min, seat.max_corner())
    }));
    let Some(dest) = [
        DVec3::ZERO,
        DVec3::X,
        -DVec3::X,
        DVec3::Z,
        -DVec3::Z,
        2. * DVec3::X,
        -2. * DVec3::X,
        2. * DVec3::Z,
        -2. * DVec3::Z,
    ]
    .into_iter()
    // An inn may have been built over while guests were away. Search nearby
    // floors only on checkout, keeping regular camp/rail targets precise.
    .chain((1..=if returning { 8 } else { 0 }).flat_map(|r: i32| {
        (-r..=r).flat_map(move |x| {
            (-r..=r).flat_map(move |z| {
                (-r..=r)
                    .filter(move |y| x.abs().max(z.abs()).max(y.abs()) == r)
                    .map(move |y| DVec3::new(x.into(), y.into(), z.into()))
            })
        })
    }))
    .map(|offset| dest + offset)
    .find(|&at| {
        let floor = BlockPos::from(at).below();
        world.is_loaded(floor)
            && world
                .get_block_state(floor)
                .is_face_sturdy_at(floor, Direction::Up)
            && group.iter().all(|bounds| {
                let space = bounds.translate(at - root.position());
                world.world_border_snapshot().is_within_bounds(space)
                    && world.no_collision(space)
                    && !aabb_contains_any_liquid(world.as_ref(), space)
                    && occupants.iter().all(|other| {
                        other.root_vehicle_id() == root.id()
                            || !space.intersects(other.bounding_box())
                    })
            })
    }) else {
        report(p, "Destination needs clear space and solid ground.");
        return false;
    };
    p.reset_fall_distance();
    let success = if vehicle.is_none() && Arc::ptr_eq(&origin, &world) {
        techniques::blink(p, dest)
    } else {
        p.set_camera(None);
        let transition = TeleportTransition {
            target_world: Arc::clone(&world),
            position: dest,
            rotation: root.rotation(),
            velocity: DVec3::ZERO,
            relatives: RelativeMovement::NONE,
            portal_cooldown: 0,
            as_passenger: false,
            post_transition: TeleportPostTransition::do_nothing(),
        };
        root.reset_fall_distance();
        let source = vehicle.unwrap_or_else(|| Arc::<Player>::clone(p));
        change_entity_world(source, &transition).is_some()
    };
    if success {
        for viewer in allies(&world, dest, 48.) {
            viewer.send_packet(message(&format!(
                "arrival {:.2} {:.2} {:.2}",
                dest.x, dest.y, dest.z
            )));
        }
    }
    success
}

impl PowerBook {
    pub(super) fn forget_carried_camp(
        &self,
        p: &Player,
        w: &Arc<World>,
        origin: steel_utils::BlockPos,
    ) {
        if let Some(places) = self.camps.lock().get_mut(&p.uuid()) {
            places.retain(|(level, pos)| {
                !level.ptr_eq(&Arc::downgrade(w)) || steel_utils::BlockPos::from(*pos) != origin
            });
        }
    }
    pub(super) fn mark_camp(&self, p: &Player, world: &Arc<World>, at: DVec3) {
        self.guests.lock().remove(&p.uuid());
        let mut camps = self.camps.lock();
        let places = camps.entry(p.uuid()).or_default();
        let level = Arc::downgrade(world);
        places.retain(|(w, pos)| {
            w.strong_count() > 0 && (!level.ptr_eq(w) || pos.distance_squared(at) >= 25.)
        });
        places.insert(0, (level, at));
        places.truncate(3);
    }

    pub(super) fn camp_at(&self, p: &Player, index: usize) -> Option<Point> {
        let mut guests = self.guests.lock();
        let mut slot = index;
        if let Some(guest) = guests.get(&p.uuid()) {
            if guest.tent.strong_count() > 0 {
                if index == 0 {
                    return Some(guest.point.clone());
                }
                slot -= 1;
            } else {
                guests.remove(&p.uuid());
            }
        }
        drop(guests);
        self.camps.lock().get(&p.uuid())?.get(slot).cloned()
    }

    pub(super) fn homeward(&self, p: &Arc<Player>, w: &Arc<World>, now: u64) -> bool {
        let home = self.camp_at(p, 0);
        let Some(home) = home else {
            report(p, "Mark a camp with Waymark first.");
            return false;
        };
        let origin = p
            .root_vehicle()
            .map_or_else(|| p.position(), |root| root.position());
        if home.0.upgrade().is_none_or(|world| {
            world.domain() != w.domain() || (Arc::ptr_eq(&world, w) && home.1.distance(origin) < 5.)
        }) {
            report(
                p,
                "Move five blocks away from your camp in the same Steel domain.",
            );
            return false;
        }
        self.gates.lock().push(Gate {
            owner: Arc::downgrade(p),
            ends: [(Arc::downgrade(w), origin), home],
            until: now + GATE_SECONDS * SECOND,
            held: FxHashMap::default(),
        });
        report(p, "Homeward · crouch on foot or jump while riding · 60s");
        true
    }
    pub(super) fn tick_gates(&self, now: u64) {
        if !now.is_multiple_of(4) {
            return;
        }
        let mut gates = mem::take(&mut *self.gates.lock());
        gates.retain_mut(|gate| {
            if now >= gate.until
                || gate
                    .owner
                    .upgrade()
                    .is_none_or(|p| !p.has_joined_world() || !Entity::is_alive(p.as_ref()))
            {
                return false;
            }
            gate.held.retain(|_, until| *until >= now);
            for index in 0..2 {
                let (level, at) = &gate.ends[index];
                let Some(world) = level.upgrade() else {
                    return false;
                };
                if now.is_multiple_of(SECOND) {
                    world.place_portal_ticket(BlockPos::from(*at));
                    let packet = format!("gate {:.2} {:.2} {:.2}", at.x, at.y, at.z);
                    for viewer in allies(&world, *at, 64.) {
                        viewer.send_packet(message(&packet));
                    }
                }
                for user in allies(&world, *at, 5.) {
                    let vehicle = user.root_vehicle();
                    let (position, pressed) = vehicle.as_ref().map_or_else(
                        || (user.position(), user.is_crouching()),
                        |root| (root.position(), user.last_client_input().jump()),
                    );
                    if position.distance_squared(*at) <= 4.
                        && enter(&mut gate.held, user.id(), pressed, now)
                    {
                        travel(&user, &gate.ends[1 - index], false);
                    }
                }
            }
            true
        });
        self.gates.lock().extend(gates);
    }
    pub(super) fn station(&self, p: &Arc<Player>, w: &Arc<World>) {
        let here = p.position();
        if !rail(w, here) {
            report(p, "Stand on a rail to mark or use a station.");
            return;
        }
        let server = p.server();
        let Some(store) = &server.heritage else {
            return;
        };
        let Some(links) = store
            .records
            .lock()
            .get(&p.uuid())
            .map(|r| r.stations.clone())
        else {
            return;
        };
        for pair in &links {
            if let Some(i) = pair.iter().position(|pt| pt.matches(w, here)) {
                let dest = &pair[1 - i];
                if let Some(level) = server.worlds.values().find(|level| {
                    level.domain() == dest.domain && level.key.to_string() == dest.world
                }) {
                    travel(
                        p,
                        &(Arc::downgrade(level), DVec3::from_array(dest.position)),
                        true,
                    );
                } else {
                    report(p, "Station world unavailable.");
                }
                return;
            }
        }
        if links.len() >= MAX_LINKS {
            report(p, "All five rail links are in use.");
            return;
        }
        let mut routes = self.routes.lock();
        let key = (p.uuid(), Mining as u8);
        let local = (Arc::downgrade(w), here);
        if let Some(start) = routes.get(&key).cloned() {
            if matches_point(&start, w, here) {
                report(p, "Move to the second station first.");
                return;
            }
            let Some(origin) = start
                .0
                .upgrade()
                .filter(|level| level.domain() == w.domain())
            else {
                report(p, "Both stations must share a Steel domain.");
                return;
            };
            let pair = [Station::at(&origin, start.1), Station::at(w, here)];
            match store.add_station(p.uuid(), pair) {
                Ok(Some(count)) => {
                    routes.remove(&key);
                    report(
                        p,
                        &format!("Rail link {count}/5 saved. Cast at either end to travel."),
                    );
                }
                Ok(None) => report(p, "Cannot add another link at this station."),
                Err(err) => {
                    log::warn!("Unable to save Ancestry rail link: {err}");
                    report(p, "Rail link could not be saved. Try again.");
                }
            }
        } else {
            routes.insert(key, local);
            report(p, "First station marked. Cast again at a different rail.");
        }
    }
}

/// Both ends share the same latch. A held crouch at the destination cannot
/// immediately retrigger the return journey.
fn enter(held: &mut FxHashMap<i32, u64>, id: i32, crouched: bool, now: u64) -> bool {
    if !crouched {
        held.remove(&id);
        return false;
    }
    held.insert(id, now + SECOND).is_none()
}

#[cfg(test)]
mod tests {
    use super::{FxHashMap, enter};
    #[test]
    fn homeward_crossing_requires_release_at_either_end() {
        let mut held = FxHashMap::default();
        assert!(enter(&mut held, 1, true, 0));
        assert!(!enter(&mut held, 1, true, 0));
        assert!(enter(&mut held, 2, true, 0));
        for tick in 1..=40 {
            assert!(!enter(&mut held, 1, true, tick));
        }
        assert!(!enter(&mut held, 1, false, 41));
        assert!(enter(&mut held, 1, true, 42));
    }
}
