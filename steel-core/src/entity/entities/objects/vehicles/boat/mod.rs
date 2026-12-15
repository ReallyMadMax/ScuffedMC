//! Vanilla `AbstractBoat`: boats and rafts. They float on water, a player rider paddles
//! them from the client, and they pick up mobs that bump into them.

mod glue;
mod kinds;

use std::f32::consts::{FRAC_PI_4, FRAC_PI_8, PI};
use std::f64::consts::SQRT_2;
use std::sync::Arc;

use glam::DVec3;
use steel_math::{DEG_TO_RAD, trig, wrap_degrees};
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::entity_data::EntityPose;
use steel_registry::fluid::FluidStateExt as _;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_entity_data::AbstractBoatEntityData;
use steel_registry::vanilla_entity_type_tags::EntityTypeTag;
use steel_registry::{
    REGISTRY, TaggedRegistryExt as _, sound_events, vanilla_blocks, vanilla_game_events,
};
use steel_utils::entity_events::EntityStatus;
use steel_utils::locks::SyncMutex;
use steel_utils::{BlockPos, Direction, WorldAabb};

pub use kinds::{BoatEntity, ChestBoatEntity, ChestRaftEntity, RaftEntity};

use super::vehicle_entity::VehicleEntity;
use crate::behavior::{BLOCK_BEHAVIORS, BlockCollisionContext, InteractionResult};
use crate::entity::dismount_helper;
use crate::entity::selector::EntitySelector;
use crate::entity::{Entity, SharedEntity};
use crate::fluid::{get_fluid_state, get_height};
use crate::physics::MoverType;
use crate::player::Player;
use crate::world::{ServerLevelAccessor as _, World};

/// Vanilla `TIME_TO_EJECT`: ticks under water before a boat throws off its riders.
const TIME_TO_EJECT: f32 = 60.0;
/// Vanilla `PADDLE_SPEED` and `PADDLE_SOUND_TIME`, in radians of a paddle stroke.
const PADDLE_SPEED: f32 = FRAC_PI_8;
const PADDLE_SOUND_TIME: f32 = FRAC_PI_4;
const PADDLE_STROKE: f32 = PI * 2.0;
/// Vanilla `BUBBLE_TIME`: ticks over a bubble column before it sinks or launches the boat.
const BUBBLE_TIME: i32 = 60;
/// Vanilla `getDefaultGravity`.
pub(super) const BOAT_GRAVITY: f64 = 0.04;
/// Vanilla `getAirDrag`: boats keep all their speed in air.
pub(super) const BOAT_AIR_DRAG: f64 = 1.0;
/// Vanilla `getPassengerAttachmentPoint` seat offsets with two riders.
const FRONT_SEAT_OFFSET: f32 = 0.2;
const BACK_SEAT_OFFSET: f32 = -0.6;
const ANIMAL_SEAT_OFFSET: f32 = 0.2;
/// Vanilla `floatBoat`: a landing boat settles this far into the water.
const WATER_SURFACE_SINK: f64 = 0.101;
/// Vanilla `floatBoat`'s per-status horizontal friction and vertical forces.
const DEFAULT_FRICTION: f32 = 0.05;
const WATER_FRICTION: f32 = 0.9;
const UNDER_WATER_FRICTION: f32 = 0.45;
const UNDER_FLOWING_WATER_FALL: f64 = -7.0E-4;
const UNDER_WATER_BUOYANCY: f64 = 0.01;
const BUOYANCY_GRAVITY_DIVISOR: f64 = 0.65;
const BUOYANCY_DAMPING: f64 = 0.75;
/// Vanilla `handleBubbleColumnEffect`.
const BUBBLE_SINK_SPEED: f64 = -0.7;
const BUBBLE_LAUNCH_SPEED: f64 = 0.6;
/// Vanilla `tick`'s search for entities to pick up or push.
const PICKUP_INFLATE_XZ: f64 = 0.2;
const PICKUP_INFLATE_Y: f64 = -0.01;
/// Vanilla `clampRotation`: how far a rider may look away from the boat's heading.
const MAX_HEAD_ROTATION: f32 = 105.0;
/// Vanilla `calculatePassengerBodyYRot`: animals in a full boat sit sideways.
const ANIMAL_EVEN_ID_YAW: f32 = 90.0;
const ANIMAL_ODD_ID_YAW: f32 = 270.0;
/// Vanilla `getGroundFriction` and `checkInWater`'s probe below the hull.
const HULL_PROBE: f64 = 0.001;
/// Vanilla `getCollisionHorizontalEscapeVector`'s clearance.
const ESCAPE_CLEARANCE: f64 = 1.0E-5_f32 as f64;
/// Vanilla `onAboveBubbleColumn`: one tick in this many splashes.
const BUBBLE_SPLASH_CHANCE: u32 = 100;
/// Vanilla's paddle sound pitch: `0.8 + 0.4 * rand`.
const PADDLE_PITCH_BASE: f32 = 0.8;
const PADDLE_PITCH_SPREAD: f32 = 0.4;

