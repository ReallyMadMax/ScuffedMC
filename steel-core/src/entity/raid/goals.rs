//! The raider goals: vanilla `PatrollingMonster.LongDistancePatrolGoal`, `Raider`'s
//! banner, village and celebration goals, `PathfindToRaidGoal`, and the illagers'
//! `HoldGroundAttackGoal` and `RaiderOpenDoorGoal`.

use std::f64::consts::{FRAC_PI_2, PI};

use glam::DVec3;
use rustc_hash::FxHashMap;
use steel_registry::{RegistryEntry as _, vanilla_attributes, vanilla_entities, vanilla_poi_types};
use steel_utils::{BlockPos, Downcast as _};

use super::{Raider, Raids, is_ominous_banner};
use crate::chunk::heightmap::HeightmapType;
use crate::entity::ai::goal::random_pos::default_random_pos_towards;
use crate::entity::ai::goal::{Goal, GoalControls, OpenDoorGoal, reduced_tick_delay};
use crate::entity::ai::path::Path;
use crate::entity::ai::targeting::TargetingConditions;
use crate::entity::entities::ItemEntity;
use crate::entity::{Entity, LivingEntity, MobBase, PathfinderMob, SharedEntity};
use crate::inventory::equipment::EquipmentSlot;
use crate::poi::OccupationStatus;

/// Vanilla `NAVIGATION_FAILED_COOLDOWN`.
const NAVIGATION_FAILED_COOLDOWN: i64 = 200;
/// Vanilla `findPatrolCompanions`: companions within 16 blocks.
const PATROL_COMPANION_RADIUS: f64 = 16.0;
/// Vanilla's leader picks a new target within 10 blocks of the old one.
const PATROL_TARGET_REACHED: f64 = 10.0;
/// Vanilla `distance.yRot(90.0F).scale(0.4)`: patrols curve around their target.
const PATROL_CURVE_YAW: f64 = FRAC_PI_2;
const PATROL_CURVE_SCALE: f64 = 0.4;
/// Vanilla `normalize().scale(10.0)`: each patrol leg is ten blocks.
const PATROL_LEG_LENGTH: f64 = 10.0;
/// Vanilla `moveRandomly`: up to eight blocks around.
const RANDOM_MOVE_SPREAD: i32 = 16;
const RANDOM_MOVE_OFFSET: i32 = 8;

/// Vanilla `ObtainRaidLeaderBannerGoal`: banners up to 8 blocks above or below.
const BANNER_SEARCH_HEIGHT: f64 = 8.0;
/// Vanilla's unreachable banners are skipped for 30 seconds.
const UNREACHABLE_BANNER_TICKS: i64 = 600;
const BANNER_SPEED: f64 = 1.15;
/// Vanilla `closerThan(mob, 1.414)`.
const BANNER_PICKUP_DISTANCE: f64 = 1.414;

/// Vanilla `PathfindToRaidGoal.RECRUITMENT_SEARCH_TICK_DELAY`.
const RECRUITMENT_SEARCH_TICK_DELAY: i32 = 20;
const RECRUITMENT_RADIUS: f64 = 16.0;
const PATHFIND_TO_RAID_SPEED: f64 = 1.0;
const TOWARDS_RAID_HORIZONTAL: i32 = 15;
const TOWARDS_RAID_VERTICAL: i32 = 4;

/// Vanilla `RaiderMoveThroughVillageGoal`: homes within 48 blocks, remembering three.
const VILLAGE_HOME_RADIUS: i32 = 48;
const MAX_VISITED_HOMES: usize = 2;
const TOWARDS_HOME_HORIZONTAL: i32 = 16;
const TOWARDS_HOME_FALLBACK_HORIZONTAL: i32 = 8;
const TOWARDS_HOME_VERTICAL: i32 = 7;
/// Vanilla `(float) (Math.PI / 10)`.
const TOWARDS_HOME_ANGLE: f64 = PI / 10.0;

/// Vanilla `RaiderCelebration`: a sound now and then, and hops.
const CELEBRATE_SOUND_DELAY: i32 = 100;
const CELEBRATE_JUMP_DELAY: i32 = 50;

