//! Vanilla `DefaultDispenseItemBehavior`: ejects one item as an item entity.

use std::sync::Arc;

use glam::DVec3;
use steel_registry::item_stack::ItemStack;
use steel_registry::level_events;
use steel_utils::Direction;

use super::{BlockSource, DispenseItemBehavior};
use crate::world::World;

/// Vanilla `DEFAULT_ACCURACY`.
const DEFAULT_ACCURACY: f64 = 6.0;
/// Vanilla `getDispensePosition` scale.
const DISPENSE_POSITION_SCALE: f64 = 0.7;
/// Item entities spawn this far below the dispense position on vertical faces.
const VERTICAL_SPAWN_DROP: f64 = 0.125;
/// Item entities spawn this far below the dispense position on horizontal faces.
const HORIZONTAL_SPAWN_DROP: f64 = 0.156_25;
/// Vanilla's base push and its random extra, `nextDouble() * 0.1 + 0.2`.
const BASE_PUSH: f64 = 0.2;
const RANDOM_PUSH: f64 = 0.1;
/// Vanilla's upward launch speed.
const UPWARD_SPEED: f64 = 0.2;
/// Vanilla's per-accuracy triangle spread.
const SPREAD_PER_ACCURACY: f64 = 0.017_227_5;

/// What a behavior's `execute` produced: the slot's remaining stack and, for vanilla
/// `OptionalDispenseItemBehavior`s, whether it succeeded.
pub struct Dispensed {
    /// The stack the dispenser slot keeps.
    pub remaining: ItemStack,
    /// Vanilla `OptionalDispenseItemBehavior.isSuccess`.
    pub success: bool,
}

impl Dispensed {
    /// A successful dispense leaving `remaining`.
    #[must_use]
    pub const fn success(remaining: ItemStack) -> Self {
        Self {
            remaining,
            success: true,
        }
    }
}

/// Vanilla `DefaultDispenseItemBehavior`'s overridable steps. Implementors get vanilla's
/// final `dispense`: `execute`, then `playSound`, then `playAnimation`.
///
/// Vanilla `OptionalDispenseItemBehavior` stores its success flag on the shared behavior;
/// Steel returns it from `execute` in [`Dispensed`] instead.
pub trait DefaultDispense: Send + Sync {
    /// Vanilla `execute`.
    fn execute(&self, source: &BlockSource<'_>, mut stack: ItemStack) -> Dispensed {
        let one = stack.split(1);
        spawn_item(
            source.world,
            one,
            DEFAULT_ACCURACY,
            source.facing(),
            dispense_position(source),
        );
        Dispensed::success(stack)
    }

    /// Vanilla `playSound`.
    fn play_sound(&self, source: &BlockSource<'_>, _dispensed: &Dispensed) {
        play_default_sound(source);
    }

    /// Vanilla `playAnimation`.
    fn play_animation(&self, source: &BlockSource<'_>, direction: Direction) {
        play_default_animation(source, direction);
    }
}

impl<T: DefaultDispense> DispenseItemBehavior for T {
    fn dispense(&self, source: &BlockSource<'_>, stack: ItemStack) -> ItemStack {
        let dispensed = self.execute(source, stack);
        self.play_sound(source, &dispensed);
        self.play_animation(source, source.facing());
        dispensed.remaining
    }
}

/// Vanilla `DefaultDispenseItemBehavior`.
pub struct DefaultDispenseItemBehavior;

impl DefaultDispense for DefaultDispenseItemBehavior {}

/// Vanilla `DispenserBlock.getDispensePosition(source)`.
#[must_use]
pub fn dispense_position(source: &BlockSource<'_>) -> DVec3 {
    dispense_position_with(source, DISPENSE_POSITION_SCALE, DVec3::ZERO)
}

/// Vanilla `DispenserBlock.getDispensePosition(source, scale, offset)`.
#[must_use]
pub fn dispense_position_with(source: &BlockSource<'_>, scale: f64, offset: DVec3) -> DVec3 {
    source.center() + DVec3::from(source.facing().offset_vec()) * scale + offset
}

/// Vanilla `DefaultDispenseItemBehavior.spawnItem`.
///
/// Live dispensing uses Steel's runtime RNG with vanilla's distributions.
pub fn spawn_item(
    world: &Arc<World>,
    stack: ItemStack,
    accuracy: f64,
    direction: Direction,
    position: DVec3,
) {
    let drop = if direction.get_axis().is_vertical() {
        VERTICAL_SPAWN_DROP
    } else {
        HORIZONTAL_SPAWN_DROP
    };
    let spawn = DVec3::new(position.x, position.y - drop, position.z);
    let push = rand::random::<f64>() * RANDOM_PUSH + BASE_PUSH;
    let spread = SPREAD_PER_ACCURACY * accuracy;
    let step = DVec3::from(direction.offset_vec());
    let velocity = DVec3::new(
        triangle(step.x * push, spread),
        triangle(UPWARD_SPEED, spread),
        triangle(step.z * push, spread),
    );
    world.spawn_item_with_velocity(spawn, stack, velocity);
}

/// Vanilla `RandomSource.triangle`.
fn triangle(min: f64, max: f64) -> f64 {
    min + max * (rand::random::<f64>() - rand::random::<f64>())
}

/// Vanilla `playDefaultSound`.
pub fn play_default_sound(source: &BlockSource<'_>) {
    source
        .world
        .level_event(level_events::SOUND_DISPENSER_DISPENSE, source.pos, 0, None);
}

/// Vanilla `playDefaultAnimation`.
pub fn play_default_animation(source: &BlockSource<'_>, direction: Direction) {
    source.world.level_event(
        level_events::PARTICLES_SHOOT_SMOKE,
        source.pos,
        direction.get_3d_data_value(),
        None,
    );
}
