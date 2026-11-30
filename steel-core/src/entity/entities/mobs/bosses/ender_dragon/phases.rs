//! Vanilla `EnderDragonPhase` and its phase instances: what the dragon is doing, as a
//! small state machine driven by [`EnderDragonEntity::phase_server_tick`].

use std::f64::consts::PI;
use std::sync::Arc;

use glam::DVec3;
use steel_math::{trig, wrap_degrees};
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::particle_type::{ParticleData, PowerParticleOption};
use steel_registry::{
    MobEffectInstance as RegistryMobEffectInstance, level_events, vanilla_entities,
    vanilla_mob_effects, vanilla_particle_types,
};
use steel_utils::BlockPos;

use super::EnderDragonEntity;
use super::nodes::{NODE_COUNT, OUTER_RING_NODES};
use crate::chunk::heightmap::HeightmapType;
use crate::entity::ai::node::Node;
use crate::entity::ai::path::Path;
use crate::entity::ai::targeting::TargetingConditions;
use crate::entity::damage::DamageSource;
use crate::entity::entities::{AreaEffectCloudEntity, DragonFireballEntity};
use crate::entity::{
    Entity, LivingEntity, Projectile as _, RemovalReason, SharedEntity, next_entity_id,
};
use crate::world::World;

/// Vanilla `AbstractDragonPhaseInstance.getFlySpeed`.
const DEFAULT_FLY_SPEED: f32 = 0.6;
const LANDING_FLY_SPEED: f32 = 1.5;
const CHARGE_FLY_SPEED: f32 = 3.0;
const DYING_FLY_SPEED: f32 = 3.0;
const HOVER_FLY_SPEED: f32 = 1.0;
/// Vanilla `getTurnSpeed`: `0.7F / dist / rotSpeed`, the distance capped at 40.
const TURN_SPEED_SCALE: f32 = 0.7;
const MAX_TURN_DISTANCE: f32 = 40.0;
/// Vanilla `distToTarget < 100.0 || distToTarget > 22500.0`: a fly target is reached
/// within ten blocks and abandoned past 150.
const TARGET_REACHED_SQR: f64 = 100.0;
const TARGET_LOST_SQR: f64 = 22_500.0;
/// Vanilla `navigateToNextPathNode`: targets wander up to twenty blocks above a node.
const NODE_HEIGHT_SPREAD: f32 = 20.0;
/// Vanilla `nextInt(8) == 0`: one new heading in eight flips the circling direction...
const TURN_AROUND_CHANCE: i32 = 8;
/// ...and skips six nodes ahead.
const TURN_AROUND_SKIP: usize = 6;
/// Vanilla `targetNodeIndex &= 7`: the middle ring has eight nodes.
const MIDDLE_RING_MASK: usize = 7;
/// Vanilla `distToCenterSqr(player) / 512.0`.
const STRAFE_DISTANCE_SCALE: f64 = 512.0;
/// Vanilla holding-pattern rolls without a player.
const DEFAULT_STRAFE_DISTANCE: f64 = 64.0;
/// Vanilla strafe: fire after this many lined-up ticks...
const FIREBALL_CHARGE_AMOUNT: i32 = 5;
/// ...at a target within 64 blocks...
const STRAFE_RANGE_SQR: f64 = 4096.0;
/// ...that is less than ten degrees off the dragon's heading.
const MAX_AIM_ANGLE: f32 = 10.0;
/// Vanilla `angleDegs += 0.5F`.
const AIM_ANGLE_BIAS: f32 = 0.5;
/// Vanilla strafe and attack target heights: `min(0.4F + dist / 80.0 - 1.0, 10.0)`.
const STRAFE_HEIGHT_BASE: f32 = 0.4;
const STRAFE_HEIGHT_DISTANCE: f64 = 80.0;
const STRAFE_MAX_HEIGHT: f64 = 10.0;
/// Vanilla takeoff and landing approach: aim 40 blocks out at y 105.
const FAR_NODE_DISTANCE: f64 = 40.0;
const FAR_NODE_Y: f64 = 105.0;
/// Vanilla takeoff: it leaves once ten blocks from the egg.
const TAKEOFF_DISTANCE: f64 = 10.0;
/// Vanilla landing: within a block of the egg it sits.
const LANDING_REACHED_SQR: f64 = 1.0;
/// Vanilla `FLAME_DURATION`.
const FLAME_DURATION: i32 = 200;
/// Vanilla `SITTING_FLAME_ATTACKS_COUNT`.
const SITTING_FLAME_ATTACKS: i32 = 4;
/// Vanilla `WARMUP_TIME`.
const FLAME_WARMUP: i32 = 10;
/// Vanilla breath cloud radius.
const FLAME_RADIUS: f32 = 5.0;
/// Vanilla `setPotionDurationScale(0.25F)`.
const BREATH_POTION_DURATION_SCALE: f32 = 0.25;
/// Vanilla `PowerParticleOption.create(DRAGON_BREATH, 1.0F)`.
const BREATH_PARTICLE_POWER: f32 = 1.0;
/// Vanilla `SITTING_SCANNING_IDLE_TICKS`.
const SCANNING_IDLE_TICKS: i32 = 100;
/// Vanilla scanning: the attack starts after this long with a player nearby.
const SCANNING_ATTACK_DELAY: i32 = 25;
/// Vanilla `SITTING_ATTACK_VIEW_RANGE`.
const SITTING_ATTACK_VIEW_RANGE: f64 = 20.0;
/// Vanilla `SITTING_ATTACK_Y_VIEW_RANGE`.
const SITTING_ATTACK_Y_VIEW_RANGE: f64 = 10.0;
/// Vanilla `SITTING_CHARGE_VIEW_RANGE`.
const SITTING_CHARGE_VIEW_RANGE: f64 = 150.0;
/// Vanilla scanning turn: up to 100 degrees.
const SCANNING_MAX_TURN: f64 = 100.0;
/// Vanilla `yRotA *= 0.8F`.
const Y_ROT_A_DAMPING: f32 = 0.8;
/// Vanilla `ROAR_DURATION`.
const ROAR_DURATION: i32 = 40;
/// Vanilla `CHARGE_RECOVERY_TIME`.
const CHARGE_RECOVERY_TIME: i32 = 10;
/// Vanilla `AbstractDragonSittingPhase.onHurt`: arrows and wind charges are set alight.
const DEFLECTED_IGNITE_SECONDS: f32 = 1.0;
const TICKS_PER_SECOND: f32 = 20.0;
/// Vanilla `level.levelEvent(null, 1017, ...)`: the dragon's shot.
const SHOOT_EVENT: i32 = level_events::SOUND_DRAGON_FIREBALL;
/// Vanilla `head.getY(0.5) + 0.5`.
const HALF: f64 = 0.5;