/// Vanilla `registerGoals` speeds: the patrol (leaders slower), and the village roam
/// that stops a block from each home.
const PATROL_SPEED: f64 = 0.7;
const PATROL_LEADER_SPEED: f64 = 0.595;
const MOVE_THROUGH_VILLAGE_SPEED: f64 = 1.05;
const MOVE_THROUGH_VILLAGE_DISTANCE: i32 = 1;

/// Vanilla `HoldGroundAttackGoal`: raiders within 8 blocks hear the shout.
const SHOUT_RANGE: f64 = 8.0;
const HOLD_GROUND_LOOK_ROT: f32 = 30.0;
const HOLD_GROUND_AMBIENT_CHANCE: i32 = 50;

fn raider_of(mob: &dyn PathfinderMob) -> Option<&dyn Raider> {
    mob.as_raider()
}

/// Vanilla `setLookAt(entity, yMax, xMax)` for a living target.
fn look_at(mob: &dyn PathfinderMob, target: &SharedEntity, rot: f32) {
    let position = target.position();
    mob.mob_base().controls().lock().look_control.set_look_at(
        DVec3::new(position.x, target.get_eye_y(), position.z),
        rot,
        rot,
    );
}

/// Vanilla `PatrollingMonster.LongDistancePatrolGoal`: a patrol walks toward its target
/// in ten-block legs behind its leader, who picks a new target on arrival.
pub(crate) struct LongDistancePatrolGoal {
    speed_modifier: f64,
    leader_speed_modifier: f64,
    cooldown_until: i64,
}

impl LongDistancePatrolGoal {
    pub(crate) const fn new(speed_modifier: f64, leader_speed_modifier: f64) -> Self {
        Self {
            speed_modifier,
            leader_speed_modifier,
            cooldown_until: -1,
        }
    }

    fn find_patrol_companions(mob: &dyn PathfinderMob) -> Vec<SharedEntity> {
        let Some(world) = mob.level() else {
            return Vec::new();
        };
        let id = mob.id();
        world.get_entities_in_aabb_matching(
            &mob.bounding_box().inflate(PATROL_COMPANION_RADIUS),
            |entity| entity.id() != id && entity.as_raider().is_some_and(Raider::can_join_patrol),
        )
    }

    fn move_randomly(&self, mob: &dyn PathfinderMob) -> bool {
        let Some(world) = mob.level() else {
            return false;
        };
        let offset = mob.block_position().offset(
            -RANDOM_MOVE_OFFSET + rand::random_range(0..RANDOM_MOVE_SPREAD),
            0,
            -RANDOM_MOVE_OFFSET + rand::random_range(0..RANDOM_MOVE_SPREAD),
        );
        let target = world.heightmap_pos(HeightmapType::MotionBlockingNoLeaves, offset);
        mob.move_to_pos(block_target(target), self.speed_modifier)
    }
}

/// Vanilla `navigation.moveTo(pos.getX(), pos.getY(), pos.getZ(), speed)`.
fn block_target(pos: BlockPos) -> DVec3 {
    DVec3::new(f64::from(pos.x()), f64::from(pos.y()), f64::from(pos.z()))
}

impl Goal for LongDistancePatrolGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::MOVE
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        let (Some(raider), Some(world)) = (raider_of(mob), mob.level()) else {
            return false;
        };
        let on_cooldown = world.game_time() < self.cooldown_until;
        raider.is_patrolling()
            && mob.target().is_none()
            && !mob.has_controlling_passenger()
            && raider.has_patrol_target()
            && !on_cooldown
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, _entity: &SharedEntity) {
        let (Some(raider), Some(world)) = (raider_of(mob), mob.level()) else {
            return;
        };
        let leader = raider.is_patrol_leader();
        if !mob.mob_base().navigation().lock().is_done() {
            return;
        }
        let companions = Self::find_patrol_companions(mob);
        let Some(patrol_target) = raider.patrol_target() else {
            return;
        };
        if raider.is_patrolling() && companions.is_empty() {
            raider.set_patrolling(false);
        } else if leader
            && patrol_target.closer_to_center_than(mob.position(), PATROL_TARGET_REACHED)
        {
            raider.find_patrol_target();
        } else {
            let long_distance_target = patrol_target.get_bottom_center();
            let self_pos = mob.position();
            let distance = self_pos - long_distance_target;
            let curved =
                rotate_y(distance, PATROL_CURVE_YAW) * PATROL_CURVE_SCALE + long_distance_target;
            let move_target =
                (curved - self_pos).normalize_or_zero() * PATROL_LEG_LENGTH + self_pos;
            let path_target = world.heightmap_pos(
                HeightmapType::MotionBlockingNoLeaves,
                BlockPos::containing(move_target.x, move_target.y, move_target.z),
            );
            let speed = if leader {
                self.leader_speed_modifier
            } else {
                self.speed_modifier
            };
            if !mob.move_to_pos(block_target(path_target), speed) {
                self.move_randomly(mob);
                self.cooldown_until = world.game_time() + NAVIGATION_FAILED_COOLDOWN;
            } else if leader {
                for companion in companions {
                    if let Some(companion) = companion.as_raider() {
                        companion.set_patrol_target(path_target);
                    }
                }
            }
        }
    }
}

