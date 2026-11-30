//! Vanilla `EnderDragon`: the End's boss. It circles the pillars, heals from crystals,
//! strafes players with fireballs, perches on the portal and breathes on it.

mod flight_history;
mod nodes;
mod part;
mod phases;

use std::f32::consts::PI;
use std::sync::{Arc, Weak};

use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_macros::entity_behavior;
use steel_math::{trig, wrap_degrees};
use steel_protocol::packets::game::SoundSource;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::entity_type::EntityTypeRef;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_block_tags::BlockTag;
use steel_registry::vanilla_damage_type_tags::DamageTypeTag;
use steel_registry::vanilla_entity_data::EnderDragonEntityData;
use steel_registry::vanilla_game_rules::{MOB_DROPS, MOB_GRIEFING};
use steel_registry::{
    REGISTRY, TaggedRegistryExt as _, level_events, sound_events, vanilla_damage_types,
    vanilla_entities, vanilla_game_events,
};
use steel_utils::locks::SyncMutex;
use steel_utils::nbt::NbtValueInput as _;
use steel_utils::{BlockPos, BlockStateId, DowncastType, DowncastTypeKey, WorldAabb};

pub use flight_history::{DragonFlightHistory, FlightSample};
use nodes::{DragonNodeGraph, OUTER_RING_NODES};
pub use part::{DragonPartKind, EnderDragonPartEntity};
pub use phases::DragonPhase;
use phases::PhaseStates;

use crate::chunk::heightmap::HeightmapType;
use crate::enchantment_helper::{self, EnchantmentPostAttackContext};
use crate::entity::ai::node::Node;
use crate::entity::ai::path::Path;
use crate::entity::ai::targeting::TargetingConditions;
use crate::entity::damage::DamageSource;
use crate::entity::entities::ExperienceOrbEntity;
use crate::entity::entity_selector;
use crate::entity::{
    Enemy, Entity, EntityBase, EntityBaseLoad, EntitySyncedData, LivingEntity, LivingEntityBase,
    Mob, MobBase, MobEffectInstance, PartEntity, RemovalReason, SharedEntity, SpawnRule,
    sync_dirty_mob_effects,
};
use crate::physics::MoveResult;
use crate::world::dragon_fight::EnderDragonFight;
use crate::world::{LevelReader as _, World};

/// Vanilla `subEntities.length`.
const PART_COUNT: usize = 8;
/// Vanilla `SITTING_ALLOWED_DAMAGE_PERCENTAGE`.
const SITTING_ALLOWED_DAMAGE_PERCENTAGE: f32 = 0.25;
/// Vanilla `hurt`: body, wing and tail hits are cut to a quarter plus one.
const NON_HEAD_DAMAGE_DIVISOR: f32 = 4.0;
/// Vanilla `damage < 0.01F`.
const MIN_DAMAGE: f32 = 0.01;
/// Vanilla `getSoundVolume`.
const SOUND_VOLUME: f32 = 5.0;
/// Vanilla aiStep flapping: `0.2F / (speed * 10.0F + 1.0F)`, `+= 0.1F` when sitting.
const FLAP_SPEED: f32 = 0.2;
const FLAP_SPEED_SCALE: f32 = 10.0;
const SITTING_FLAP_SPEED: f32 = 0.1;
const NO_AI_FLAP_TIME: f32 = 0.5;
/// Vanilla aiStep steering.
const CLIMB_SCALE: f64 = 0.01;
const MAX_TURN: f32 = 50.0;
const Y_ROT_A_DAMPING: f32 = 0.8;
const Y_ROT_A_SCALE: f32 = 0.1;
const FORWARD_SPEED: f32 = 0.06;
const IN_WALL_SLOWDOWN: f32 = 0.8;
const SLIDE_BASE: f64 = 0.8;
const SLIDE_RANGE: f64 = 0.15;
const VERTICAL_DRAG: f32 = 0.91;
const STEERING_EPSILON: f64 = 1.0E-5;
const AIM_BIAS: f32 = 0.5;
const AIM_SCALE: f32 = 1.5;
/// Vanilla `rotationAmount = -yRotA * 0.01F` for the head and neck.
const HEAD_TURN_LAG: f32 = 0.01;
/// Vanilla part offsets.
const BODY_OFFSET: f32 = 0.5;
const WING_OFFSET: f32 = 4.5;
const WING_HEIGHT: f64 = 2.0;
const HEAD_DISTANCE: f32 = 6.5;
const NECK_DISTANCE: f32 = 5.5;
const TAIL_BASE: f32 = 1.5;
const TAIL_SEGMENT: f32 = 2.0;
const SITTING_HEAD_Y_OFFSET: f32 = -1.0;
/// Vanilla `flightHistory.get(...)` delays.
const TILT_NEAR_DELAY: i32 = 5;
const TILT_FAR_DELAY: i32 = 10;
const TAIL_FIRST_DELAY: i32 = 12;
const TAIL_DELAY_STEP: i32 = 2;
const TILT_SCALE: f32 = 10.0;
/// Vanilla wing knockback and head bites.
const WING_REACH_XZ: f64 = 4.0;
const WING_REACH_Y: f64 = 2.0;
const WING_REACH_DROP: f64 = -2.0;
const KNOCKBACK_STRENGTH: f64 = 4.0;
const KNOCKBACK_LIFT: f64 = 0.2;
const KNOCKBACK_MIN_DISTANCE_SQR: f64 = 0.1;
const WING_DAMAGE: f32 = 5.0;
const HEAD_DAMAGE: f32 = 10.0;
const HEAD_REACH: f64 = 1.0;
const KNOCKBACK_HURT_GRACE_TICKS: i32 = 2;
/// Vanilla crystal healing: one point every ten ticks, a new crystal one roll in ten.
const CRYSTAL_HEAL_INTERVAL: i32 = 10;
const CRYSTAL_SEARCH_CHANCE: i32 = 10;
const CRYSTAL_SEARCH_RADIUS: f64 = 32.0;
const CRYSTAL_HEAL_AMOUNT: f32 = 1.0;
/// Vanilla `CRYSTAL_DESTROY_TARGETING` range.
const CRYSTAL_DESTROY_RANGE: f64 = 64.0;
const CRYSTAL_EXPLOSION_DAMAGE: f32 = 10.0;
/// Vanilla `tickDeath`.
const DEATH_RISE: f32 = 0.1;
const DEATH_XP_START: i32 = 150;
const DEATH_XP_INTERVAL: i32 = 5;
const DEATH_DURATION: i32 = 200;
const FIRST_KILL_XP: i32 = 12_000;
const REPEAT_KILL_XP: i32 = 500;
const DEATH_XP_TRICKLE: f32 = 0.08;
const DEATH_XP_FINAL: f32 = 0.2;
/// Vanilla `getHeadLookVector`.
const HEAD_LOOK_DISTANCE_SCALE: f32 = 4.0;
const HEAD_LOOK_Y_OFFSET: f32 = 6.0;
const HEAD_LOOK_ROT_SCALE: f32 = 1.5;
const HEAD_LOOK_PITCH_SCALE: f32 = 5.0;
const SITTING_HEAD_PITCH: f32 = -45.0;