/// Vanilla `EnderDragonPhase`, in id order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DragonPhase {
    /// Circling the pillars.
    HoldingPattern,
    /// Flying at a player to shoot a fireball.
    StrafePlayer,
    /// Heading for the portal.
    LandingApproach,
    /// Descending onto the portal.
    Landing,
    /// Leaving the portal.
    Takeoff,
    /// Breathing on the portal.
    SittingFlaming,
    /// Looking around from the portal.
    SittingScanning,
    /// Roaring on the portal.
    SittingAttacking,
    /// Diving at a player.
    ChargingPlayer,
    /// Dying over the portal.
    Dying,
    /// Hanging still, the default.
    Hovering,
}

impl DragonPhase {
    const ALL: [Self; 11] = [
        Self::HoldingPattern,
        Self::StrafePlayer,
        Self::LandingApproach,
        Self::Landing,
        Self::Takeoff,
        Self::SittingFlaming,
        Self::SittingScanning,
        Self::SittingAttacking,
        Self::ChargingPlayer,
        Self::Dying,
        Self::Hovering,
    ];

    /// Vanilla `getId`.
    #[must_use]
    pub const fn id(self) -> i32 {
        self as i32
    }

    /// Vanilla `getById`: unknown ids hold pattern.
    #[must_use]
    pub fn from_id(id: i32) -> Self {
        usize::try_from(id)
            .ok()
            .and_then(|index| Self::ALL.get(index).copied())
            .unwrap_or(Self::HoldingPattern)
    }

    /// Vanilla `isSitting`.
    #[must_use]
    pub const fn is_sitting(self) -> bool {
        matches!(
            self,
            Self::SittingFlaming | Self::SittingScanning | Self::SittingAttacking | Self::Hovering
        )
    }

    /// Whether the phase is an `AbstractDragonSittingPhase` (hover only claims to sit).
    const fn shrugs_off_projectiles(self) -> bool {
        matches!(
            self,
            Self::SittingFlaming | Self::SittingScanning | Self::SittingAttacking
        )
    }

    /// Vanilla `getFlySpeed`.
    #[must_use]
    pub const fn fly_speed(self) -> f32 {
        match self {
            Self::Landing => LANDING_FLY_SPEED,
            Self::ChargingPlayer => CHARGE_FLY_SPEED,
            Self::Dying => DYING_FLY_SPEED,
            Self::Hovering => HOVER_FLY_SPEED,
            _ => DEFAULT_FLY_SPEED,
        }
    }

    /// Vanilla `getTurnSpeed`, from the dragon's horizontal speed.
    #[must_use]
    pub fn turn_speed(self, horizontal_speed: f64) -> f32 {
        let rot_speed = horizontal_speed as f32 + 1.0;
        let dist = rot_speed.min(MAX_TURN_DISTANCE);
        if self == Self::Landing {
            dist / rot_speed
        } else {
            TURN_SPEED_SCALE / dist / rot_speed
        }
    }
}

/// A phase that flies a node path (vanilla `currentPath` plus `targetLocation`).
#[derive(Default)]
struct PathFlight {
    path: Option<Path>,
    target: Option<DVec3>,
}

