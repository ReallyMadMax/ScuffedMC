//! A King of Clouds crew is fixed at takeoff. Only players ride temporary
//! displays. Real animals remain world entities so they are never lost on save.
use super::{
    Arc, Cast, DVec3, Entity, LivingEntity, Player, PowerBook, SECOND, SharedEntity, Weak, World,
    WorldAabb, allies, caravan::Cargo, effect, shared::report,
};
use crate::entity::{
    RemovalReason,
    entities::{BlockDisplayEntity, Display, DisplayView},
    next_entity_id,
};
use std::sync::atomic::Ordering;
use steel_registry::{
    blocks::block_state_ext::BlockStateExt, vanilla_blocks as b, vanilla_entities,
};
use steel_utils::{BlockPos, BlockStateId, Direction};

const BOARD_RADIUS: f64 = 4.5;
const CLIMB_TICKS: u64 = 16;
const SPEED: f64 = 0.42;
const APPROACH: f64 = 0.35;
const GLIDE: i32 = 20 * 20;
const MAX_DROP: i32 = 48;
const MAX_LOAD: usize = 96;
const FRAME_TICKS: i32 = 2;

struct Fixture {
    entity: Weak<dyn Entity>,
    offset: DVec3,
}
impl Drop for Fixture {
    fn drop(&mut self) {
        if let Some(e) = self.entity.upgrade().filter(|e| !e.is_removed()) {
            e.set_removed(RemovalReason::Discarded);
        }
    }
}
impl Fixture {
    fn new(w: &Arc<World>, at: DVec3, offset: DVec3, state: BlockStateId) -> Option<Self> {
        let part = BlockDisplayEntity::new(
            &vanilla_entities::BLOCK_DISPLAY,
            next_entity_id(),
            at + offset,
            Arc::downgrade(w),
        );
        part.with_view(|mut view| {
            view.set_block_state(state);
            view.set_pos_rot_interpolation_duration(FRAME_TICKS);
        });
        part.base().temporary_summon.store(true, Ordering::Relaxed);
        part.set_invulnerable(true);
        let display: SharedEntity = Arc::new(part);
        let entity = Arc::downgrade(&display);
        w.try_add_entity(display).ok()?;
        Some(Self { entity, offset })
    }
    fn move_to(&self, at: DVec3) -> bool {
        self.entity
            .upgrade()
            .is_some_and(|e| !e.is_removed() && e.try_set_position(at + self.offset).is_ok())
    }
}
struct Rider {
    player: Weak<Player>,
    chair: Fixture,
    berth: DVec3,
}
impl Rider {
    fn aboard(&self) -> Option<Arc<Player>> {
        let p = self.player.upgrade()?;
        let chair = self.chair.entity.upgrade()?;
        (p.has_joined_world()
            && Entity::is_alive(p.as_ref())
            && !p.is_spectator()
            && p.vehicle().is_some_and(|v| Arc::ptr_eq(&v, &chair)))
        .then_some(p)
    }
}
impl Drop for Rider {
    fn drop(&mut self) {
        if let Some(p) = self.aboard() {
            p.reset_fall_distance();
            p.stop_riding();
        }
    }
}
struct Mount {
    horse: Weak<dyn Entity>,
    offset: DVec3,
    driver: Option<i32>,
}
impl Mount {
    fn aboard(&self, at: DVec3) -> Option<SharedEntity> {
        self.horse.upgrade().filter(|e| {
            e.is_alive()
                && !e.is_removed()
                && !e.is_passenger()
                && e.first_passenger().map(|r| r.id()) == self.driver
                && e.position().distance_squared(at + self.offset) < 16.
        })
    }
}
#[derive(Default)]
pub(super) struct Island {
    at: DVec3,
    riders: Vec<Rider>,
    mounts: Vec<Mount>,
    build: Option<Cargo>,
    blocks: Vec<Fixture>,
    approach: Option<DVec3>,
    jump: bool,
}
pub(super) fn safe(w: &World, entity: &dyn Entity, to: DVec3) -> bool {
    let pos = BlockPos::from(to);
    let delta = to - entity.position();
    w.is_block_ticking_chunk_loaded(pos)
        && w.is_in_world_bounds(pos)
        && w.is_in_world_bounds(pos.above())
        && w.world_border_snapshot()
            .is_within_bounds(entity.bounding_box().translate(delta))
        && entity.is_free(delta)
}