const DRAGON_PHASE_TAG: &str = "DragonPhase";
const DRAGON_DEATH_TIME_TAG: &str = "DragonDeathTime";
const SITTING_DAMAGE_RECEIVED_TAG: &str = "sitting_damage_received";

/// Vanilla `EnderDragon` fields outside the phase manager.
struct DragonState {
    o_flap_time: f32,
    flap_time: f32,
    in_wall: bool,
    dragon_death_time: i32,
    y_rot_a: f32,
    nearest_crystal: Option<SharedEntity>,
    in_fight: bool,
    fight_origin: BlockPos,
    sitting_damage_received: f32,
    flight_history: DragonFlightHistory,
}

/// The ender dragon.
#[entity_behavior(class = "EnderDragon", parts = 8, spawn_rule)]
pub struct EnderDragonEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    entity_data: SyncMutex<EnderDragonEntityData>,
    parts: Vec<Arc<dyn PartEntity>>,
    typed_parts: Vec<Arc<EnderDragonPartEntity>>,
    state: SyncMutex<DragonState>,
    phases: SyncMutex<PhaseStates>,
    graph: SyncMutex<DragonNodeGraph>,
}

// SAFETY: The owner-scoped type key uniquely identifies EnderDragonEntity.
unsafe impl DowncastType for EnderDragonEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/ender_dragon");
}

impl EnderDragonEntity {
    pub(crate) const SPAWN_RULE: SpawnRule = |entity_type, level, spawn_reason, pos, _random| {
        <Self as Mob>::check_mob_spawn_rules(entity_type, level, spawn_reason, pos)
    };