/// Vanilla's per-phase fields. Vanilla keeps one instance per phase for the dragon's
/// life, so a phase remembers its state between visits.
#[derive(Default)]
pub(super) struct PhaseStates {
    current: Option<DragonPhase>,
    holding: PathFlight,
    holding_clockwise: bool,
    strafe: PathFlight,
    strafe_fireball_charge: i32,
    strafe_attack_target: Option<SharedEntity>,
    strafe_clockwise: bool,
    landing_approach: PathFlight,
    landing_target: Option<DVec3>,
    takeoff: PathFlight,
    takeoff_first_tick: bool,
    flame_ticks: i32,
    flame_count: i32,
    flame: Option<SharedEntity>,
    scanning_time: i32,
    attacking_ticks: i32,
    charge_target: Option<DVec3>,
    charge_time_since: i32,
    dying_target: Option<DVec3>,
    dying_time: i32,
    hover_target: Option<DVec3>,
}

impl PhaseStates {
    /// The current phase; hovering before the first [`EnderDragonEntity::set_phase`].
    pub(super) fn current(&self) -> DragonPhase {
        self.current.unwrap_or(DragonPhase::Hovering)
    }

    /// Vanilla `getFlyTargetLocation`.
    pub(super) fn fly_target(&self) -> Option<DVec3> {
        match self.current() {
            DragonPhase::HoldingPattern => self.holding.target,
            DragonPhase::StrafePlayer => self.strafe.target,
            DragonPhase::LandingApproach => self.landing_approach.target,
            DragonPhase::Landing => self.landing_target,
            DragonPhase::Takeoff => self.takeoff.target,
            DragonPhase::ChargingPlayer => self.charge_target,
            DragonPhase::Dying => self.dying_target,
            DragonPhase::Hovering => self.hover_target,
            DragonPhase::SittingFlaming
            | DragonPhase::SittingScanning
            | DragonPhase::SittingAttacking => None,
        }
    }

    /// Vanilla `begin`.
    fn begin(&mut self, phase: DragonPhase) {
        match phase {
            DragonPhase::HoldingPattern => self.holding = PathFlight::default(),
            DragonPhase::StrafePlayer => {
                self.strafe_fireball_charge = 0;
                self.strafe = PathFlight::default();
                self.strafe_attack_target = None;
            }
            DragonPhase::LandingApproach => self.landing_approach = PathFlight::default(),
            DragonPhase::Landing => self.landing_target = None,
            DragonPhase::Takeoff => {
                self.takeoff_first_tick = true;
                self.takeoff = PathFlight::default();
            }
            DragonPhase::SittingFlaming => {
                self.flame_ticks = 0;
                self.flame_count += 1;
            }
            DragonPhase::SittingScanning => self.scanning_time = 0,
            DragonPhase::SittingAttacking => self.attacking_ticks = 0,
            DragonPhase::ChargingPlayer => {
                self.charge_target = None;
                self.charge_time_since = 0;
            }
            DragonPhase::Dying => {
                self.dying_target = None;
                self.dying_time = 0;
            }
            DragonPhase::Hovering => self.hover_target = None,
        }
    }

    /// Vanilla `end`: only the flaming phase cleans up, removing its breath.
    fn end(&mut self, phase: DragonPhase) -> Option<SharedEntity> {
        if phase == DragonPhase::SittingFlaming {
            return self.flame.take();
        }
        None
    }
}

/// Vanilla `navigateToNextPathNode`: the next node, at a random height above it.
fn next_path_target(path: &mut Path) -> Option<DVec3> {
    if path.is_done() {
        return None;
    }
    let current = path.next_node_pos()?;
    path.advance();
    let y = current.y() as f32 + rand::random::<f32>() * NODE_HEIGHT_SPREAD;
    Some(DVec3::new(
        f64::from(current.x()),
        f64::from(y),
        f64::from(current.z()),
    ))
}

/// Vanilla's circling target: around the pillars while crystals stand, otherwise around
/// the middle ring.
const fn wrap_circling_node(target: i64, outer_ring: bool) -> usize {
    if outer_ring {
        target.rem_euclid(OUTER_RING_NODES as i64) as usize
    } else {
        (((target - OUTER_RING_NODES as i64) as usize) & MIDDLE_RING_MASK) + OUTER_RING_NODES
    }
}

/// Vanilla's angle between the dragon's heading and `target`, plus half a degree.
fn aim_angle(dragon: &EnderDragonEntity, target: DVec3) -> f32 {
    let position = dragon.position();
    let aim = DVec3::new(target.x - position.x, 0.0, target.z - position.z).normalize_or_zero();
    let yaw = dragon.rotation().0.to_radians();
    let heading =
        DVec3::new(f64::from(trig::sin(yaw)), 0.0, f64::from(-trig::cos(yaw))).normalize_or_zero();
    let dot = heading.dot(aim) as f32;
    (f64::from(dot).acos() * 180.0 / PI) as f32 + AIM_ANGLE_BIAS
}