/// Vanilla `Vec3.yRot(angle)`.
fn rotate_y(v: DVec3, angle: f64) -> DVec3 {
    let angle = angle as f32;
    let (sin, cos) = (f64::from(angle.sin()), f64::from(angle.cos()));
    DVec3::new(v.x * cos + v.z * sin, v.y, v.z * cos - v.x * sin)
}

/// Vanilla `Raider.ObtainRaidLeaderBannerGoal`: with the wave's leader gone, a raider
/// walks to a dropped ominous banner and takes up the lead.
pub(crate) struct ObtainRaidLeaderBannerGoal {
    unreachable_banner_cache: FxHashMap<i32, i64>,
    path_to_banner: Option<Path>,
    pursued_banner: Option<SharedEntity>,
}

impl ObtainRaidLeaderBannerGoal {
    pub(crate) fn new() -> Self {
        Self {
            unreachable_banner_cache: FxHashMap::default(),
            path_to_banner: None,
            pursued_banner: None,
        }
    }

    fn cannot_pick_up_banner(raider: &dyn Raider) -> bool {
        let Some(raid) = raider.current_raid().filter(|raid| raid.is_active()) else {
            return true;
        };
        if raid.is_over() || !raider.can_be_leader() {
            return true;
        }
        if is_ominous_banner(&raider.equipment_in_slot(EquipmentSlot::Head)) {
            return true;
        }
        raid.leader(raider.wave()).is_some_and(|leader| {
            leader
                .as_living_entity()
                .is_some_and(LivingEntity::is_alive)
        })
    }

    fn is_allowed_banner(entity: &dyn Entity) -> bool {
        entity.downcast_ref::<ItemEntity>().is_some_and(|item| {
            !item.has_pickup_delay() && item.is_alive() && is_ominous_banner(&item.get_item())
        })
    }
}

impl Goal for ObtainRaidLeaderBannerGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::MOVE
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        let (Some(raider), Some(world)) = (raider_of(mob), mob.level()) else {
            return false;
        };
        if Self::cannot_pick_up_banner(raider) {
            return false;
        }
        let follow_range = mob
            .attributes()
            .lock()
            .get_value(vanilla_attributes::FOLLOW_RANGE)
            .unwrap_or(0.0);
        let now = world.game_time();
        let mut temp_cache = FxHashMap::default();
        let banners = world.get_entities_in_aabb_matching(
            &mob.bounding_box()
                .inflate_xyz(follow_range, BANNER_SEARCH_HEIGHT, follow_range),
            Self::is_allowed_banner,
        );
        for banner in banners {
            let unreachable_until = self
                .unreachable_banner_cache
                .get(&banner.id())
                .copied()
                .unwrap_or(i64::MIN);
            if now < unreachable_until {
                temp_cache.insert(banner.id(), unreachable_until);
                continue;
            }
            if let Some(path) = mob.create_path_to(banner.block_position(), 1)
                && path.can_reach()
            {
                self.path_to_banner = Some(path);
                self.pursued_banner = Some(banner);
                return true;
            }
            temp_cache.insert(banner.id(), now + UNREACHABLE_BANNER_TICKS);
        }
        self.unreachable_banner_cache = temp_cache;
        false
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        let Some(raider) = raider_of(mob) else {
            return false;
        };
        let (Some(banner), Some(_)) = (&self.pursued_banner, &self.path_to_banner) else {
            return false;
        };
        if banner.is_removed() {
            return false;
        }
        !mob.mob_base().navigation().lock().is_done() && !Self::cannot_pick_up_banner(raider)
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        mob.move_to_path(self.path_to_banner.clone(), BANNER_SPEED);
    }

    fn stop(&mut self, _mob: &dyn PathfinderMob) {
        self.path_to_banner = None;
        self.pursued_banner = None;
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, _entity: &SharedEntity) {
        let (Some(banner), Some(world)) = (&self.pursued_banner, mob.level()) else {
            return;
        };
        if banner.position().distance_squared(mob.position())
            < BANNER_PICKUP_DISTANCE * BANNER_PICKUP_DISTANCE
            && let Some(item) = banner.downcast_ref::<ItemEntity>()
        {
            mob.pick_up_item(&world, item);
        }
    }
}

