//! Yggdrasil links a temporary party's session waymarks without moving
//! actual blocks. Routes and invitations expire with the summoning cast.
use super::{
    Arc, DVec3, Entity, FxHashMap, Player, PowerBook, SECOND, Weak, World, allies, message,
    shared::report,
    travel::{Point, travel},
};
use std::f64::consts::TAU;
use steel_registry::{
    data_components::vanilla_components::CUSTOM_NAME, item_stack::ItemStack, vanilla_items,
};
use steel_utils::BlockPos;
use text_components::TextComponent;

#[derive(Default)]
pub(super) struct Grove {
    members: Vec<Weak<Player>>,
    paths: Vec<(Point, String)>,
    held: FxHashMap<i32, bool>,
    pending: FxHashMap<i32, (Point, u64)>,
    fed: Vec<uuid::Uuid>,
}

// Divide a full turn into equal sectors, centered on north for camp one.
fn route(look: DVec3, count: usize) -> Option<usize> {
    if count == 0 {
        return None;
    }
    let angle = look.x.atan2(-look.z).rem_euclid(TAU);
    Some((angle * count as f64 / TAU).round() as usize % count)
}

fn close(point: &Point, world: &Arc<World>, feet: DVec3, range: f64) -> bool {
    point.0.ptr_eq(&Arc::downgrade(world)) && feet.distance_squared(point.1) < range * range
}

impl Grove {
    pub(super) fn harvest(&mut self, w: &Arc<World>, base: DVec3) {
        for ally in allies(w, base, 32.) {
            if self.fed.contains(&ally.uuid()) {
                continue;
            }
            let mut apple = ItemStack::new(&vanilla_items::GOLDEN_APPLE);
            apple.set(CUSTOM_NAME, TextComponent::from("Fruit of the World Tree"));
            if ally.inventory.lock().add_or_return(apple).is_empty() {
                self.fed.push(ally.uuid());
                report(&ally, "World Tree · golden fruit harvested");
            }
        }
    }

    fn invite(&mut self, owner: &Arc<Player>, w: &Arc<World>, base: DVec3, book: &PowerBook) {
        let mut group = allies(w, base, 16.);
        group.sort_by_key(|p| (p.id() != owner.id(), p.id()));
        for member in group {
            // The Druid shares their own camps by casting. Other players
            // opt in to the link by crouching at the moment of summoning.
            if member.id() != owner.id() && !member.is_crouching() {
                continue;
            }
            self.held.insert(member.id(), member.is_crouching());
            self.members.push(Arc::downgrade(&member));
            for idx in 0..3 {
                let Some(point) = book.camp_at(&member, idx) else {
                    break;
                };
                let Some(level) = point.0.upgrade() else {
                    continue;
                };
                if level.domain() != w.domain()
                    || close(&point, w, base, 6.)
                    || self
                        .paths
                        .iter()
                        .any(|(existing, _)| close(existing, &level, point.1, 4.))
                {
                    continue;
                }
                let dimension = level.key.to_string();
                let label = dimension
                    .strip_prefix("minecraft:")
                    .unwrap_or(&dimension)
                    .replace('_', " ");
                self.paths.push((
                    point,
                    format!("{} #{} · {label}", member.gameprofile.name(), idx + 1),
                ));
            }
        }
        for member in self.members.iter().filter_map(Weak::upgrade) {
            report(
                &member,
                &format!(
                    "Yggdrasil · {} camps linked · turn at the trunk to choose",
                    self.paths.len()
                ),
            );
        }
    }

    pub(super) fn connect(
        &mut self,
        owner: &Arc<Player>,
        w: &Arc<World>,
        base: DVec3,
        book: &PowerBook,
        age: u64,
    ) {
        if age == 0 {
            self.invite(owner, w, base, book);
        }
        let home = (Arc::downgrade(w), base);
        if age.is_multiple_of(SECOND) {
            w.place_portal_ticket(BlockPos::from(base));
            for (point, _) in &self.paths {
                if point.0.strong_count() > 0 {
                    let at = point.1;
                    for user in self.members.iter().filter_map(Weak::upgrade) {
                        if close(point, &user.get_world(), user.position(), 48.) {
                            user.send_packet(message(&format!(
                                "gate {:.2} {:.2} {:.2}",
                                at.x, at.y, at.z
                            )));
                        }
                    }
                }
            }
        }
        for user in self.members.iter().filter_map(Weak::upgrade) {
            if !user.has_joined_world()
                || !user.is_alive()
                || user.is_spectator()
                || user.is_awaiting_teleport()
            {
                continue;
            }
            let down = user.is_crouching();
            let pressed = !self.held.insert(user.id(), down).unwrap_or(false) && down;
            let level = user.get_world();
            let feet = user.position();
            let target = if close(&home, &level, feet, 3.) {
                let Some(index) = route(user.look_angle(), self.paths.len()) else {
                    if pressed {
                        report(
                            &user,
                            "Mark a camp away from the trunk with Waymark before summoning",
                        );
                    }
                    continue;
                };
                let (point, label) = &self.paths[index];
                if age.is_multiple_of(10) && !down {
                    if let Some(destination) = point.0.upgrade() {
                        destination.place_portal_ticket(BlockPos::from(point.1));
                    }
                    report(
                        &user,
                        &format!(
                            "{}/{} · {label} · crouch to travel",
                            index + 1,
                            self.paths.len()
                        ),
                    );
                }
                point
            } else if self
                .paths
                .iter()
                .any(|(point, _)| close(point, &level, feet, 3.))
            {
                if age.is_multiple_of(SECOND) && !down {
                    report(&user, "Yggdrasil · crouch to return to the tree");
                }
                &home
            } else {
                self.pending.remove(&user.id());
                continue;
            };
            let waiting = self.pending.remove(&user.id()).filter(|(point, until)| {
                age < *until && point.0.ptr_eq(&target.0) && point.1 == target.1
            });
            if (pressed || waiting.is_some())
                && !user.is_passenger()
                && let Some(destination) = target.0.upgrade()
            {
                let pos = BlockPos::from(target.1);
                destination.place_portal_ticket(pos);
                if destination.is_loaded(pos) {
                    travel(&user, target, false);
                } else {
                    if pressed {
                        report(&user, "Yggdrasil · loading camp · stay near the root");
                        self.pending
                            .insert(user.id(), (target.clone(), age + 5 * SECOND));
                    } else if let Some(request) = waiting {
                        self.pending.insert(user.id(), request);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn facing_selects_every_camp_and_wraps_at_north() {
        assert_eq!(route(DVec3::X, 0), None);
        for n in 1..=36 {
            for i in 0..n {
                let theta = i as f64 * TAU / n as f64;
                assert_eq!(route(DVec3::new(theta.sin(), 0., -theta.cos()), n), Some(i));
            }
            assert_eq!(route(DVec3::new(-0.001, 0., -1.), n), Some(0));
        }
    }
}