impl EnderDragonEntity {
    /// The phase the dragon is in.
    #[must_use]
    pub fn phase(&self) -> DragonPhase {
        self.phases.lock().current()
    }

    /// Vanilla `EnderDragonPhaseManager.setPhase`: ends the old phase, syncs and begins
    /// the new one. Setting the current phase does nothing.
    pub fn set_phase(&self, phase: DragonPhase) {
        let flame = {
            let mut phases = self.phases.lock();
            if phases.current == Some(phase) {
                return;
            }
            let flame = phases.current.and_then(|old| phases.end(old));
            phases.current = Some(phase);
            phases.begin(phase);
            flame
        };
        if let Some(flame) = flame {
            flame.set_removed(RemovalReason::Discarded);
        }
        self.entity_data.lock().phase.set(phase.id());
    }

    /// Vanilla `DragonSittingFlamingPhase.resetFlameCount`.
    pub(super) fn reset_flame_count(&self) {
        self.phases.lock().flame_count = 0;
    }

    /// Vanilla `onHurt` for the current phase.
    pub(super) fn phase_on_hurt(&self, source: &DamageSource, damage: f32) -> f32 {
        if !self.phase().shrugs_off_projectiles() {
            return damage;
        }
        let Some(direct) = source.direct_entity() else {
            return damage;
        };
        let deflects = direct.as_abstract_arrow().is_some()
            || direct.entity_type() == &vanilla_entities::WIND_CHARGE;
        if !deflects {
            return damage;
        }
        direct.ignite_for_ticks((DEFLECTED_IGNITE_SECONDS * TICKS_PER_SECOND) as i32);
        0.0
    }

    /// Vanilla `onCrystalDestroyed` for the current phase: only circling dragons react,
    /// turning on the player who broke it.
    pub(super) fn phase_on_crystal_destroyed(&self, player: Option<&SharedEntity>) {
        if self.phase() != DragonPhase::HoldingPattern {
            return;
        }
        if let Some(player) = player
            && player
                .as_living_entity()
                .is_some_and(Self::dragon_can_attack)
        {
            self.strafe_player(player);
        }
    }

    /// Vanilla `doServerTick` for the current phase.
    pub(super) fn phase_server_tick(&self, world: &Arc<World>) {
        match self.phase() {
            DragonPhase::HoldingPattern => self.holding_tick(world),
            DragonPhase::StrafePlayer => self.strafe_tick(world),
            DragonPhase::LandingApproach => self.landing_approach_tick(world),
            DragonPhase::Landing => self.landing_tick(world),
            DragonPhase::Takeoff => self.takeoff_tick(world),
            DragonPhase::SittingFlaming => self.flaming_tick(world),
            DragonPhase::SittingScanning => self.scanning_tick(world),
            DragonPhase::SittingAttacking => self.attacking_tick(),
            DragonPhase::ChargingPlayer => self.charge_tick(),
            DragonPhase::Dying => self.dying_tick(world),
            DragonPhase::Hovering => {
                let position = self.position();
                self.phases.lock().hover_target.get_or_insert(position);
            }
        }
    }

    /// Vanilla's "reached or lost the fly target, or bumped into something" check.
    fn needs_new_target(&self, target: Option<DVec3>) -> bool {
        let distance = target.map_or(0.0, |target| target.distance_squared(self.position()));
        distance < TARGET_REACHED_SQR
            || distance > TARGET_LOST_SQR
            || self.horizontal_collision()
            || self.vertical_collision()
    }

    /// The egg's spot on top of the podium.
    pub(super) fn egg_position(&self, world: &World, heightmap: HeightmapType) -> BlockPos {
        let podium = self.fight_origin();
        let y = world
            .height_at(heightmap, podium.x(), podium.z())
            .unwrap_or_else(|| world.get_min_y());
        BlockPos::new(podium.x(), y, podium.z())
    }

    /// Vanilla `getNearestPlayer(targeting, dragon, x, y, z)`.
    fn nearest_player_to(
        &self,
        world: &World,
        position: DVec3,
        conditions: &TargetingConditions,
    ) -> Option<SharedEntity> {
        world
            .nearest_player(position, f64::MAX.sqrt(), |player| {
                conditions.test(world, Some(self), player)
            })
            .map(|player| -> SharedEntity { player })
    }

    /// Vanilla's circling `findNewTarget` path step, shared by holding and strafe.
    fn circling_path(&self, clockwise: &mut bool, outer_ring: bool) -> Option<Path> {
        let current = self.find_closest_node();
        let mut target = current as i64;
        if rand::random_range(0..TURN_AROUND_CHANCE) == 0 {
            *clockwise = !*clockwise;
            target += TURN_AROUND_SKIP as i64;
        }
        target += if *clockwise { 1 } else { -1 };
        let target = wrap_circling_node(target, outer_ring).min(NODE_COUNT - 1);
        let mut path = self.find_path(current, target, None)?;
        path.advance();
        Some(path)
    }