/// Vanilla `PathfindToRaidGoal`: a raider outside the village heads for the raid's
/// center, recruiting raiders it passes.
pub(crate) struct PathfindToRaidGoal {
    recruitment_tick: i32,
}

impl PathfindToRaidGoal {
    pub(crate) const fn new() -> Self {
        Self {
            recruitment_tick: 0,
        }
    }

    fn should_run(mob: &dyn PathfinderMob, raider: &dyn Raider) -> bool {
        let Some(world) = mob.level() else {
            return false;
        };
        raider.has_active_raid()
            && raider.current_raid().is_some_and(|raid| !raid.is_over())
            && !world.is_village(mob.block_position())
    }
}

impl Goal for PathfindToRaidGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::MOVE
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        let Some(raider) = raider_of(mob) else {
            return false;
        };
        mob.target().is_none() && !mob.has_controlling_passenger() && Self::should_run(mob, raider)
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        raider_of(mob).is_some_and(|raider| Self::should_run(mob, raider))
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, _entity: &SharedEntity) {
        let (Some(raider), Some(world)) = (raider_of(mob), mob.level()) else {
            return;
        };
        let Some(raid) = raider.current_raid().filter(|raid| raid.is_active()) else {
            return;
        };
        if mob.tick_count() > self.recruitment_tick {
            self.recruitment_tick = mob.tick_count() + RECRUITMENT_SEARCH_TICK_DELAY;
            // Vanilla `recruitNearby`.
            if raid.is_active() {
                let nearby = world.get_entities_in_aabb_matching(
                    &mob.bounding_box().inflate(RECRUITMENT_RADIUS),
                    |entity| {
                        entity.as_raider().is_some_and(|other| {
                            !other.has_active_raid() && Raids::can_join_raid(other)
                        })
                    },
                );
                for other in nearby {
                    raid.join_raid(&world, raid.groups_spawned(), &other, None, true);
                }
            }
        }
        if !mob.is_path_finding()
            && let Some(towards) = default_random_pos_towards(
                mob,
                TOWARDS_RAID_HORIZONTAL,
                TOWARDS_RAID_VERTICAL,
                raid.center().get_bottom_center(),
                FRAC_PI_2,
            )
        {
            mob.move_to_pos(towards, PATHFIND_TO_RAID_SPEED);
        }
    }
}

/// Vanilla `Raider.RaiderMoveThroughVillageGoal`: in the village, raiders roam from
/// home to home.
pub(crate) struct RaiderMoveThroughVillageGoal {
    speed_modifier: f64,
    poi_pos: BlockPos,
    visited: Vec<BlockPos>,
    distance_to_poi: i32,
    stuck: bool,
}

impl RaiderMoveThroughVillageGoal {
    pub(crate) const fn new(speed_modifier: f64, distance_to_poi: i32) -> Self {
        Self {
            speed_modifier,
            poi_pos: BlockPos::ZERO,
            visited: Vec::new(),
            distance_to_poi,
            stuck: false,
        }
    }

    fn is_valid_raid(raider: &dyn Raider) -> bool {
        raider.has_active_raid() && raider.current_raid().is_some_and(|raid| !raid.is_over())
    }