impl Island {
    fn board(&mut self, w: &Arc<World>, p: &Arc<Player>) -> bool {
        if p.is_passenger() || p.is_sleeping() || p.is_awaiting_teleport() {
            return false;
        }
        let offset = (p.position() - self.at).with_y(0.);
        let Some(mut chair) = Fixture::new(w, self.at, offset, b::AIR.default_state()) else {
            return false;
        };
        let Some(entity) = chair.entity.upgrade() else {
            return false;
        };
        if !p.start_riding_with_force(&entity, true) {
            return false;
        }
        chair.offset += p.vehicle_attachment_point(entity.as_ref())
            - entity.passenger_attachment_point(p.as_ref());
        chair.move_to(self.at);
        self.riders.push(Rider {
            player: Arc::downgrade(p),
            chair,
            berth: offset,
        });
        true
    }
    fn launch(
        &mut self,
        p: &Arc<Player>,
        w: &Arc<World>,
        book: &PowerBook,
    ) -> Result<(), &'static str> {
        self.at = p.position();
        self.jump = p.last_client_input().jump();
        if let Some((world, mark)) = book.camp_at(p, 0)
            && world.ptr_eq(&Arc::downgrade(w))
            && mark.distance_squared(self.at) <= 4.
        {
            let cargo = Cargo::building(p, w, BlockPos::from(mark))?;
            if cargo.len() > MAX_LOAD {
                return Err("Island · reduce the build to 96 blocks or fewer");
            }
            if cargo.len() > 0 {
                for (local, state) in cargo.layout() {
                    let offset = local + cargo.origin.0.as_dvec3() - self.at;
                    // Chests are block-entity rendered. Use a barrel for their airborne model.
                    let visual = if [&b::CHEST, &b::TRAPPED_CHEST, &b::ENDER_CHEST]
                        .contains(&state.get_block())
                    {
                        b::BARREL.default_state()
                    } else {
                        state
                    };
                    self.blocks.push(
                        Fixture::new(w, self.at, offset, visual)
                            .ok_or("Island · could not lift the build")?,
                    );
                }
                self.build = Some(cargo);
            }
        }
        if !self.board(w, p) {
            return Err("Island · stand on foot to take the helm");
        }
        let crew = allies(w, self.at, BOARD_RADIUS);
        for q in &crew {
            if q.id() != p.id() && !q.is_crouching() && self.board(w, q) {
                report(q, "King of Clouds · crouch to disembark with Slow Falling");
            }
        }
        let bounds = WorldAabb::of_size(self.at, 2. * BOARD_RADIUS, 4., 2. * BOARD_RADIUS);
        for e in w.get_entities_in_aabb_matching(&bounds, |e| {
            e.as_abstract_horse().is_some()
                || (e.is_vehicle() && e.is_living_entity() && e.as_player().is_none())
        }) {
            if !e.is_alive()
                || e.is_passenger()
                || e.as_leashable().is_some_and(|a| a.is_leashed())
                || e.position().distance(self.at) > BOARD_RADIUS
            {
                continue;
            }
            let driver = e.first_passenger().map(|r| r.id());
            let invited = match driver {
                Some(id) => crew.iter().any(|q| q.id() == id && !q.is_crouching()),
                None => e.as_abstract_horse().is_some_and(|m| {
                    m.is_tamed()
                        && m.owner_reference().is_some_and(|owner| {
                            self.riders
                                .iter()
                                .filter_map(Rider::aboard)
                                .any(|q| q.uuid() == owner.uuid())
                        })
                }),
            };
            if invited {
                self.mounts.push(Mount {
                    horse: Arc::downgrade(&e),
                    offset: (e.position() - self.at).with_y(0.),
                    driver,
                });
            }
        }
        report(
            p,
            &format!(
                "Island · crew {} · mounts {} · blocks {} · W fly · jump land",
                self.riders.len(),
                self.mounts.len(),
                self.blocks.len()
            ),
        );
        Ok(())
    }
    fn landing(&self, w: &World) -> Option<DVec3> {
        let top = BlockPos::from(self.at);
        (0..=MAX_DROP).find_map(|depth| {
            let floor = top.offset(0, -depth - 1, 0);
            if !w.is_in_world_bounds(floor)
                || !w.is_loaded(floor)
                || !w
                    .get_block_state(floor)
                    .is_face_sturdy_at(floor, Direction::Up)
            {
                return None;
            }
            Some(floor.get_center() + DVec3::Y * 0.5)
        })
    }
    fn step(&mut self, p: &Arc<Player>, w: &Arc<World>, book: &PowerBook, age: u64) -> bool {
        if self.riders.first().and_then(Rider::aboard).is_none() {
            return false;
        }
        self.riders.retain(|r| r.aboard().is_some());
        self.mounts.retain(|m| m.aboard(self.at).is_some());
        if age.is_multiple_of(SECOND) {
            if let Some(build) = &self.build {
                // The return end of the moving camp stays active until landing.
                w.place_portal_ticket(build.origin);
            }
            for q in self.riders.iter().filter_map(Rider::aboard) {
                effect(q.as_ref(), effect::SLOW_FALLING, GLIDE, 0);
                q.reset_fall_distance();
            }
            for horse in self.mounts.iter().filter_map(|m| m.aboard(self.at)) {
                if let Some(l) = horse.as_living_entity() {
                    effect(l, effect::SLOW_FALLING, GLIDE, 0);
                }
                for rider in horse.passengers() {
                    if let Some(l) = rider.as_living_entity() {
                        effect(l, effect::SLOW_FALLING, GLIDE, 0);
                    }
                }
            }
        }
        let keys = p.last_client_input();
        if keys.jump() && !self.jump && age >= CLIMB_TICKS {
            self.approach = self.landing(w);
            if self.approach.is_none() {
                report(p, "Island · fly lower over solid ground")
            }
        }
        self.jump = keys.jump();
        let motion = if age < CLIMB_TICKS {
            DVec3::Y * APPROACH
        } else if let Some(end) = self.approach {
            (end - self.at).clamp_length_max(APPROACH)
        } else if keys.forward() {
            p.look_angle() * SPEED
        } else {
            DVec3::ZERO
        };
        let mut next = self.at + motion;
        let blocked = self.riders.iter().any(|r| {
            r.aboard()
                .is_some_and(|q| !safe(w, q.as_ref(), next + r.berth))
        }) || self.mounts.iter().any(|m| {
            m.aboard(self.at)
                .is_some_and(|e| !safe(w, e.as_ref(), next + m.offset))
        });
        if blocked {
            if self.approach.take().is_some() || age.is_multiple_of(SECOND) {
                report(p, "Island · path blocked, steer clear");
            }
            next = self.at;
        }
        for r in &self.riders {
            if !r.chair.move_to(next) {
                return false;
            }
        }
        for part in &self.blocks {
            if !part.move_to(next) {
                return false;
            }
        }
        for m in &self.mounts {
            if let Some(e) = m.aboard(self.at) {
                let dest = next + m.offset;
                if e.try_set_position(dest).is_err() {
                    return false;
                }
                e.set_velocity(DVec3::ZERO);
                e.reset_fall_distance();
                if let Some(driver) = e.controlling_passenger()
                    && let Some(user) = driver.as_player()
                {
                    user.send_packet(Player::move_vehicle_packet_from_entity(e.as_ref()));
                }
            }
        }
        self.at = next;
        if self
            .approach
            .is_some_and(|end| end.distance_squared(next) < 1e-6)
        {
            self.approach = None;
            if let Some(build) = &self.build {
                let dest = BlockPos::from(next);
                if let Err(reason) = build.land(p, w, dest) {
                    report(p, reason);
                    return true;
                }
                book.forget_carried_camp(p, w, build.origin);
                book.mark_camp(p, w, next);
            }
            report(p, "King of Clouds · landed");
            return false;
        }
        true
    }
}
impl PowerBook {
    pub(crate) fn carries_vehicle(&self, vehicle: i32) -> bool {
        self.running.lock().iter().any(|cast| {
            cast.island.mounts.iter().any(|mount| {
                mount
                    .aboard(cast.island.at)
                    .is_some_and(|e| e.id() == vehicle)
            })
        })
    }
}