    fn holding_tick(&self, world: &World) {
        let target = self.phases.lock().holding.target;
        if self.needs_new_target(target) {
            self.holding_find_new_target(world);
        }
    }

    /// Vanilla `DragonHoldingPatternPhase.findNewTarget`.
    fn holding_find_new_target(&self, world: &World) {
        let path_done = self
            .phases
            .lock()
            .holding
            .path
            .as_ref()
            .is_some_and(Path::is_done);
        if path_done {
            let egg = self.egg_position(world, HeightmapType::MotionBlockingNoLeaves);
            let crystals = self.alive_crystals().unwrap_or(0);
            if rand::random_range(0..crystals + 3) == 0 {
                self.set_phase(DragonPhase::LandingApproach);
                return;
            }
            let conditions = TargetingConditions::for_combat().ignore_line_of_sight();
            let player = self.nearest_player_to(world, egg.get_center(), &conditions);
            let distance = player.as_ref().map_or(DEFAULT_STRAFE_DISTANCE, |player| {
                egg.get_center().distance_squared(player.position()) / STRAFE_DISTANCE_SCALE
            });
            if let Some(player) = player
                && (rand::random_range(0..(distance + 2.0) as i32) == 0
                    || rand::random_range(0..crystals + 2) == 0)
            {
                self.strafe_player(&player);
                return;
            }
        }
        let mut phases = self.phases.lock();
        if phases.holding.path.as_ref().is_none_or(Path::is_done) {
            let mut clockwise = phases.holding_clockwise;
            drop(phases);
            let outer_ring = self.alive_crystals().is_some();
            let path = self.circling_path(&mut clockwise, outer_ring);
            phases = self.phases.lock();
            phases.holding_clockwise = clockwise;
            phases.holding.path = path;
        }
        if let Some(path) = phases.holding.path.as_mut()
            && let Some(target) = next_path_target(path)
        {
            phases.holding.target = Some(target);
        }
    }

    /// Vanilla `strafePlayer`.
    fn strafe_player(&self, player: &SharedEntity) {
        self.set_phase(DragonPhase::StrafePlayer);
        self.strafe_set_target(player);
    }

    /// Vanilla `DragonStrafePlayerPhase.setTarget`.
    pub(super) fn strafe_set_target(&self, target: &SharedEntity) {
        self.phases.lock().strafe_attack_target = Some(Arc::clone(target));
        let current = self.find_closest_node();
        let target_position = target.position();
        let target_node =
            self.find_closest_node_at(target_position.x, target_position.y, target_position.z);
        let block = target.block_position();
        let position = self.position();
        let xd = f64::from(block.x()) - position.x;
        let zd = f64::from(block.z()) - position.z;
        let height = (f64::from(STRAFE_HEIGHT_BASE) + xd.hypot(zd) / STRAFE_HEIGHT_DISTANCE - 1.0)
            .min(STRAFE_MAX_HEIGHT);
        let final_node = Node::new(
            block.x(),
            (target_position.y + height).floor() as i32,
            block.z(),
        );
        let path = self.find_path(current, target_node, Some(final_node));
        let mut phases = self.phases.lock();
        phases.strafe.path = path;
        if let Some(path) = phases.strafe.path.as_mut() {
            path.advance();
            if let Some(target) = next_path_target(path) {
                phases.strafe.target = Some(target);
            }
        }
    }

    /// Vanilla `DragonStrafePlayerPhase.doServerTick`.
    fn strafe_tick(&self, world: &Arc<World>) {
        let Some(attack_target) = self.phases.lock().strafe_attack_target.clone() else {
            log::warn!("Skipping player strafe phase because no player was found");
            self.set_phase(DragonPhase::HoldingPattern);
            return;
        };
        let position = self.position();
        let target_position = attack_target.position();
        {
            let mut phases = self.phases.lock();
            if phases.strafe.path.as_ref().is_some_and(Path::is_done) {
                let distance =
                    (target_position.x - position.x).hypot(target_position.z - position.z);
                let height = (f64::from(STRAFE_HEIGHT_BASE) + distance / STRAFE_HEIGHT_DISTANCE
                    - 1.0)
                    .min(STRAFE_MAX_HEIGHT);
                phases.strafe.target = Some(DVec3::new(
                    target_position.x,
                    target_position.y + height,
                    target_position.z,
                ));
            }
        }
        let target = self.phases.lock().strafe.target;
        let distance = target.map_or(0.0, |target| target.distance_squared(position));
        if distance < TARGET_REACHED_SQR || distance > TARGET_LOST_SQR {
            self.strafe_find_new_target();
        }
        if target_position.distance_squared(position) >= STRAFE_RANGE_SQR {
            self.cool_strafe_charge();
            return;
        }
        if !self.has_line_of_sight(attack_target.as_ref()) {
            self.cool_strafe_charge();
            return;
        }
        let charge = {
            let mut phases = self.phases.lock();
            phases.strafe_fireball_charge += 1;
            phases.strafe_fireball_charge
        };
        let angle = aim_angle(self, target_position);
        if charge >= FIREBALL_CHARGE_AMOUNT && (0.0..MAX_AIM_ANGLE).contains(&angle) {
            self.shoot_fireball(world, &attack_target);
            {
                let mut phases = self.phases.lock();
                phases.strafe_fireball_charge = 0;
                if let Some(path) = phases.strafe.path.as_mut() {
                    while !path.is_done() {
                        path.advance();
                    }
                }
            }
            self.set_phase(DragonPhase::HoldingPattern);
        }
    }