    /// Vanilla `hasSuitablePoi`: a random unvisited home nearby.
    fn has_suitable_poi(&mut self, mob: &dyn PathfinderMob) -> bool {
        let Some(world) = mob.level() else {
            return false;
        };
        let home = &vanilla_poi_types::HOME;
        let homes: Vec<BlockPos> = world
            .poi_storage
            .lock()
            .get_in_range(
                &|poi_type| poi_type == home.id(),
                mob.block_position(),
                VILLAGE_HOME_RADIUS,
                OccupationStatus::Any,
            )
            .into_iter()
            .map(|(pos, _)| pos)
            .filter(|pos| !self.visited.contains(pos))
            .collect();
        if homes.is_empty() {
            return false;
        }
        self.poi_pos = homes[rand::random_range(0..homes.len())];
        true
    }
}

impl Goal for RaiderMoveThroughVillageGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::MOVE
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        if self.visited.len() > MAX_VISITED_HOMES {
            self.visited.remove(0);
        }
        let Some(raider) = raider_of(mob) else {
            return false;
        };
        Self::is_valid_raid(raider) && self.has_suitable_poi(mob) && mob.target().is_none()
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        if mob.mob_base().navigation().lock().is_done() {
            return false;
        }
        let reach = f64::from(mob.base().dimensions().width) + f64::from(self.distance_to_poi);
        mob.target().is_none()
            && !self.poi_pos.closer_to_center_than(mob.position(), reach)
            && !self.stuck
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        if self
            .poi_pos
            .closer_to_center_than(mob.position(), f64::from(self.distance_to_poi))
        {
            self.visited.push(self.poi_pos);
        }
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        mob.set_no_action_time(0);
        mob.move_to_pos(block_target(self.poi_pos), self.speed_modifier);
        self.stuck = false;
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, _entity: &SharedEntity) {
        if !mob.mob_base().navigation().lock().is_done() {
            return;
        }
        let poi = self.poi_pos.get_bottom_center();
        let next = default_random_pos_towards(
            mob,
            TOWARDS_HOME_HORIZONTAL,
            TOWARDS_HOME_VERTICAL,
            poi,
            TOWARDS_HOME_ANGLE,
        )
        .or_else(|| {
            default_random_pos_towards(
                mob,
                TOWARDS_HOME_FALLBACK_HORIZONTAL,
                TOWARDS_HOME_VERTICAL,
                poi,
                FRAC_PI_2,
            )
        });
        match next {
            Some(next) => {
                mob.move_to_pos(next, self.speed_modifier);
            }
            None => self.stuck = true,
        }
    }
}

/// Vanilla `Raider.RaiderCelebration`: after a won raid, raiders cheer and hop.
pub(crate) struct RaiderCelebrationGoal;

impl Goal for RaiderCelebrationGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::MOVE
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        let Some(raider) = raider_of(mob) else {
            return false;
        };
        LivingEntity::is_alive(mob)
            && mob.target().is_none()
            && raider.current_raid().is_some_and(|raid| raid.is_loss())
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        if let Some(raider) = raider_of(mob) {
            raider.set_celebrating(true);
        }
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        if let Some(raider) = raider_of(mob) {
            raider.set_celebrating(false);
        }
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, _entity: &SharedEntity) {
        let Some(raider) = raider_of(mob) else {
            return;
        };
        if !mob.is_silent() && rand::random_range(0..reduced_tick_delay(CELEBRATE_SOUND_DELAY)) == 0
        {
            mob.make_sound(Some(raider.celebrate_sound()));
        }
        if !mob.is_passenger()
            && rand::random_range(0..reduced_tick_delay(CELEBRATE_JUMP_DELAY)) == 0
        {
            mob.mob_base().controls().lock().jump_control.jump();
        }
    }
}

/// Vanilla `Raider.HoldGroundAttackGoal`: a patrolling illager that spots a target
/// stands still and rallies the raiders around it, then charges once close.
pub(crate) struct HoldGroundAttackGoal {
    hostile_radius_sqr: f64,
}