    /// Creates a new dragon; its parts take the IDs right after `id`.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, Weak::clone(&world)),
            entity_type,
            world,
        )
    }

    /// Loads a saved dragon.
    #[must_use]
    pub fn from_saved(entity_type: EntityTypeRef, load: EntityBaseLoad) -> Self {
        let world = Weak::clone(&load.world);
        Self::new_with_base(
            EntityBase::from_load(load, entity_type.dimensions),
            entity_type,
            world,
        )
    }

    fn new_with_base(base: EntityBase, entity_type: EntityTypeRef, world: Weak<World>) -> Self {
        let living_base = LivingEntityBase::new(entity_type);
        let mob_base = MobBase::new();
        let mut entity_data = EnderDragonEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);
        let id = base.id();
        let position = base.position();
        let typed_parts: Vec<Arc<EnderDragonPartEntity>> = DragonPartKind::ALL
            .iter()
            .enumerate()
            .map(|(index, &kind)| {
                Arc::new(EnderDragonPartEntity::new(
                    kind,
                    id + index as i32 + 1,
                    position,
                    Weak::clone(&world),
                ))
            })
            .collect();
        let parts = typed_parts
            .iter()
            .map(|part| -> Arc<dyn PartEntity> { Arc::<EnderDragonPartEntity>::clone(part) })
            .collect();
        let dragon = Self {
            base,
            entity_type,
            living_base,
            mob_base,
            entity_data: SyncMutex::new(entity_data),
            parts,
            typed_parts,
            state: SyncMutex::new(DragonState {
                o_flap_time: 0.0,
                flap_time: 0.0,
                in_wall: false,
                dragon_death_time: 0,
                y_rot_a: 0.0,
                nearest_crystal: None,
                in_fight: false,
                fight_origin: BlockPos::ZERO,
                sitting_damage_received: 0.0,
                flight_history: DragonFlightHistory::new(),
            }),
            phases: SyncMutex::new(PhaseStates::default()),
            graph: SyncMutex::new(DragonNodeGraph::new()),
        };
        dragon.set_no_physics(true);
        dragon.set_phase(DragonPhase::Hovering);
        dragon
    }

    /// One of the dragon's hitboxes.
    #[must_use]
    pub fn part(&self, kind: DragonPartKind) -> &EnderDragonPartEntity {
        &self.typed_parts[kind.index()]
    }

    /// Vanilla `setDragonFight`: the dragon reports to its world's fight.
    pub fn set_in_fight(&self, in_fight: bool) {
        self.state.lock().in_fight = in_fight;
    }

    /// Vanilla `setFightOrigin`.
    pub fn set_fight_origin(&self, origin: BlockPos) {
        self.state.lock().fight_origin = origin;
    }

    /// Vanilla `getFightOrigin`.
    #[must_use]
    pub fn fight_origin(&self) -> BlockPos {
        self.state.lock().fight_origin
    }

    /// Vanilla `dragonFight != null`.
    #[must_use]
    pub fn is_in_fight(&self) -> bool {
        self.state.lock().in_fight
    }

    /// Vanilla `dragonDeathTime`.
    #[must_use]
    pub fn dragon_death_time(&self) -> i32 {
        self.state.lock().dragon_death_time
    }

    /// The crystal healing the dragon.
    #[must_use]
    pub fn nearest_crystal(&self) -> Option<SharedEntity> {
        self.state.lock().nearest_crystal.clone()
    }

    /// The fight's crystal count, or `None` outside a fight.
    fn alive_crystals(&self) -> Option<i32> {
        if !self.is_in_fight() {
            return None;
        }
        self.level()
            .and_then(|world| world.dragon_fight().map(EnderDragonFight::alive_crystals))
    }

    /// Vanilla's node floor: the outer ring only matters while crystals stand.
    fn minimum_node_index(&self) -> usize {
        match self.alive_crystals() {
            Some(crystals) if crystals != 0 => 0,
            _ => OUTER_RING_NODES,
        }
    }

    /// Vanilla `findClosestNode()`, placing the nodes on first use.
    fn find_closest_node(&self) -> usize {
        if let Some(world) = self.level() {
            self.graph.lock().build(&world);
        }
        let position = self.position();
        self.find_closest_node_at(position.x, position.y, position.z)
    }

    /// Vanilla `findClosestNode(x, y, z)`.
    fn find_closest_node_at(&self, x: f64, y: f64, z: f64) -> usize {
        let start = self.minimum_node_index();
        self.graph.lock().find_closest_node(x, y, z, start)
    }

    /// Vanilla `findPath`.
    fn find_path(&self, start: usize, end: usize, final_node: Option<Node>) -> Option<Path> {
        let minimum = self.minimum_node_index();
        self.graph.lock().find_path(start, end, final_node, minimum)
    }

    /// Vanilla `canAttack`: anything that can be seen as an enemy.
    fn dragon_can_attack(target: &dyn LivingEntity) -> bool {
        target.can_be_seen_as_enemy()
    }

    /// Vanilla `getHeadLookVector(1.0F)`: landing and perched dragons look down.
    #[must_use]
    pub fn head_look_vector(&self) -> DVec3 {
        let (yaw, pitch) = self.rotation();
        let phase = self.phase();
        if matches!(phase, DragonPhase::Landing | DragonPhase::Takeoff)
            && let Some(world) = self.level()
        {
            let egg = self.egg_position(&world, HeightmapType::MotionBlockingNoLeaves);
            let distance = ((egg.get_center().distance_squared(self.position())).sqrt() as f32
                / HEAD_LOOK_DISTANCE_SCALE)
                .max(1.0);
            let y_offset = HEAD_LOOK_Y_OFFSET / distance;
            return self.calculate_view_vector(
                -y_offset * HEAD_LOOK_ROT_SCALE * HEAD_LOOK_PITCH_SCALE,
                yaw,
            );
        }
        if phase.is_sitting() {
            return self.calculate_view_vector(SITTING_HEAD_PITCH, yaw);
        }
        self.calculate_view_vector(pitch, yaw)
    }

    /// Vanilla `aiStep`'s fight lookup: a dragon whose UUID the world's fight names
    /// reports to it.
    fn bind_fight(&self, world: &World) {
        if self.is_in_fight() {
            return;
        }
        if world
            .dragon_fight()
            .is_some_and(|fight| fight.dragon_uuid() == Some(self.uuid()))
        {
            self.set_in_fight(true);
        }
    }

    /// Vanilla `checkCrystals`: heal from the nearest crystal, and now and then look
    /// for a closer one.
    fn check_crystals(&self, world: &World) {
        let tick_count = self.tick_count();
        let crystal = self.state.lock().nearest_crystal.clone();
        if let Some(crystal) = crystal {
            if crystal.is_removed() {
                self.state.lock().nearest_crystal = None;
            } else if tick_count % CRYSTAL_HEAL_INTERVAL == 0
                && self.get_health() < self.get_max_health()
            {
                self.set_health(self.get_health() + CRYSTAL_HEAL_AMOUNT);
            }
        }
        if rand::random_range(0..CRYSTAL_SEARCH_CHANCE) == 0 {
            let position = self.position();
            let nearest = world
                .get_entities_of_class_matching(
                    &self.bounding_box().inflate(CRYSTAL_SEARCH_RADIUS),
                    |entity| entity.entity_type() == &vanilla_entities::END_CRYSTAL,
                )
                .into_iter()
                .min_by(|a, b| {
                    a.position()
                        .distance_squared(position)
                        .total_cmp(&b.position().distance_squared(position))
                });
            self.state.lock().nearest_crystal = nearest;
        }
    }

    /// Vanilla `knockBack`: the wings shove what they sweep and hit it unless perched.
    fn wing_knockback(&self, world: &World, wing: DragonPartKind) {
        let reach = self
            .part(wing)
            .bounding_box()
            .inflate_xyz(WING_REACH_XZ, WING_REACH_Y, WING_REACH_XZ)
            .translate(DVec3::new(0.0, WING_REACH_DROP, 0.0));
        let body = self.part(DragonPartKind::Body).bounding_box();
        let center_x = f64::midpoint(body.min_x(), body.max_x());
        let center_z = f64::midpoint(body.min_z(), body.max_z());
        let sitting = self.phase().is_sitting();
        for entity in Self::victims(world, self, &reach) {
            let Some(living) = entity.as_living_entity() else {
                continue;
            };
            let position = entity.position();
            let xd = position.x - center_x;
            let zd = position.z - center_z;
            let distance = (xd * xd + zd * zd).max(KNOCKBACK_MIN_DISTANCE_SQR);
            entity.push_impulse(DVec3::new(
                xd / distance * KNOCKBACK_STRENGTH,
                KNOCKBACK_LIFT,
                zd / distance * KNOCKBACK_STRENGTH,
            ));
            if !sitting
                && living.last_hurt_by_mob_timestamp()
                    < entity.tick_count() - KNOCKBACK_HURT_GRACE_TICKS
            {
                self.bite(world, &entity, WING_DAMAGE);
            }
        }
    }

    /// Vanilla `hurt(level, entities)`: the head and neck bite what they touch.
    fn head_bite(&self, world: &World, part: DragonPartKind) {
        let reach = self.part(part).bounding_box().inflate(HEAD_REACH);
        for entity in Self::victims(world, self, &reach) {
            if entity.as_living_entity().is_some() {
                self.bite(world, &entity, HEAD_DAMAGE);
            }
        }
    }

    /// Vanilla `getEntities(this, box, NO_CREATIVE_OR_SPECTATOR)`.
    fn victims(world: &World, dragon: &Self, reach: &WorldAabb) -> Vec<SharedEntity> {
        world.get_entities_in_aabb_excluding(reach, dragon, |entity| {
            entity_selector::no_creative_or_spectator(entity)
        })
    }

    /// Vanilla `mobAttack(this)` damage plus post-attack enchantments.
    // TODO(teams): vanilla also checks `doTeamsAllowDamage`.
    fn bite(&self, world: &World, target: &SharedEntity, damage: f32) {
        let Some(dragon) = world.get_entity_by_id(self.id()) else {
            return;
        };
        let source = DamageSource::direct(&vanilla_damage_types::MOB_ATTACK, dragon);
        let _ = target.hurt(world, &source, damage);
        let context = EnchantmentPostAttackContext::new(target, &source);
        enchantment_helper::do_post_attack_effects(world, target.as_ref(), &context);
    }

    /// Vanilla `checkWalls`: breaks what the dragon flies through, unless it is immune
    /// or griefing is off. Returns whether something stopped it.
    fn check_walls(world: &Arc<World>, bounds: WorldAabb) -> bool {
        let min = BlockPos::containing(bounds.min_x(), bounds.min_y(), bounds.min_z());
        let max = BlockPos::containing(bounds.max_x(), bounds.max_y(), bounds.max_z());
        let griefing = world.get_game_rule(&MOB_GRIEFING);
        let mut hit_wall = false;
        let mut destroyed = false;
        for pos in BlockPos::between_closed(min, max) {
            let state = world.get_block_state(pos);
            let block = state.get_block();
            if state.is_air()
                || REGISTRY
                    .blocks
                    .is_in_tag(block, &BlockTag::DRAGON_TRANSPARENT)
            {
                continue;
            }
            if griefing && !REGISTRY.blocks.is_in_tag(block, &BlockTag::DRAGON_IMMUNE) {
                destroyed = world.remove_block(pos, false) || destroyed;
            } else {
                hit_wall = true;
            }
        }
        if destroyed {
            let random_pos = BlockPos::new(
                min.x() + rand::random_range(0..=max.x() - min.x()),
                min.y() + rand::random_range(0..=max.y() - min.y()),
                min.z() + rand::random_range(0..=max.z() - min.z()),
            );
            world.level_event(
                level_events::PARTICLES_DRAGON_BLOCK_BREAK,
                random_pos,
                0,
                None,
            );
        }
        hit_wall
    }

    /// Vanilla `getHeadYOffset`.
    fn head_y_offset(&self) -> f32 {
        if self.phase().is_sitting() {
            return SITTING_HEAD_Y_OFFSET;
        }
        let state = self.state.lock();
        (state.flight_history.get(TILT_NEAR_DELAY).y - state.flight_history.get(0).y) as f32
    }

    /// Vanilla `tickPart`.
    fn tick_part(&self, kind: DragonPartKind, offset: DVec3) {
        self.part(kind).set_part_position(self.position() + offset);
    }

    /// Vanilla `aiStep`'s flight towards the phase's target.
    fn fly_towards_target(&self, phase: DragonPhase, target: DVec3) {
        let position = self.position();
        let xdd = target.x - position.x;
        let mut ydd = target.y - position.y;
        let zdd = target.z - position.z;
        let distance_to_target = xdd * xdd + ydd * ydd + zdd * zdd;
        let max = f64::from(phase.fly_speed());
        let horizontal = xdd.hypot(zdd);
        if horizontal > 0.0 {
            ydd = (ydd / horizontal).clamp(-max, max);
        }
        self.set_velocity(self.velocity() + DVec3::new(0.0, ydd * CLIMB_SCALE, 0.0));
        let yaw = wrap_degrees(self.rotation().0);
        self.set_rotation((yaw, self.rotation().1));
        let aim = (target - position).normalize_or_zero();
        let yaw_radians = yaw * (PI / 180.0);
        let heading = DVec3::new(
            f64::from(trig::sin(yaw_radians)),
            self.velocity().y,
            f64::from(-trig::cos(yaw_radians)),
        )
        .normalize_or_zero();
        let dot = ((heading.dot(aim) as f32 + AIM_BIAS) / AIM_SCALE).max(0.0);
        if xdd.abs() > STEERING_EPSILON || zdd.abs() > STEERING_EPSILON {
            let wanted = 180.0 - trig::atan2(xdd, zdd) as f32 * (180.0 / PI) - yaw;
            let y_rot_d = wrap_degrees(wanted).clamp(-MAX_TURN, MAX_TURN);
            let velocity = self.velocity();
            let turn_speed = phase.turn_speed(velocity.x.hypot(velocity.z));
            let y_rot_a = {
                let mut state = self.state.lock();
                state.y_rot_a *= Y_ROT_A_DAMPING;
                state.y_rot_a += y_rot_d * turn_speed;
                state.y_rot_a
            };
            self.set_rotation((yaw + y_rot_a * Y_ROT_A_SCALE, self.rotation().1));
        }
        let span = (2.0 / (distance_to_target + 1.0)) as f32;
        self.move_relative(
            FORWARD_SPEED * (dot * span + (1.0 - span)),
            DVec3::new(0.0, 0.0, -1.0),
        );
        let in_wall = self.state.lock().in_wall;
        let movement = if in_wall {
            self.velocity() * f64::from(IN_WALL_SLOWDOWN)
        } else {
            self.velocity()
        };
        let _ = self.move_without_physics(movement);
        let actual = self.velocity().normalize_or_zero();
        let slide = SLIDE_BASE + SLIDE_RANGE * (actual.dot(heading) + 1.0) / 2.0;
        self.set_velocity(self.velocity() * DVec3::new(slide, f64::from(VERTICAL_DRAG), slide));
    }

    /// Vanilla `aiStep`'s tail: three segments trailing the dragon's past headings.
    fn tick_tail_parts(
        &self,
        yaw: f32,
        (ss1, cc1): (f32, f32),
        (cc_tilt, ss_tilt): (f32, f32),
        near: FlightSample,
    ) {
        for (index, kind) in [
            DragonPartKind::Tail1,
            DragonPartKind::Tail2,
            DragonPartKind::Tail3,
        ]
        .into_iter()
        .enumerate()
        {
            let index = index as i32;
            let sample = self
                .state
                .lock()
                .flight_history
                .get(TAIL_FIRST_DELAY + index * TAIL_DELAY_STEP);
            let rot = yaw * (PI / 180.0) + wrap_degrees(sample.y_rot - near.y_rot) * (PI / 180.0);
            let ss = trig::sin(rot);
            let cc = trig::cos(rot);
            let dd = (index + 1) as f32 * TAIL_SEGMENT;
            self.tick_part(
                kind,
                DVec3::new(
                    f64::from(-(ss1 * TAIL_BASE + ss * dd) * cc_tilt),
                    sample.y - near.y - f64::from((dd + TAIL_BASE) * ss_tilt)
                        + f64::from(TAIL_BASE),
                    f64::from((cc1 * TAIL_BASE + cc * dd) * cc_tilt),
                ),
            );
        }
    }

    /// Vanilla `aiStep`'s part placement, bites and wall breaking.
    fn tick_parts(&self, world: &Arc<World>) {
        let old_positions: Vec<DVec3> = self
            .typed_parts
            .iter()
            .map(|part| part.position())
            .collect();
        let (tilt, near) = {
            let state = self.state.lock();
            let history = &state.flight_history;
            (
                (history.get(TILT_NEAR_DELAY).y - history.get(TILT_FAR_DELAY).y) as f32
                    * TILT_SCALE
                    * (PI / 180.0),
                history.get(TILT_NEAR_DELAY),
            )
        };
        let cc_tilt = trig::cos(tilt);
        let ss_tilt = trig::sin(tilt);
        let yaw = self.rotation().0;
        let rot1 = yaw * (PI / 180.0);
        let ss1 = trig::sin(rot1);
        let cc1 = trig::cos(rot1);
        self.tick_part(
            DragonPartKind::Body,
            DVec3::new(
                f64::from(ss1 * BODY_OFFSET),
                0.0,
                f64::from(-cc1 * BODY_OFFSET),
            ),
        );
        self.tick_part(
            DragonPartKind::Wing1,
            DVec3::new(
                f64::from(cc1 * WING_OFFSET),
                WING_HEIGHT,
                f64::from(ss1 * WING_OFFSET),
            ),
        );
        self.tick_part(
            DragonPartKind::Wing2,
            DVec3::new(
                f64::from(cc1 * -WING_OFFSET),
                WING_HEIGHT,
                f64::from(ss1 * -WING_OFFSET),
            ),
        );
        if self.hurt_time() <= 0 {
            self.wing_knockback(world, DragonPartKind::Wing1);
            self.wing_knockback(world, DragonPartKind::Wing2);
            self.head_bite(world, DragonPartKind::Head);
            self.head_bite(world, DragonPartKind::Neck);
        }
        let y_rot_a = self.state.lock().y_rot_a;
        let ss2 = trig::sin(yaw * (PI / 180.0) - y_rot_a * HEAD_TURN_LAG);
        let cc2 = trig::cos(yaw * (PI / 180.0) - y_rot_a * HEAD_TURN_LAG);
        let y_offset = self.head_y_offset();
        for (kind, distance) in [
            (DragonPartKind::Head, HEAD_DISTANCE),
            (DragonPartKind::Neck, NECK_DISTANCE),
        ] {
            self.tick_part(
                kind,
                DVec3::new(
                    f64::from(ss2 * distance * cc_tilt),
                    f64::from(y_offset + ss_tilt * distance),
                    f64::from(-cc2 * distance * cc_tilt),
                ),
            );
        }
        self.tick_tail_parts(yaw, (ss1, cc1), (cc_tilt, ss_tilt), near);
        let in_wall = Self::check_walls(world, self.part(DragonPartKind::Head).bounding_box())
            | Self::check_walls(world, self.part(DragonPartKind::Neck).bounding_box())
            | Self::check_walls(world, self.part(DragonPartKind::Body).bounding_box());
        self.state.lock().in_wall = in_wall;
        if self.is_in_fight()
            && let Some(fight) = world.dragon_fight()
        {
            fight.update_dragon(self);
        }
        for (part, old) in self.typed_parts.iter().zip(old_positions) {
            part.base().set_old_position(old);
        }
    }

    /// Vanilla `aiStep`.
    fn dragon_ai_step(&self) {
        let Some(world) = self.level() else {
            return;
        };
        self.bind_fight(&world);
        {
            let mut state = self.state.lock();
            state.o_flap_time = state.flap_time;
        }
        if self.is_dead_or_dying() {
            return;
        }
        self.check_crystals(&world);
        let movement = self.velocity();
        let mut flap_speed =
            FLAP_SPEED / (movement.x.hypot(movement.z) as f32 * FLAP_SPEED_SCALE + 1.0);
        flap_speed *= 2.0_f64.powf(movement.y) as f32;
        let sitting = self.phase().is_sitting();
        {
            let mut state = self.state.lock();
            state.flap_time += if sitting {
                SITTING_FLAP_SPEED
            } else if state.in_wall {
                flap_speed * 0.5
            } else {
                flap_speed
            };
        }
        let (yaw, pitch) = self.rotation();
        self.set_rotation((wrap_degrees(yaw), pitch));
        if self.is_no_ai() {
            self.state.lock().flap_time = NO_AI_FLAP_TIME;
            return;
        }
        let (y, yaw) = (self.position().y, self.rotation().0);
        self.state.lock().flight_history.record(y, yaw);

        let phase = self.phase();
        self.phase_server_tick(&world);
        let phase = if self.phase() == phase {
            phase
        } else {
            let phase = self.phase();
            self.phase_server_tick(&world);
            phase
        };
        let target = self.phases.lock().fly_target();
        if let Some(target) = target {
            self.fly_towards_target(phase, target);
        }
        self.apply_effects_from_blocks();
        self.set_y_body_rot(self.rotation().0);
        self.tick_parts(&world);
    }

    /// Vanilla `hurt(level, part, source, damage)`: the head takes full damage, other
    /// parts a quarter plus one; only players and dragon-hurting sources get through.
    pub fn hurt_part(
        &self,
        world: &World,
        part: DragonPartKind,
        source: &DamageSource,
        damage: f32,
    ) -> bool {
        if self.phase() == DragonPhase::Dying {
            return false;
        }
        let mut damage = self.phase_on_hurt(source, damage);
        if part != DragonPartKind::Head && part != DragonPartKind::Neck {
            damage = damage / NON_HEAD_DAMAGE_DIVISOR + damage.min(1.0);
        }
        if damage < MIN_DAMAGE {
            return false;
        }
        let by_player = source
            .causing_entity()
            .is_some_and(|entity| entity.as_player().is_some());
        if by_player || source.is(&DamageTypeTag::ALWAYS_HURTS_ENDER_DRAGONS) {
            let health_before = self.get_health();
            let _ = self.default_hurt_server(world, source, damage);
            if self.phase().is_sitting() {
                let take_off = {
                    let mut state = self.state.lock();
                    state.sitting_damage_received += health_before - self.get_health();
                    let take_off = state.sitting_damage_received
                        > SITTING_ALLOWED_DAMAGE_PERCENTAGE * self.get_max_health();
                    if take_off {
                        state.sitting_damage_received = 0.0;
                    }
                    take_off
                };
                if take_off {
                    self.set_phase(DragonPhase::Takeoff);
                }
            }
        }
        true
    }

    /// Vanilla `onCrystalDestroyed`: losing the healing crystal hurts, and a circling
    /// dragon turns on whoever broke it.
    pub fn on_crystal_destroyed(
        &self,
        world: &World,
        crystal: &SharedEntity,
        pos: BlockPos,
        source: &DamageSource,
    ) {
        let player = source
            .causing_entity()
            .filter(|entity| entity.as_player().is_some())
            .cloned()
            .or_else(|| {
                let conditions = TargetingConditions::for_combat().range(CRYSTAL_DESTROY_RANGE);
                world
                    .nearest_player(pos.get_center(), f64::MAX.sqrt(), |player| {
                        conditions.test(world, None, player)
                    })
                    .map(|player| -> SharedEntity { player })
            });
        let was_nearest = self
            .nearest_crystal()
            .is_some_and(|nearest| nearest.id() == crystal.id());
        if was_nearest {
            let explosion = DamageSource::explosion(Some(Arc::clone(crystal)), player.clone());
            let _ = self.hurt_part(
                world,
                DragonPartKind::Head,
                &explosion,
                CRYSTAL_EXPLOSION_DAMAGE,
            );
        }
        self.phase_on_crystal_destroyed(player.as_ref());
    }

    /// The fight this dragon reports to, if any.
    fn fight_in(&self, world: &World) -> bool {
        self.is_in_fight() && world.dragon_fight().is_some()
    }
}