/// Vanilla `AbstractBoat.Status`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoatStatus {
    /// Floating on water.
    InWater,
    /// Fully under still water.
    UnderWater,
    /// Fully under flowing water.
    UnderFlowingWater,
    /// Resting on blocks.
    OnLand,
    /// Neither on water nor on blocks.
    InAir,
}

impl BoatStatus {
    const fn is_under_water(status: Option<Self>) -> bool {
        matches!(status, Some(Self::UnderWater | Self::UnderFlowingWater))
    }
}

#[derive(Debug)]
struct AbstractBoatState {
    status: Option<BoatStatus>,
    old_status: Option<BoatStatus>,
    out_of_control_ticks: f32,
    delta_rotation: f32,
    water_level: f64,
    land_friction: f32,
    last_yd: f64,
    paddle_positions: [f32; 2],
    is_above_bubble_column: bool,
    bubble_column_direction_is_down: bool,
}

/// The state vanilla `AbstractBoat` keeps outside its synced data.
#[derive(Debug)]
pub struct AbstractBoatBase {
    state: SyncMutex<AbstractBoatState>,
}

impl AbstractBoatBase {
    /// Creates a boat's state.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            state: SyncMutex::new(AbstractBoatState {
                status: None,
                old_status: None,
                out_of_control_ticks: 0.0,
                delta_rotation: 0.0,
                water_level: 0.0,
                land_friction: 0.0,
                last_yd: 0.0,
                paddle_positions: [0.0; 2],
                is_above_bubble_column: false,
                bubble_column_direction_is_down: false,
            }),
        }
    }
}

impl Default for AbstractBoatBase {
    fn default() -> Self {
        Self::new()
    }
}

/// Vanilla `Entity.getCollisionHorizontalEscapeVector`.
fn collision_horizontal_escape_vector(
    collider_width: f64,
    colliding_width: f64,
    direction_degrees: f32,
) -> DVec3 {
    let distance = (collider_width + colliding_width + ESCAPE_CLEARANCE) / 2.0;
    let sin = -trig::sin(direction_degrees * DEG_TO_RAD);
    let cos = trig::cos(direction_degrees * DEG_TO_RAD);
    let largest = f64::from(sin.abs().max(cos.abs()));
    DVec3::new(
        f64::from(sin) * distance / largest,
        0.0,
        f64::from(cos) * distance / largest,
    )
}

/// Vanilla `AbstractBoat.canVehicleCollide`.
pub(crate) fn can_vehicle_collide(vehicle: &dyn Entity, entity: &dyn Entity) -> bool {
    (entity.can_be_collided_with(Some(vehicle)) || entity.is_pushable())
        && !vehicle.is_passenger_of_same_vehicle(entity)
}

/// Vanilla `AbstractBoat`.
pub trait AbstractBoat: VehicleEntity {
    /// The boat's state outside its synced data.
    fn boat_base(&self) -> &AbstractBoatBase;

    /// The boat's synced data.
    fn boat_data(&self) -> &SyncMutex<AbstractBoatEntityData>;

    /// Vanilla `rideHeight`: how high riders sit above the boat's feet.
    fn ride_height(&self) -> f64;

    /// Vanilla `getSinglePassengerXOffset`.
    fn single_passenger_x_offset(&self) -> f32 {
        0.0
    }