    fn cool_strafe_charge(&self) {
        let mut phases = self.phases.lock();
        if phases.strafe_fireball_charge > 0 {
            phases.strafe_fireball_charge -= 1;
        }
    }

    /// Vanilla strafe's fireball: from just behind the head, at the target's middle.
    fn shoot_fireball(&self, world: &Arc<World>, target: &SharedEntity) {
        let (yaw, pitch) = self.rotation();
        let view = self.calculate_view_vector(pitch, yaw);
        let head = self.part(super::DragonPartKind::Head);
        let head_position = head.position();
        let start = DVec3::new(
            head_position.x - view.x,
            head_position.y + f64::from(head.base().dimensions().height) * HALF + HALF,
            head_position.z - view.z,
        );
        let target_position = target.position();
        let direction = DVec3::new(
            target_position.x - start.x,
            target_position.y + f64::from(target.base().dimensions().height) * HALF - start.y,
            target_position.z - start.z,
        );
        if !self.is_silent() {
            world.level_event(SHOOT_EVENT, self.block_position(), 0, None);
        }
        let Some(owner) = world.get_entity_by_id(self.id()) else {
            return;
        };
        let fireball = DragonFireballEntity::new(
            &vanilla_entities::DRAGON_FIREBALL,
            next_entity_id(),
            start,
            Arc::downgrade(world),
        );
        fireball.set_owner_entity(Some(&owner));
        fireball.assign_directional_movement(direction.normalize_or_zero());
        fireball.mark_velocity_sync();
        if let Err(error) = world.try_add_entity(Arc::new(fireball) as SharedEntity) {
            log::debug!("failed to spawn dragon fireball: {error}");
        }
    }

    /// Vanilla `DragonStrafePlayerPhase.findNewTarget`.
    fn strafe_find_new_target(&self) {
        let mut phases = self.phases.lock();
        if phases.strafe.path.as_ref().is_none_or(Path::is_done) {
            let mut clockwise = phases.strafe_clockwise;
            drop(phases);
            let outer_ring = self.alive_crystals().is_some_and(|crystals| crystals > 0);
            let path = self.circling_path(&mut clockwise, outer_ring);
            phases = self.phases.lock();
            phases.strafe_clockwise = clockwise;
            phases.strafe.path = path;
        }
        if let Some(path) = phases.strafe.path.as_mut()
            && let Some(target) = next_path_target(path)
        {
            phases.strafe.target = Some(target);
        }
    }

    fn landing_approach_tick(&self, world: &World) {
        let target = self.phases.lock().landing_approach.target;
        if self.needs_new_target(target) {
            self.landing_approach_find_new_target(world);
        }
    }

    /// Vanilla `DragonLandingApproachPhase.findNewTarget`.
    fn landing_approach_find_new_target(&self, world: &World) {
        let needs_path = self
            .phases
            .lock()
            .landing_approach
            .path
            .as_ref()
            .is_none_or(Path::is_done);
        if needs_path {
            let current = self.find_closest_node();
            let egg = self.egg_position(world, HeightmapType::MotionBlockingNoLeaves);
            let conditions = TargetingConditions::for_combat().ignore_line_of_sight();
            let player = self.nearest_player_to(world, egg.get_center(), &conditions);
            let target_node = if let Some(player) = player {
                let position = player.position();
                let aim = DVec3::new(position.x, 0.0, position.z).normalize_or_zero();
                self.find_closest_node_at(
                    -aim.x * FAR_NODE_DISTANCE,
                    FAR_NODE_Y,
                    -aim.z * FAR_NODE_DISTANCE,
                )
            } else {
                self.find_closest_node_at(FAR_NODE_DISTANCE, f64::from(egg.y()), 0.0)
            };
            let final_node = Node::new(egg.x(), egg.y(), egg.z());
            let mut path = self.find_path(current, target_node, Some(final_node));
            if let Some(path) = path.as_mut() {
                path.advance();
            }
            self.phases.lock().landing_approach.path = path;
        }
        let done = {
            let mut phases = self.phases.lock();
            if let Some(path) = phases.landing_approach.path.as_mut()
                && let Some(target) = next_path_target(path)
            {
                phases.landing_approach.target = Some(target);
            }
            phases
                .landing_approach
                .path
                .as_ref()
                .is_some_and(Path::is_done)
        };
        if done {
            self.set_phase(DragonPhase::Landing);
        }
    }