impl Enemy for EnderDragonEntity {}

impl Entity for EnderDragonEntity {
    fn base(&self) -> &EntityBase {
        &self.base
    }

    fn entity_type(&self) -> EntityTypeRef {
        self.entity_type
    }

    fn parts(&self) -> &[Arc<dyn PartEntity>] {
        &self.parts
    }

    fn base_tick(&self) {
        Mob::base_tick_mob(self);
    }

    fn synced_data(&self) -> Option<&dyn EntitySyncedData> {
        Some(&self.entity_data)
    }

    fn update_data_before_sync(&self) {
        sync_dirty_mob_effects(&self.living_base, &self.entity_data);
    }

    fn sound_source(&self) -> SoundSource {
        SoundSource::Hostile
    }

    fn play_step_sound(&self, _pos: BlockPos, _block_state: BlockStateId) {}

    /// Vanilla `isPickable`: only the parts can be hit.
    fn is_pickable(&self) -> bool {
        false
    }

    /// Vanilla `checkDespawn` does nothing.
    fn check_despawn(&self) {}

    /// Vanilla `canRide`.
    fn can_ride(&self, _vehicle: &dyn Entity) -> bool {
        false
    }

    /// Vanilla `kill`: gone at once, and the fight counts it as killed.
    fn kill(&self, _world: &World) {
        self.set_removed(RemovalReason::Killed);
        self.game_event(&vanilla_game_events::ENTITY_DIE);
        if let Some(world) = self.level()
            && self.fight_in(&world)
            && let Some(fight) = world.dragon_fight()
        {
            fight.update_dragon(self);
            fight.set_dragon_killed(&world, self);
        }
    }