    /// Vanilla `getMaxPassengers`.
    fn max_passengers(&self) -> usize {
        2
    }

    /// Vanilla `setPaddleState`.
    fn set_paddle_state(&self, left: bool, right: bool) {
        let mut data = self.boat_data().lock();
        data.id_paddle_left.set(left);
        data.id_paddle_right.set(right);
    }

    /// Vanilla `getPaddleState`: whether `right` (else the left) paddle is rowing, which
    /// needs a rider in control.
    fn paddle_state(&self, right: bool) -> bool {
        let rowing = {
            let data = self.boat_data().lock();
            if right {
                *data.id_paddle_right.get()
            } else {
                *data.id_paddle_left.get()
            }
        };
        rowing && self.controlling_passenger().is_some()
    }

    /// The boat's current status.
    fn boat_status(&self) -> Option<BoatStatus> {
        self.boat_base().state.lock().status
    }

    /// Vanilla `isUnderWater`.
    fn boat_is_under_water(&self) -> bool {
        BoatStatus::is_under_water(self.boat_status())
    }

    /// Vanilla `hasEnoughSpaceFor`.
    fn has_enough_space_for(&self, entity: &dyn Entity) -> bool {
        entity.base().dimensions().width < self.base().dimensions().width
    }

    /// Vanilla `getStatus`, recording the water level or land friction it measured.
    fn compute_status(&self, world: &Arc<World>) -> BoatStatus {
        if let Some(status) = self.under_water_status(world) {
            self.boat_base().state.lock().water_level = self.bounding_box().max_y();
            return status;
        }
        if self.check_in_water(world) {
            return BoatStatus::InWater;
        }
        let friction = self.ground_friction(world);
        if friction > 0.0 {
            self.boat_base().state.lock().land_friction = friction;
            return BoatStatus::OnLand;
        }
        BoatStatus::InAir
    }