    /// Vanilla `DragonLandingPhase.doServerTick`.
    fn landing_tick(&self, world: &World) {
        let target = {
            let egg = self.egg_position(world, HeightmapType::MotionBlockingNoLeaves);
            *self
                .phases
                .lock()
                .landing_target
                .get_or_insert_with(|| egg.get_bottom_center())
        };
        if target.distance_squared(self.position()) < LANDING_REACHED_SQR {
            self.reset_flame_count();
            self.set_phase(DragonPhase::SittingScanning);
        }
    }

    /// Vanilla `DragonTakeoffPhase.doServerTick`.
    fn takeoff_tick(&self, world: &World) {
        let (first_tick, has_path) = {
            let phases = self.phases.lock();
            (phases.takeoff_first_tick, phases.takeoff.path.is_some())
        };
        if !first_tick && has_path {
            let egg = self.egg_position(world, HeightmapType::MotionBlockingNoLeaves);
            if !egg.closer_to_center_than(self.position(), TAKEOFF_DISTANCE) {
                self.set_phase(DragonPhase::HoldingPattern);
            }
            return;
        }
        self.phases.lock().takeoff_first_tick = false;
        self.takeoff_find_new_target();
    }

    /// Vanilla `DragonTakeoffPhase.findNewTarget`.
    fn takeoff_find_new_target(&self) {
        let current = self.find_closest_node();
        let look = self.head_look_vector();
        let target = self.find_closest_node_at(
            -look.x * FAR_NODE_DISTANCE,
            FAR_NODE_Y,
            -look.z * FAR_NODE_DISTANCE,
        ) as i64;
        let outer_ring = self.alive_crystals().is_some_and(|crystals| crystals > 0);
        let target = wrap_circling_node(target, outer_ring).min(NODE_COUNT - 1);
        let path = self.find_path(current, target, None);
        let mut phases = self.phases.lock();
        phases.takeoff.path = path;
        if let Some(path) = phases.takeoff.path.as_mut() {
            path.advance();
            if let Some(target) = next_path_target(path) {
                phases.takeoff.target = Some(target);
            }
        }
    }

    /// Vanilla `DragonSittingFlamingPhase.doServerTick`.
    fn flaming_tick(&self, world: &Arc<World>) {
        let (ticks, count) = {
            let mut phases = self.phases.lock();
            phases.flame_ticks += 1;
            (phases.flame_ticks, phases.flame_count)
        };
        if ticks >= FLAME_DURATION {
            if count >= SITTING_FLAME_ATTACKS {
                self.set_phase(DragonPhase::Takeoff);
            } else {
                self.set_phase(DragonPhase::SittingScanning);
            }
            return;
        }
        if ticks != FLAME_WARMUP {
            return;
        }
        let head = self.part(super::DragonPartKind::Head);
        let head_position = head.position();
        let position = self.position();
        let look = DVec3::new(
            head_position.x - position.x,
            0.0,
            head_position.z - position.z,
        )
        .normalize_or_zero();
        let x = head_position.x + look.x * f64::from(FLAME_RADIUS) / 2.0;
        let z = head_position.z + look.z * f64::from(FLAME_RADIUS) / 2.0;
        let initial_y = head_position.y + f64::from(head.base().dimensions().height) * HALF;
        let mut y = initial_y;
        while world
            .get_block_state(BlockPos::containing(x, y, z))
            .is_air()
        {
            y -= 1.0;
            if y < 0.0 {
                y = initial_y;
                break;
            }
        }
        let y = y.floor() + 1.0;
        let Some(owner) = world.get_entity_by_id(self.id()) else {
            return;
        };
        let flame = Arc::new(AreaEffectCloudEntity::new(
            &vanilla_entities::AREA_EFFECT_CLOUD,
            next_entity_id(),
            DVec3::new(x, y, z),
            Arc::downgrade(world),
        ));
        flame.set_owner(Some(&owner));
        flame.set_radius(FLAME_RADIUS);
        flame.set_duration(FLAME_DURATION);
        flame.set_custom_particle(ParticleData::new(
            &vanilla_particle_types::DRAGON_BREATH,
            PowerParticleOption::new(BREATH_PARTICLE_POWER),
        ));
        flame.set_potion_duration_scale(BREATH_POTION_DURATION_SCALE);
        flame.add_effect(RegistryMobEffectInstance::simple(
            vanilla_mob_effects::INSTANT_DAMAGE,
            0,
            0,
        ));
        let shared: SharedEntity = flame;
        if let Err(error) = world.try_add_entity(Arc::clone(&shared)) {
            log::debug!("failed to spawn dragon breath: {error}");
            return;
        }
        self.phases.lock().flame = Some(shared);
    }