    fn save_additional(&self, nbt: &mut NbtCompound) {
        self.save_mob(nbt);
        let state = self.state.lock();
        nbt.insert(DRAGON_PHASE_TAG, self.phase().id());
        nbt.insert(DRAGON_DEATH_TIME_TAG, state.dragon_death_time);
        nbt.insert(SITTING_DAMAGE_RECEIVED_TAG, state.sitting_damage_received);
    }

    fn load_additional(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.load_mob(nbt);
        if let Some(phase) = nbt.int_value(DRAGON_PHASE_TAG) {
            self.set_phase(DragonPhase::from_id(phase));
        }
        let mut state = self.state.lock();
        state.dragon_death_time = nbt.int_value(DRAGON_DEATH_TIME_TAG).unwrap_or(0);
        state.sitting_damage_received = nbt.float_value(SITTING_DAMAGE_RECEIVED_TAG).unwrap_or(0.0);
    }
}

impl LivingEntity for EnderDragonEntity {
    fn living_base(&self) -> &LivingEntityBase {
        &self.living_base
    }

    fn get_health(&self) -> f32 {
        *self.entity_data.lock().living_entity().health.get()
    }

    fn set_health(&self, health: f32) {
        let clamped = health.clamp(0.0, self.get_max_health());
        self.entity_data
            .lock()
            .living_entity_mut()
            .health
            .set(clamped);
    }