    /// Vanilla `getWaterLevelAbove`: the surface of the water stacked over the hull.
    fn water_level_above(&self, world: &Arc<World>) -> f32 {
        let aabb = self.bounding_box();
        let last_yd = self.boat_base().state.lock().last_yd;
        let min_x = aabb.min_x().floor() as i32;
        let max_x = aabb.max_x().ceil() as i32;
        let min_y = aabb.max_y().floor() as i32;
        let max_y = (aabb.max_y() - last_yd).ceil() as i32;
        let min_z = aabb.min_z().floor() as i32;
        let max_z = aabb.max_z().ceil() as i32;
        'layer: for y in min_y..max_y {
            let mut block_height = 0.0_f32;
            for x in min_x..max_x {
                for z in min_z..max_z {
                    let pos = BlockPos::new(x, y, z);
                    let fluid_state = get_fluid_state(world, pos);
                    if fluid_state.is_water() {
                        block_height = block_height.max(get_height(world, pos, fluid_state));
                    }
                    if block_height >= 1.0 {
                        continue 'layer;
                    }
                }
            }
            if block_height < 1.0 {
                return y as f32 + block_height;
            }
        }
        (max_y + 1) as f32
    }

    /// Vanilla `getGroundFriction`: the mean friction of the blocks under the hull.
    fn ground_friction(&self, world: &Arc<World>) -> f32 {
        let bb = self.bounding_box();
        let probe = WorldAabb::new(
            bb.min_x(),
            bb.min_y() - HULL_PROBE,
            bb.min_z(),
            bb.max_x(),
            bb.min_y(),
            bb.max_z(),
        );
        let x0 = probe.min_x().floor() as i32 - 1;
        let x1 = probe.max_x().ceil() as i32 + 1;
        let y0 = probe.min_y().floor() as i32 - 1;
        let y1 = probe.max_y().ceil() as i32 + 1;
        let z0 = probe.min_z().floor() as i32 - 1;
        let z1 = probe.max_z().ceil() as i32 + 1;
        let mut friction = 0.0_f32;
        let mut count = 0_u32;
        for x in x0..x1 {
            for z in z0..z1 {
                let edges = i32::from(x == x0 || x == x1 - 1) + i32::from(z == z0 || z == z1 - 1);
                if edges == 2 {
                    continue;
                }
                for y in y0..y1 {
                    if edges > 0 && (y == y0 || y == y1 - 1) {
                        continue;
                    }
                    let pos = BlockPos::new(x, y, z);
                    let state = world.get_block_state(pos);
                    let block = state.get_block();
                    if block == &vanilla_blocks::LILY_PAD {
                        continue;
                    }
                    let behavior = BLOCK_BEHAVIORS.get_behavior(block);
                    let context = BlockCollisionContext::empty();
                    let offset =
                        behavior.get_collision_shape_offset(state, world.as_ref(), pos, context);
                    let touches = behavior
                        .get_collision_shape(state, world.as_ref(), pos, context)
                        .iter()
                        .any(|shape| shape.at_block(pos).translate(offset).intersects(probe));
                    if touches {
                        friction += block.config.friction;
                        count += 1;
                    }
                }
            }
        }
        friction / count as f32
    }

    /// Vanilla `checkInWater`: whether the hull sits below a water surface, recording the
    /// highest surface.
    fn check_in_water(&self, world: &Arc<World>) -> bool {
        let bb = self.bounding_box();
        let min_x = bb.min_x().floor() as i32;
        let max_x = bb.max_x().ceil() as i32;
        let min_y = bb.min_y().floor() as i32;
        let max_y = (bb.min_y() + HULL_PROBE).ceil() as i32;
        let min_z = bb.min_z().floor() as i32;
        let max_z = bb.max_z().ceil() as i32;
        let mut in_water = false;
        let mut water_level = -f64::MAX;
        for x in min_x..max_x {
            for y in min_y..max_y {
                for z in min_z..max_z {
                    let pos = BlockPos::new(x, y, z);
                    let fluid_state = get_fluid_state(world, pos);
                    if fluid_state.is_water() {
                        let height = y as f32 + get_height(world, pos, fluid_state);
                        water_level = water_level.max(f64::from(height));
                        in_water |= bb.min_y() < f64::from(height);
                    }
                }
            }
        }
        self.boat_base().state.lock().water_level = water_level;
        in_water
    }

    /// Vanilla `isUnderwater`: whether water covers the hull, flowing water first.
    fn under_water_status(&self, world: &Arc<World>) -> Option<BoatStatus> {
        let aabb = self.bounding_box();
        let max_y = aabb.max_y() + HULL_PROBE;
        let x0 = aabb.min_x().floor() as i32;
        let x1 = aabb.max_x().ceil() as i32;
        let y0 = aabb.max_y().floor() as i32;
        let y1 = max_y.ceil() as i32;
        let z0 = aabb.min_z().floor() as i32;
        let z1 = aabb.max_z().ceil() as i32;
        let mut under_water = false;
        for x in x0..x1 {
            for y in y0..y1 {
                for z in z0..z1 {
                    let pos = BlockPos::new(x, y, z);
                    let fluid_state = get_fluid_state(world, pos);
                    if fluid_state.is_water()
                        && max_y < f64::from(y as f32 + get_height(world, pos, fluid_state))
                    {
                        if !fluid_state.is_source() {
                            return Some(BoatStatus::UnderFlowingWater);
                        }
                        under_water = true;
                    }
                }
            }
        }
        under_water.then_some(BoatStatus::UnderWater)
    }

    /// Vanilla `floatBoat`: gravity, buoyancy and friction for the current status.
    fn float_boat(&self, world: &Arc<World>) {
        let (old_status, status) = {
            let state = self.boat_base().state.lock();
            (state.old_status, state.status)
        };
        let mut vertical_speed = -self.get_gravity();
        let mut buoyancy = 0.0;
        let mut friction = DEFAULT_FRICTION;
        let landed_from_air = old_status == Some(BoatStatus::InAir)
            && status != Some(BoatStatus::InAir)
            && status != Some(BoatStatus::OnLand);
        if landed_from_air {
            self.boat_base().state.lock().water_level = self.bounding_box().max_y();
            let height = f64::from(self.base().dimensions().height);
            let target_y = f64::from(self.water_level_above(world)) - height + WATER_SURFACE_SINK;
            let position = self.position();
            let moved = self
                .bounding_box()
                .translate(DVec3::new(0.0, target_y - position.y, 0.0));
            if world.no_collision(moved) {
                let _ = self.try_set_position(DVec3::new(position.x, target_y, position.z));
                let velocity = self.velocity();
                self.set_velocity(DVec3::new(velocity.x, 0.0, velocity.z));
                self.boat_base().state.lock().last_yd = 0.0;
            }
            self.boat_base().state.lock().status = Some(BoatStatus::InWater);
            return;
        }
        match status {
            Some(BoatStatus::InWater) => {
                let water_level = self.boat_base().state.lock().water_level;
                buoyancy =
                    (water_level - self.position().y) / f64::from(self.base().dimensions().height);
                friction = WATER_FRICTION;
            }
            Some(BoatStatus::UnderFlowingWater) => {
                vertical_speed = UNDER_FLOWING_WATER_FALL;
                friction = WATER_FRICTION;
            }
            Some(BoatStatus::UnderWater) => {
                buoyancy = UNDER_WATER_BUOYANCY;
                friction = UNDER_WATER_FRICTION;
            }
            Some(BoatStatus::InAir) => friction = WATER_FRICTION,
            Some(BoatStatus::OnLand) => {
                let mut state = self.boat_base().state.lock();
                friction = state.land_friction;
                if self
                    .controlling_passenger()
                    .is_some_and(|controller| controller.as_player().is_some())
                {
                    state.land_friction /= 2.0;
                }
            }
            None => {}
        }
        let velocity = self.velocity();
        self.set_velocity(DVec3::new(
            velocity.x * f64::from(friction),
            velocity.y + vertical_speed,
            velocity.z * f64::from(friction),
        ));
        self.boat_base().state.lock().delta_rotation *= friction;
        if buoyancy > 0.0 {
            let velocity = self.velocity();
            self.set_velocity(DVec3::new(
                velocity.x,
                (velocity.y + buoyancy * (BOAT_GRAVITY / BUOYANCY_GRAVITY_DIVISOR))
                    * BUOYANCY_DAMPING,
                velocity.z,
            ));
        }
    }

    /// Vanilla `getPaddleSound`.
    fn paddle_sound(&self, world: &Arc<World>) -> Option<SoundEventRef> {
        match self.compute_status(world) {
            BoatStatus::InWater | BoatStatus::UnderWater | BoatStatus::UnderFlowingWater => {
                Some(&sound_events::ENTITY_BOAT_PADDLE_WATER)
            }
            BoatStatus::OnLand => Some(&sound_events::ENTITY_BOAT_PADDLE_LAND),
            BoatStatus::InAir => None,
        }
    }

    /// Vanilla `tick`.
    fn tick_boat(&self, entity: &SharedEntity) {
        let Some(world) = self.level() else {
            return;
        };
        let status = self.compute_status(&world);
        let out_of_control = {
            let mut state = self.boat_base().state.lock();
            state.old_status = state.status;
            state.status = Some(status);
            if BoatStatus::is_under_water(Some(status)) {
                state.out_of_control_ticks += 1.0;
            } else {
                state.out_of_control_ticks = 0.0;
            }
            state.out_of_control_ticks
        };
        if out_of_control >= TIME_TO_EJECT {
            self.eject_passengers();
        }
        if self.hurt_time() > 0 {
            self.set_hurt_time(self.hurt_time() - 1);
        }
        if self.damage() > 0.0 {
            self.set_damage(self.damage() - 1.0);
        }

        self.base_tick();
        if self.can_simulate_movement() {
            if self
                .first_passenger()
                .is_none_or(|passenger| passenger.as_player().is_none())
            {
                self.set_paddle_state(false, false);
            }
            self.float_boat(&world);
            let _ = Arc::clone(entity).move_entity(MoverType::SelfMovement, self.velocity());
        } else {
            self.set_velocity(DVec3::ZERO);
            self.boat_base().state.lock().delta_rotation = 0.0;
        }

        self.apply_effects_from_blocks();
        self.apply_effects_from_blocks();
        self.tick_bubble_column();
        self.tick_paddles(&world);
        self.pick_up_or_push_entities(&world);
    }

    /// Vanilla `tick`'s paddle strokes, with a sound at the start of each.
    fn tick_paddles(&self, world: &Arc<World>) {
        for side in [false, true] {
            let index = usize::from(side);
            if !self.paddle_state(side) {
                self.boat_base().state.lock().paddle_positions[index] = 0.0;
                continue;
            }
            let position = self.boat_base().state.lock().paddle_positions[index];
            if !self.is_silent()
                && position % PADDLE_STROKE <= PADDLE_SOUND_TIME
                && (position + PADDLE_SPEED) % PADDLE_STROKE >= PADDLE_SOUND_TIME
                && let Some(sound) = self.paddle_sound(world)
            {
                let (yaw, pitch) = self.rotation();
                let view = self.calculate_view_vector(pitch, yaw);
                let (dx, dz) = if side {
                    (-view.z, view.x)
                } else {
                    (view.z, -view.x)
                };
                let here = self.position();
                world.play_sound_at(
                    sound,
                    self.sound_source(),
                    DVec3::new(here.x + dx, here.y, here.z + dz),
                    1.0,
                    PADDLE_PITCH_BASE + PADDLE_PITCH_SPREAD * rand::random::<f32>(),
                    None,
                );
            }
            self.boat_base().state.lock().paddle_positions[index] = position + PADDLE_SPEED;
        }
    }

    /// Vanilla `tick`'s last step: entities bumping the boat board it, unless a player
    /// steers it, or else get pushed.
    fn pick_up_or_push_entities(&self, world: &Arc<World>) {
        let area =
            self.bounding_box()
                .inflate_xyz(PICKUP_INFLATE_XZ, PICKUP_INFLATE_Y, PICKUP_INFLATE_XZ);
        let id = self.id();
        let pushable = EntitySelector::pushable_by(self.as_entity_event_source());
        let entities = world
            .get_entities_in_aabb_matching(&area, |entity| entity.id() != id && pushable(entity));
        if entities.is_empty() {
            return;
        }
        let add_new_passengers = self
            .controlling_passenger()
            .is_none_or(|controller| controller.as_player().is_none());
        let Some(boat) = world.get_entity_by_id(id) else {
            return;
        };
        for entity in entities {
            if entity.has_passenger(self.as_entity_event_source()) {
                continue;
            }
            let boards = add_new_passengers
                && self.passengers().len() < self.max_passengers()
                && !entity.is_passenger()
                && self.has_enough_space_for(entity.as_ref())
                && entity.as_living_entity().is_some()
                && !REGISTRY.entity_types.is_in_tag(
                    entity.entity_type(),
                    &EntityTypeTag::CANNOT_BE_PUSHED_ONTO_BOATS,
                );
            if boards {
                let _ = entity.start_riding(&boat);
            } else {
                self.push_entity(entity.as_ref());
            }
        }
    }

    /// Vanilla `onAboveBubbleColumn`.
    fn boat_on_above_bubble_column(&self, drag_down: bool) {
        {
            let mut state = self.boat_base().state.lock();
            state.is_above_bubble_column = true;
            state.bubble_column_direction_is_down = drag_down;
        }
        let mut data = self.boat_data().lock();
        if *data.id_bubble_time.get() == 0 {
            data.id_bubble_time.set(BUBBLE_TIME);
        }
        drop(data);
        if !self.boat_is_under_water() && rand::random_range(0..BUBBLE_SPLASH_CHANCE) == 0 {
            // VANILLA CLIENT-LOCAL: the splash sound and particle.
            let controller = self.controlling_passenger();
            self.game_event_with_source_entity(&vanilla_game_events::SPLASH, controller.as_deref());
        }
    }

    /// Vanilla `tickBubbleColumn` on the server: sinks or launches the boat after a while
    /// over a bubble column.
    fn tick_bubble_column(&self) {
        let (above, down) = {
            let state = self.boat_base().state.lock();
            (
                state.is_above_bubble_column,
                state.bubble_column_direction_is_down,
            )
        };
        if !above {
            self.boat_data().lock().id_bubble_time.set(0);
        }
        let bubble_time = *self.boat_data().lock().id_bubble_time.get();
        if bubble_time <= 0 {
            return;
        }
        let bubble_time = bubble_time - 1;
        self.boat_data().lock().id_bubble_time.set(bubble_time);
        if BUBBLE_TIME - bubble_time - 1 > 0 && bubble_time == 0 {
            if down {
                self.eject_passengers();
                self.broadcast_entity_event(EntityStatus::BoatSink);
            } else {
                self.broadcast_entity_event(EntityStatus::BoatLaunch);
            }
            self.handle_bubble_column_effect(down);
        }
        self.boat_base().state.lock().is_above_bubble_column = false;
    }

    /// Vanilla `handleBubbleColumnEffect`.
    fn handle_bubble_column_effect(&self, drag_down: bool) {
        if !self.can_simulate_movement() {
            return;
        }
        let velocity = self.velocity();
        if drag_down {
            self.set_velocity(velocity + DVec3::new(0.0, BUBBLE_SINK_SPEED, 0.0));
        } else {
            self.set_velocity(DVec3::new(velocity.x, BUBBLE_LAUNCH_SPEED, velocity.z));
        }
    }

    /// Vanilla `push`: boats push boats they overlap, other entities only from below.
    fn boat_push_entity(&self, entity: &dyn Entity) {
        let other = entity.bounding_box();
        let own = self.bounding_box();
        let pushes = if entity.as_abstract_boat().is_some() {
            other.min_y() < own.max_y()
        } else {
            other.min_y() <= own.min_y()
        };
        if pushes {
            self.default_push_entity(entity);
        }
    }

    /// Vanilla `getPassengerAttachmentPoint`.
    fn boat_passenger_attachment_point(&self, passenger: &dyn Entity) -> DVec3 {
        let passengers = self.passengers();
        let mut offset = self.single_passenger_x_offset();
        if passengers.len() > 1 {
            offset = if passengers
                .first()
                .is_some_and(|first| first.id() == passenger.id())
            {
                FRONT_SEAT_OFFSET
            } else {
                BACK_SEAT_OFFSET
            };
            if passenger.as_animal().is_some() {
                offset += ANIMAL_SEAT_OFFSET;
            }
        }
        let angle = -self.rotation().0 * DEG_TO_RAD;
        let (sin, cos) = (f64::from(trig::sin(angle)), f64::from(trig::cos(angle)));
        let z = f64::from(offset);
        DVec3::new(z * sin, self.ride_height(), z * cos)
    }

    /// Vanilla `positionRider`: riders turn with the boat and keep facing roughly forward.
    fn boat_position_rider(&self, passenger: &dyn Entity) {
        if REGISTRY
            .entity_types
            .is_in_tag(passenger.entity_type(), &EntityTypeTag::CAN_TURN_IN_BOATS)
        {
            return;
        }
        if passenger.can_simulate_movement() {
            let delta = self.boat_base().state.lock().delta_rotation;
            let (yaw, pitch) = passenger.rotation();
            passenger.set_rotation((yaw + delta, pitch));
            if let Some(living) = passenger.as_living_entity() {
                living.set_y_head_rot(living.y_head_rot() + delta);
            }
        }
        self.clamp_rotation(passenger);
    }

    /// Vanilla `clampRotation`.
    fn clamp_rotation(&self, passenger: &dyn Entity) -> f32 {
        let body_yaw = self.passenger_body_y_rot(passenger);
        if let Some(living) = passenger.as_living_entity() {
            living.set_y_body_rot(body_yaw);
        }
        let (yaw, pitch) = passenger.rotation();
        if let Some(mob) = passenger.as_mob() {
            passenger.set_rotation((body_yaw, pitch));
            mob.clamp_head_rotation_to_body();
            return wrap_degrees(body_yaw - passenger.rotation().0);
        }
        let delta = wrap_degrees(yaw - body_yaw);
        let target_delta = delta.clamp(-MAX_HEAD_ROTATION, MAX_HEAD_ROTATION);
        passenger.set_rotation((yaw + target_delta - delta, pitch));
        target_delta - delta
    }

    /// Vanilla `calculatePassengerBodyYRot`.
    fn passenger_body_y_rot(&self, passenger: &dyn Entity) -> f32 {
        let yaw = self.rotation().0;
        if passenger.as_animal().is_some() && self.passengers().len() == self.max_passengers() {
            yaw + if passenger.id() % 2 == 0 {
                ANIMAL_EVEN_ID_YAW
            } else {
                ANIMAL_ODD_ID_YAW
            }
        } else {
            yaw
        }
    }

    /// Vanilla `getDismountLocationForPassenger`: beside the boat over dry floor where a
    /// pose fits, else on top of the boat.
    fn boat_dismount_location(&self, passenger: &dyn Entity) -> DVec3 {
        let position = self.position();
        let on_top = DVec3::new(position.x, self.bounding_box().max_y(), position.z);
        let Some(world) = self.level() else {
            return on_top;
        };
        let direction = collision_horizontal_escape_vector(
            f64::from(self.base().dimensions().width) * SQRT_2,
            f64::from(passenger.base().dimensions().width),
            passenger.rotation().0,
        );
        let target_x = position.x + direction.x;
        let target_z = position.z + direction.z;
        let target = BlockPos::containing(target_x, self.bounding_box().max_y(), target_z);
        let below = target.below();
        if get_fluid_state(&world, below).is_water() {
            return on_top;
        }
        let mut targets = Vec::new();
        let target_floor = dismount_helper::block_floor_height_at(&world, target);
        if dismount_helper::is_block_floor_valid(target_floor) {
            targets.push(DVec3::new(
                target_x,
                f64::from(target.y()) + target_floor,
                target_z,
            ));
        }
        let below_floor = dismount_helper::block_floor_height_at(&world, below);
        if dismount_helper::is_block_floor_valid(below_floor) {
            targets.push(DVec3::new(
                target_x,
                f64::from(below.y()) + below_floor,
                target_z,
            ));
        }
        let poses = passenger
            .as_living_entity()
            .map_or(&[EntityPose::Standing][..], |living| {
                living.dismount_poses()
            });
        for &pose in poses {
            for &location in &targets {
                if dismount_helper::can_dismount_to_pose(&world, location, passenger, pose) {
                    passenger.set_pose(pose);
                    return location;
                }
            }
        }
        on_top
    }

    /// Vanilla `checkFallDamage`: only falls onto non-water count, and landing resets them.
    fn boat_check_fall_damage(&self, vertical_movement: f64, on_ground: bool, world: &Arc<World>) {
        self.boat_base().state.lock().last_yd = self.velocity().y;
        if self.is_passenger() {
            return;
        }
        if on_ground {
            self.reset_fall_distance();
        } else if !get_fluid_state(world, self.block_position().below()).is_water()
            && vertical_movement < 0.0
        {
            self.set_fall_distance(self.fall_distance() - vertical_movement);
        }
    }

    /// Vanilla `canAddPassenger`.
    fn boat_can_add_passenger(&self) -> bool {
        self.passengers().len() < self.max_passengers() && !self.is_eye_in_water()
    }

    /// Vanilla `getControllingPassenger`: a player in the front seat.
    fn boat_controlling_passenger(&self) -> Option<SharedEntity> {
        self.first_passenger()
            .filter(|passenger| passenger.as_player().is_some())
    }

    /// Vanilla `interact`: boarding, unless sneaking or the boat has sunk too long.
    fn boat_interact(&self, player: &Player) -> InteractionResult {
        let sunk = self.boat_base().state.lock().out_of_control_ticks >= TIME_TO_EJECT;
        if player.is_secondary_use_active() || sunk {
            return InteractionResult::Pass;
        }
        let Some(world) = self.level() else {
            return InteractionResult::Pass;
        };
        let Some(boat) = world.get_entity_by_id(self.id()) else {
            return InteractionResult::Pass;
        };
        if player.start_riding(&boat) {
            InteractionResult::Success
        } else {
            InteractionResult::Pass
        }
    }

    /// Vanilla `getMotionDirection`.
    fn boat_motion_direction(&self) -> Direction {
        self.direction_yaw().rotate_y_clockwise()
    }
}

#[cfg(test)]
mod tests;