    /// Vanilla `DragonSittingScanningPhase.doServerTick`.
    fn scanning_tick(&self, world: &World) {
        let scanning_time = {
            let mut phases = self.phases.lock();
            phases.scanning_time += 1;
            phases.scanning_time
        };
        let dragon_y = self.position().y;
        let scan = TargetingConditions::for_combat()
            .range(SITTING_ATTACK_VIEW_RANGE)
            .selector(move |target, _| {
                (target.position().y - dragon_y).abs() <= SITTING_ATTACK_Y_VIEW_RANGE
            });
        if let Some(target) = self.nearest_player_to(world, self.position(), &scan) {
            if scanning_time > SCANNING_ATTACK_DELAY {
                self.set_phase(DragonPhase::SittingAttacking);
                return;
            }
            let target_position = target.position();
            if !(0.0..=MAX_AIM_ANGLE).contains(&aim_angle(self, target_position)) {
                self.turn_towards_while_sitting(target_position);
            }
        } else if scanning_time >= SCANNING_IDLE_TICKS {
            let charge = TargetingConditions::for_combat().range(SITTING_CHARGE_VIEW_RANGE);
            let target = self.nearest_player_to(world, self.position(), &charge);
            self.set_phase(DragonPhase::Takeoff);
            if let Some(target) = target {
                self.set_phase(DragonPhase::ChargingPlayer);
                self.phases.lock().charge_target = Some(target.position());
            }
        }
    }

    /// Vanilla scanning's turn towards a player in front of the head.
    fn turn_towards_while_sitting(&self, target: DVec3) {
        let head = self.part(super::DragonPartKind::Head).position();
        let x_distance = target.x - head.x;
        let z_distance = target.z - head.z;
        let yaw = self.rotation().0;
        let delta = f64::from(wrap_degrees(
            (180.0 - trig::atan2(x_distance, z_distance) * 180.0 / PI) as f32 - yaw,
        ))
        .clamp(-SCANNING_MAX_TURN, SCANNING_MAX_TURN);
        let mut dist = x_distance.hypot(z_distance) as f32 + 1.0;
        let rot_speed = dist;
        if dist > MAX_TURN_DISTANCE {
            dist = MAX_TURN_DISTANCE;
        }
        let y_rot_a = {
            let mut state = self.state.lock();
            state.y_rot_a *= Y_ROT_A_DAMPING;
            state.y_rot_a += delta as f32 * (TURN_SPEED_SCALE / dist / rot_speed);
            state.y_rot_a
        };
        self.set_rotation((yaw + y_rot_a, self.rotation().1));
    }

    /// Vanilla `DragonSittingAttackingPhase.doServerTick`.
    fn attacking_tick(&self) {
        let ticks = {
            let mut phases = self.phases.lock();
            let ticks = phases.attacking_ticks;
            phases.attacking_ticks += 1;
            ticks
        };
        if ticks >= ROAR_DURATION {
            self.set_phase(DragonPhase::SittingFlaming);
        }
    }

    /// Vanilla `DragonChargePlayerPhase.doServerTick`.
    fn charge_tick(&self) {
        let (target, since) = {
            let phases = self.phases.lock();
            (phases.charge_target, phases.charge_time_since)
        };
        let Some(target) = target else {
            log::warn!("Aborting charge player as no target was set.");
            self.set_phase(DragonPhase::HoldingPattern);
            return;
        };
        // Vanilla `timeSinceCharge > 0 && timeSinceCharge++ >= 10`: the counter steps
        // here, and a recovering charge still runs the distance check below.
        if since > 0 {
            self.phases.lock().charge_time_since += 1;
            if since >= CHARGE_RECOVERY_TIME {
                self.set_phase(DragonPhase::HoldingPattern);
                return;
            }
        }
        if self.needs_new_target(Some(target)) {
            self.phases.lock().charge_time_since += 1;
        }
    }

    /// Vanilla `DragonDeathPhase.doServerTick`: once over the egg, the dragon dies.
    fn dying_tick(&self, world: &World) {
        let target = {
            let egg = self.egg_position(world, HeightmapType::MotionBlocking);
            let mut phases = self.phases.lock();
            phases.dying_time += 1;
            *phases
                .dying_target
                .get_or_insert_with(|| egg.get_bottom_center())
        };
        if self.needs_new_target(Some(target)) {
            self.set_health(0.0);
        } else {
            self.set_health(1.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::DragonPhase;

    #[test]
    fn phase_ids_round_trip_and_unknown_ids_hold_pattern() {
        for id in 0..11 {
            assert_eq!(DragonPhase::from_id(id).id(), id);
        }
        assert_eq!(DragonPhase::from_id(99), DragonPhase::HoldingPattern);
        assert_eq!(DragonPhase::from_id(-1), DragonPhase::HoldingPattern);
    }

    #[test]
    fn only_perched_phases_and_hover_count_as_sitting() {
        assert!(DragonPhase::SittingScanning.is_sitting());
        assert!(DragonPhase::Hovering.is_sitting());
        assert!(!DragonPhase::Landing.is_sitting());
        assert!(!DragonPhase::HoldingPattern.is_sitting());
    }
}