    /// Vanilla `hurtServer`: an untargeted hit counts as a body hit.
    fn hurt_server(&self, world: &World, source: &DamageSource, amount: f32) -> bool {
        self.hurt_part(world, DragonPartKind::Body, source, amount)
    }

    /// Vanilla `handleKillingBlow`: a flying dragon starts dying over the portal.
    fn handle_killing_blow(&self) {
        if !self.phase().is_sitting() {
            self.set_health(1.0);
            self.set_phase(DragonPhase::Dying);
        }
    }

    /// Vanilla `knockback`: a perched dragon cannot be pushed.
    fn knockback(&self, power: f64, xd: f64, zd: f64) {
        if !self.phase().is_sitting() {
            self.default_knockback(power, xd, zd);
        }
    }

    /// Vanilla `tickDeath`: rises, sheds experience, then leaves the portal behind.
    fn tick_death(&self) {
        let Some(world) = self.level() else {
            return;
        };
        let fight = world.dragon_fight().filter(|_| self.is_in_fight());
        if let Some(fight) = fight {
            fight.update_dragon(self);
        }
        let death_time = {
            let mut state = self.state.lock();
            state.dragon_death_time += 1;
            state.dragon_death_time
        };
        let xp = if fight.is_some_and(|fight| !fight.has_previously_killed_dragon()) {
            FIRST_KILL_XP
        } else {
            REPEAT_KILL_XP
        };
        let mob_drops = world.get_game_rule(&MOB_DROPS);
        if death_time > DEATH_XP_START && death_time % DEATH_XP_INTERVAL == 0 && mob_drops {
            ExperienceOrbEntity::award(
                &world,
                self.position(),
                (xp as f32 * DEATH_XP_TRICKLE).floor() as i32,
            );
        }
        if death_time == 1 && !self.is_silent() {
            world.global_level_event(level_events::SOUND_DRAGON_DEATH, self.block_position(), 0);
        }
        let rise = DVec3::new(0.0, f64::from(DEATH_RISE), 0.0);
        let _ = self.move_without_physics(rise);
        for part in &self.typed_parts {
            part.base().set_old_position(part.position());
            part.base().set_old_rotation_to_current();
            part.set_part_position(part.position() + rise);
        }
        if death_time >= DEATH_DURATION {
            if mob_drops {
                ExperienceOrbEntity::award(
                    &world,
                    self.position(),
                    (xp as f32 * DEATH_XP_FINAL).floor() as i32,
                );
            }
            if let Some(fight) = fight {
                fight.set_dragon_killed(&world, self);
            }
            self.set_removed(RemovalReason::Killed);
            self.game_event(&vanilla_game_events::ENTITY_DIE);
        }
    }