impl HoldGroundAttackGoal {
    pub(crate) fn new(hostile_radius: f32) -> Self {
        Self {
            hostile_radius_sqr: f64::from(hostile_radius * hostile_radius),
        }
    }

    /// Vanilla `getNearbyEntities(Raider.class, shoutTargeting, mob, box.inflate(8))`.
    fn nearby_raiders(mob: &dyn PathfinderMob) -> Vec<SharedEntity> {
        let Some(world) = mob.level() else {
            return Vec::new();
        };
        let shout_targeting = TargetingConditions::for_non_combat()
            .range(SHOUT_RANGE)
            .ignore_line_of_sight()
            .ignore_invisibility_testing();
        world.get_entities_in_aabb_matching(&mob.bounding_box().inflate(SHOUT_RANGE), |entity| {
            entity.as_raider().is_some()
                && entity
                    .as_living_entity()
                    .is_some_and(|living| shout_targeting.test(&world, Some(mob), living))
        })
    }
}

impl Goal for HoldGroundAttackGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::MOVE | GoalControls::LOOK
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        let Some(raider) = raider_of(mob) else {
            return false;
        };
        let last_hurt_by_player = mob
            .last_hurt_by_mob()
            .is_some_and(|attacker| attacker.entity_type() == &vanilla_entities::PLAYER);
        raider.current_raid().is_none()
            && raider.is_patrolling()
            && mob.target().is_some()
            && !mob.is_aggressive()
            && !last_hurt_by_player
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        mob.mob_base().navigation().lock().stop();
        let target = mob.target();
        for other in Self::nearby_raiders(mob) {
            if let Some(other) = other.as_mob() {
                let _ = other.set_target(target.as_ref());
            }
        }
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        let Some(target) = mob.target() else {
            return;
        };
        for other in Self::nearby_raiders(mob) {
            if let Some(other) = other.as_mob() {
                let _ = other.set_target(Some(&target));
                other.set_aggressive(true);
            }
        }
        mob.set_aggressive(true);
    }

    fn requires_update_every_tick(&self) -> bool {
        true
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, _entity: &SharedEntity) {
        let Some(target) = mob.target() else {
            return;
        };
        if mob.position().distance_squared(target.position()) > self.hostile_radius_sqr {
            look_at(mob, &target, HOLD_GROUND_LOOK_ROT);
            if rand::random_range(0..HOLD_GROUND_AMBIENT_CHANCE) == 0 {
                mob.play_ambient_sound();
            }
        } else {
            mob.set_aggressive(true);
        }
    }
}

/// Vanilla `AbstractIllager.RaiderOpenDoorGoal`: illagers open doors only in a raid.
pub(crate) struct RaiderOpenDoorGoal {
    inner: OpenDoorGoal,
}

impl RaiderOpenDoorGoal {
    pub(crate) const fn new() -> Self {
        Self {
            inner: OpenDoorGoal::new(false),
        }
    }
}

impl Goal for RaiderOpenDoorGoal {
    fn controls(&self) -> GoalControls {
        self.inner.controls()
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.inner.can_use(mob) && raider_of(mob).is_some_and(Raider::has_active_raid)
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.inner.can_continue_to_use(mob)
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        self.inner.start(mob);
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        self.inner.stop(mob);
    }

    fn requires_update_every_tick(&self) -> bool {
        self.inner.requires_update_every_tick()
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, entity: &SharedEntity) {
        self.inner.tick(mob, entity);
    }
}

/// Vanilla `PatrollingMonster.registerGoals` and `Raider.registerGoals`.
pub(crate) fn register_raider_goals(mob_base: &MobBase) {
    let mut goals = mob_base.goal_selector().lock();
    goals.add_goal(
        4,
        LongDistancePatrolGoal::new(PATROL_SPEED, PATROL_LEADER_SPEED),
    );
    goals.add_goal(1, ObtainRaidLeaderBannerGoal::new());
    goals.add_goal(3, PathfindToRaidGoal::new());
    goals.add_goal(
        4,
        RaiderMoveThroughVillageGoal::new(
            MOVE_THROUGH_VILLAGE_SPEED,
            MOVE_THROUGH_VILLAGE_DISTANCE,
        ),
    );
    goals.add_goal(5, RaiderCelebrationGoal);
}