impl Cast {
    pub(super) fn fly_island(&mut self, p: &Arc<Player>, w: &Arc<World>, book: &PowerBook) {
        if self.age == 0
            && let Err(why) = self.island.launch(p, w, book)
        {
            report(p, why);
            self.duration = 0;
            return;
        }
        if !self.island.step(p, w, book, self.age) {
            self.duration = self.age;
            return;
        }
        self.cloud_island(self.island.at, w);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        behavior::init_behaviors,
        chunk::{chunk_holder::TickingReadiness, chunk_ticket_manager::ChunkTicketLevel},
        entity::{ENTITIES, init_entities},
        player::{ResetReason, player_data::PersistentPlayerData},
        test_support::{TestPlayerBuilder, fresh_test_world, insert_ready_full_chunk},
    };
    use steel_protocol::packets::game::SPlayerInput;
    use steel_registry::init_vanilla_registry;
    use steel_utils::{ChunkPos, types::UpdateFlags};

    #[test]
    fn carries_crew_and_owned_mount_but_leaves_wild_horse_and_dismounted_guests() {
        init_vanilla_registry();
        init_behaviors();
        init_entities();
        let fixture = fresh_test_world("cloud_crew");
        let w = &fixture.world;
        let chunk = ChunkPos::new(0, 0);
        let holder = insert_ready_full_chunk(w, chunk);
        holder.set_simulation_level(Some(ChunkTicketLevel::ENTITY_TICKING_CHUNK));
        holder.transition_ticking_readiness(TickingReadiness::EntityTicking);
        w.update_entity_chunk_visibility(chunk, holder.entity_visibility());
        let at = DVec3::new(5.5, 65., 5.5);
        let player = |name, pos| {
            let p = TestPlayerBuilder::new(Arc::clone(w), name, next_entity_id()).build();
            assert!(w.add_player(Arc::clone(&p), ResetReason::InitialJoin));
            let _ = p.mark_joined_world();
            p.try_set_position(pos).unwrap();
            p
        };
        let pilot = player("Pilot", at);
        let guest = player("Guest", at + DVec3::X * 2.);
        let animal = |pos| {
            let e = ENTITIES
                .create(&vanilla_entities::HORSE, pos, Arc::downgrade(w))
                .unwrap();
            w.try_add_entity(Arc::clone(&e)).unwrap();
            e
        };
        let horse = animal(at - DVec3::X * 2.);
        let wild = animal(at - DVec3::Z * 3.);
        let owner: SharedEntity = Arc::<Player>::clone(&pilot);
        let pet = horse.as_abstract_horse().unwrap();
        pet.set_tamed(true);
        pet.set_owner(Some(&owner));
        let book = PowerBook::default();
        let mut flight = Island::default();
        flight.launch(&pilot, w, &book).unwrap();
        assert_eq!(flight.mounts.len(), 1);
        assert_eq!(flight.riders.len(), 2);
        assert!(pilot.is_passenger() && guest.is_passenger());
        assert!(
            PersistentPlayerData::from_player(&pilot)
                .root_vehicle
                .is_none()
        );
        for tick in 0..CLIMB_TICKS {
            assert!(flight.step(&pilot, w, &book, tick));
        }
        assert!(flight.at.y > at.y + 5.);
        assert_eq!(horse.position(), flight.at - DVec3::X * 2.);
        assert_eq!(wild.position(), at - DVec3::Z * 3.);
        guest.stop_riding();
        let hover = flight.at;
        assert!(flight.step(&pilot, w, &book, CLIMB_TICKS));
        assert_eq!(flight.riders.len(), 1);
        assert_eq!(flight.at, hover);
        const FORWARD: u8 = 1;
        const JUMP: u8 = 16;
        pilot.set_rotation((0., 0.));
        pilot.handle_player_input(SPlayerInput { flags: FORWARD });
        for tick in 17..=26 {
            assert!(flight.step(&pilot, w, &book, tick));
        }
        assert!(flight.at.z > hover.z + 4.);
        assert_eq!(horse.position(), flight.at - DVec3::X * 2.);
        let floor = BlockPos::from(flight.at.with_y(at.y)).below();
        w.set_block(floor, b::STONE.default_state(), UpdateFlags::UPDATE_ALL);
        pilot.handle_player_input(SPlayerInput { flags: JUMP });
        assert!((27..=50).any(|tick| !flight.step(&pilot, w, &book, tick)));
        assert_eq!(flight.at, floor.get_center() + DVec3::Y * 0.5);
        drop(flight);
        assert!(!pilot.is_passenger());
        assert!(!horse.is_removed() && !horse.is_passenger());
    }
}