    /// Vanilla `addEffect`: the dragon shrugs off every effect.
    fn add_mob_effect_with_source(
        &self,
        _effect: MobEffectInstance,
        _source: Option<&dyn Entity>,
    ) -> bool {
        false
    }

    /// Vanilla `canAttack`.
    fn can_attack(&self, target: &dyn LivingEntity) -> bool {
        Self::dragon_can_attack(target)
    }

    /// Vanilla `sanitizeScale`: the dragon never scales.
    fn sanitize_scale(&self, _scale: f32) -> f32 {
        1.0
    }

    fn hurt_sound(&self, _source: &DamageSource) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_ENDER_DRAGON_HURT)
    }

    fn sound_volume(&self) -> f32 {
        SOUND_VOLUME
    }

    fn ai_step(&self, _entity: &SharedEntity) -> Option<MoveResult> {
        self.dragon_ai_step();
        None
    }
}

impl Mob for EnderDragonEntity {
    fn mob_base(&self) -> &MobBase {
        &self.mob_base
    }

    fn mob_flags(&self) -> i8 {
        *self.entity_data.lock().mob().mob_flags.get()
    }

    fn set_mob_flags(&self, flags: i8) {
        self.entity_data.lock().mob_mut().mob_flags.set(flags);
    }

    fn ambient_sound(&self) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_ENDER_DRAGON_AMBIENT)
    }
}

/// Vanilla `PART_COUNT` is the length of `subEntities`.
const _: () = assert!(DragonPartKind::ALL.len() == PART_COUNT);

#[cfg(test)]
mod tests;
