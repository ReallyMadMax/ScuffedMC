//! The armadillo's brain: rolling up at danger, peeking and unrolling, panicking,
//! temptation and breeding.

use std::sync::{Arc, Weak};

use glam::DVec3;
use steel_math::angle::wrap_degrees;
use steel_registry::entity_data::ArmadilloState;
use steel_registry::entity_type::EntityTypeRef;
use steel_registry::item_stack::ItemStack;
use steel_registry::{vanilla_blocks, vanilla_damage_types, vanilla_entities, vanilla_items};
use steel_utils::locks::SyncMutex;
use steel_utils::types::{GameType, InteractionHand};
use steel_utils::value_providers::UniformIntProvider;
use steel_utils::{BlockPos, WorldAabb};

use super::{FLOOR_Y, field, hold, on_floor, set, spawn_armadillo, spawn_player, tick, tick_until};
use crate::behavior::InteractionResult;
use crate::entity::ai::brain::Activity;
use crate::entity::ai::brain::behavior::{BehaviorContext, BehaviorControl as _, RandomLookAround};
use crate::entity::ai::brain::memory::{self, WalkTarget};
use crate::entity::damage::DamageSource;
use crate::entity::entities::{ArmadilloEntity, MinecartEntity};
use crate::entity::{
    AgeableMob, Animal, Entity, EntityBase, LivingEntity, LivingEntityBase, Mob, MobBase,
    PathfinderMob, SharedEntity, next_entity_id,
};
use crate::player::Player;
use crate::world::World;

/// Within this many ticks the sensors notice a threat and the armadillo rolls up.
const SCARE_TICKS: usize = 200;
/// Vanilla `ArmadilloState.ROLLING.animationDuration`: rolling up takes this long,
/// in ticks, before the armadillo counts as scared.
const ROLLING_ANIMATION_TICKS: usize = 10;
/// Within this many ticks a forgotten danger lets the armadillo unroll.
const UNROLL_TICKS: usize = 300;
const TEMPT_TICKS: usize = 200;
/// Vanilla `SPEED_MULTIPLIER_WHEN_TEMPTED`.
const TEMPTED_SPEED: f32 = 1.25;
const BREEDING_TICKS: usize = 600;
/// Ticks a panicking or swimming armadillo is watched for rolling up.
const WATCH_TICKS: usize = 100;
/// A push moving the armadillo along, its yaw facing elsewhere, and how long it lasts.
const PUSH: DVec3 = DVec3::new(0.2, 0.0, 0.0);
const PUSHED_YAW: f32 = 90.0;
const PUSH_TICKS: usize = 5;
/// Long enough that the danger memory never runs out during a test.
const LASTING_DANGER_TICKS: i64 = 10_000;
const STACK_SIZE: i32 = 64;
/// Vanilla `SensorType.ARMADILLO_SCARE_DETECTED` scans this often, in ticks.
const SCARE_SENSOR_TICKS: usize = 5;
/// Vanilla `MobSensor` and `actuallyHurt`: danger is remembered this long, in ticks.
const DANGER_MEMORY_TICKS: i64 = 80;
/// Vanilla `ArmadilloState.UNROLLING.animationDuration`, in ticks.
const UNROLLING_ANIMATION_TICKS: i64 = 30;
/// Enough ticks to watch the scare sensor renew the danger a few times.
const SCARE_SENSOR_RENEWALS_WATCHED: usize = 20;
/// Vanilla's idle `RandomLookAround(UniformInt.of(150, 250), 30.0F, 0.0F, 0.0F)`.
const LOOK_AROUND_INTERVAL: UniformIntProvider = UniformIntProvider {
    min_inclusive: 150,
    max_inclusive: 250,
};
const LOOK_AROUND_MAX_YAW: f32 = 30.0;
/// Glances sampled to see both directions and the yaw limit.
const GLANCES: usize = 32;
/// Ticks an idle armadillo is watched glancing around.
const GLANCE_WATCH_TICKS: usize = 64;
const GLANCE_BODY_YAW: f32 = 40.0;
/// The sine table vanilla's rotations read is this coarse, in degrees.
const YAW_TOLERANCE: f32 = 0.1;
/// The swimming test's pool covers these blocks on both horizontal axes.
const POOL_MIN: i32 = 3;
const POOL_MAX: i32 = 6;
/// The pool's walls rise this far above the floor.
const POOL_WALL_HEIGHT: i32 = 4;

/// A bare zombie-typed living entity, standing in for the undead.
struct Undead {
    base: EntityBase,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    mob_flags: SyncMutex<i8>,
    health: SyncMutex<f32>,
}

crate::entity::impl_test_downcast_type!(Undead);

impl Undead {
    fn new(entity_type: EntityTypeRef, position: DVec3, world: Weak<World>) -> Self {
        Self {
            base: EntityBase::new(next_entity_id(), position, entity_type.dimensions, world),
            living_base: LivingEntityBase::new(entity_type),
            mob_base: MobBase::new(),
            mob_flags: SyncMutex::new(0),
            health: SyncMutex::new(1.0),
        }
    }
}

impl Entity for Undead {
    fn base(&self) -> &EntityBase {
        &self.base
    }

    fn entity_type(&self) -> EntityTypeRef {
        &vanilla_entities::ZOMBIE
    }
}

impl LivingEntity for Undead {
    fn living_base(&self) -> &LivingEntityBase {
        &self.living_base
    }

    fn get_health(&self) -> f32 {
        *self.health.lock()
    }

    fn set_health(&self, health: f32) {
        *self.health.lock() = health;
    }
}

impl Mob for Undead {
    fn mob_base(&self) -> &MobBase {
        &self.mob_base
    }

    fn mob_flags(&self) -> i8 {
        *self.mob_flags.lock()
    }

    fn set_mob_flags(&self, flags: i8) {
        *self.mob_flags.lock() = flags;
    }
}

fn sprinting_player(world: &Arc<World>, position: DVec3) -> Arc<Player> {
    let player = spawn_player(world, "Sprinter", position);
    player.set_sprinting(true);
    player
}

fn player_attack(player: &Arc<Player>) -> DamageSource {
    DamageSource::environment(&vanilla_damage_types::PLAYER_ATTACK)
        .with_causing_entity(Arc::clone(player) as SharedEntity)
}

#[test]
fn sprinting_players_the_undead_and_attackers_nearby_scare_armadillos() {
    let fixture = field("armadillo_scared_by");
    let world = &fixture.world;
    let armadillo = spawn_armadillo(world, on_floor(4.5, 4.5));
    let player = spawn_player(world, "Walker", on_floor(8.5, 4.5));

    assert!(!armadillo.is_scared_by(player.as_ref()), "walking is fine");
    player.set_sprinting(true);
    assert!(armadillo.is_scared_by(player.as_ref()));
    assert!(player.try_set_position(on_floor(12.5, 4.5)).is_ok());
    assert!(
        !armadillo.is_scared_by(player.as_ref()),
        "seven blocks away is too far"
    );
    assert!(
        player
            .try_set_position(on_floor(8.5, 4.5) + DVec3::new(0.0, 3.0, 0.0))
            .is_ok()
    );
    assert!(
        !armadillo.is_scared_by(player.as_ref()),
        "two blocks up is too far"
    );
    assert!(player.try_set_position(on_floor(8.5, 4.5)).is_ok());
    player.restore_game_modes(GameType::Spectator, None);
    assert!(
        !armadillo.is_scared_by(player.as_ref()),
        "spectators are not seen"
    );
    player.restore_game_modes(GameType::Survival, None);
    player.set_sprinting(false);

    let undead = Undead::new(
        &vanilla_entities::ZOMBIE,
        on_floor(6.5, 4.5),
        Arc::downgrade(world),
    );
    assert!(armadillo.is_scared_by(&undead), "the undead always scare");

    let minecart: SharedEntity = Arc::new(MinecartEntity::new(
        &vanilla_entities::MINECART,
        next_entity_id(),
        on_floor(8.5, 4.5),
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::clone(&minecart))
        .expect("the minecart attaches to the loaded chunk");
    assert!(player.start_riding(&minecart));
    assert!(
        armadillo.is_scared_by(player.as_ref()),
        "riding players scare even still"
    );
    player.stop_riding();

    assert!(armadillo.hurt_server(world, &player_attack(&player), 1.0));
    assert!(
        armadillo.is_scared_by(player.as_ref()),
        "the attacker scares even walking"
    );
}

#[test]
fn a_threat_rolls_the_armadillo_up_until_the_danger_passes() {
    let fixture = field("armadillo_rolls_up");
    let world = &fixture.world;
    let armadillo = spawn_armadillo(world, on_floor(4.5, 4.5));
    let player = sprinting_player(world, on_floor(7.5, 4.5));
    let brain = armadillo.living_base().brain();

    assert!(
        tick_until(world, &[&armadillo], SCARE_TICKS, || armadillo.state()
            == ArmadilloState::Rolling),
        "the sprinting player scares the armadillo"
    );
    assert!(brain.is_active(Activity::PANIC));
    for _ in 0..ROLLING_ANIMATION_TICKS {
        tick(world, &[&armadillo]);
        assert_eq!(armadillo.state(), ArmadilloState::Rolling);
    }
    tick(world, &[&armadillo]);
    assert_eq!(
        armadillo.state(),
        ArmadilloState::Scared,
        "rolled up after the rolling animation"
    );

    // The scare sensor renews the danger every five ticks while the threat lasts.
    let danger_left = || {
        brain
            .time_until_expiry(&memory::DANGER_DETECTED_RECENTLY)
            .unwrap_or_default()
    };
    let renewals: Vec<i64> = (0..SCARE_SENSOR_RENEWALS_WATCHED)
        .map(|_| {
            tick(world, &[&armadillo]);
            danger_left()
        })
        .collect();
    assert_eq!(
        (renewals.iter().min(), renewals.iter().max()),
        (
            Some(&(DANGER_MEMORY_TICKS - SCARE_SENSOR_TICKS as i64 + 1)),
            Some(&DANGER_MEMORY_TICKS)
        ),
        "{renewals:?}"
    );

    player.set_sprinting(false);
    assert!(
        tick_until(world, &[&armadillo], UNROLL_TICKS, || armadillo.state()
            == ArmadilloState::Unrolling),
        "the armadillo unrolls once the danger is nearly forgotten"
    );
    assert_eq!(
        danger_left(),
        UNROLLING_ANIMATION_TICKS - 1,
        "unrolling starts as soon as the danger has less left than the animation"
    );
    assert!(
        tick_until(world, &[&armadillo], UNROLL_TICKS, || armadillo.state()
            == ArmadilloState::Idle),
        "the armadillo stands up"
    );
    assert!(!brain.has_memory_value(&memory::DANGER_DETECTED_RECENTLY));
    tick(world, &[&armadillo]);
    assert!(brain.is_active(Activity::IDLE));

    player.set_sprinting(true);
    assert!(
        tick_until(world, &[&armadillo], SCARE_TICKS, || armadillo.state()
            == ArmadilloState::Rolling),
        "a new threat curls it up again"
    );
}

#[test]
fn a_returning_threat_curls_an_unrolling_armadillo_back_up() {
    let fixture = field("armadillo_rolls_back_up");
    let world = &fixture.world;
    let armadillo = spawn_armadillo(world, on_floor(4.5, 4.5));
    let player = sprinting_player(world, on_floor(7.5, 4.5));
    assert!(tick_until(world, &[&armadillo], SCARE_TICKS, || {
        armadillo.state() == ArmadilloState::Scared
    }));
    player.set_sprinting(false);
    assert!(tick_until(world, &[&armadillo], UNROLL_TICKS, || {
        armadillo.state() == ArmadilloState::Unrolling
    }));

    player.set_sprinting(true);

    assert!(
        tick_until(world, &[&armadillo], SCARE_TICKS, || armadillo.state()
            == ArmadilloState::Scared),
        "the danger is back before the armadillo stood up"
    );
}

#[test]
fn a_swimming_armadillo_does_not_roll_up() {
    let fixture = field("armadillo_swimming");
    let world = &fixture.world;
    // A two-deep pool on stone, walled in too high to jump out of.
    for x in POOL_MIN - 1..=POOL_MAX + 1 {
        for z in POOL_MIN - 1..=POOL_MAX + 1 {
            let inside = (POOL_MIN..=POOL_MAX).contains(&x) && (POOL_MIN..=POOL_MAX).contains(&z);
            set(
                world,
                BlockPos::new(x, FLOOR_Y - 1, z),
                &vanilla_blocks::STONE,
            );
            for y in FLOOR_Y..=FLOOR_Y + POOL_WALL_HEIGHT {
                let block = if !inside {
                    &vanilla_blocks::STONE
                } else if y <= FLOOR_Y + 1 {
                    &vanilla_blocks::WATER
                } else {
                    continue;
                };
                set(world, BlockPos::new(x, y, z), block);
            }
        }
    }
    let armadillo = spawn_armadillo(world, DVec3::new(4.5, f64::from(FLOOR_Y), 4.5));
    armadillo.refresh_fluid_contact();
    let _player = sprinting_player(world, on_floor(8.5, 4.5));

    let brain = armadillo.living_base().brain();
    let mut noticed_danger = false;
    for _ in 0..WATCH_TICKS {
        tick(world, &[&armadillo]);
        assert_eq!(armadillo.state(), ArmadilloState::Idle);
        noticed_danger |= brain.has_memory_value(&memory::DANGER_DETECTED_RECENTLY);
    }
    // Swimming armadillos bob out of the water now and then, noticing the danger.
    assert!(noticed_danger, "the danger was noticed");
}

#[test]
fn a_burning_floor_makes_the_armadillo_panic_instead_of_rolling_up() {
    let fixture = field("armadillo_panics");
    let world = &fixture.world;
    let armadillo = spawn_armadillo(world, on_floor(4.5, 4.5));
    let _player = sprinting_player(world, on_floor(7.5, 4.5));
    assert!(tick_until(world, &[&armadillo], SCARE_TICKS, || {
        armadillo.state() == ArmadilloState::Scared
    }));

    assert!(armadillo.hurt_server(
        world,
        &DamageSource::environment(&vanilla_damage_types::HOT_FLOOR),
        1.0
    ));
    assert_eq!(
        armadillo.state(),
        ArmadilloState::Idle,
        "the heat unrolls it"
    );
    assert!(
        tick_until(world, &[&armadillo], SCARE_TICKS, || armadillo
            .is_panicking()),
        "the heat makes it panic"
    );

    let brain = armadillo.living_base().brain();
    while armadillo.is_panicking() {
        tick(world, &[&armadillo]);
        assert_eq!(armadillo.state(), ArmadilloState::Idle);
        assert!(!brain.is_active(Activity::PANIC));
    }
}

#[test]
fn an_attack_curls_the_armadillo_up_without_panicking_it() {
    let fixture = field("armadillo_attack_no_panic");
    let world = &fixture.world;
    let player = spawn_player(world, "Attacker", on_floor(8.5, 4.5));
    let armadillo = spawn_armadillo(world, on_floor(4.5, 4.5));

    assert!(armadillo.hurt_server(world, &player_attack(&player), 1.0));

    for _ in 0..WATCH_TICKS {
        tick(world, &[&armadillo]);
        assert!(
            !armadillo.is_panicking(),
            "only environmental harm panics it"
        );
    }
}

#[test]
fn panicking_makes_a_curled_up_armadillo_stand_up_and_forget_the_danger() {
    let fixture = field("armadillo_panic_unrolls");
    let world = &fixture.world;
    let armadillo = spawn_armadillo(world, on_floor(4.5, 4.5));
    let _player = sprinting_player(world, on_floor(7.5, 4.5));
    assert!(tick_until(world, &[&armadillo], SCARE_TICKS, || {
        armadillo.state() == ArmadilloState::Scared
    }));
    let brain = armadillo.living_base().brain();

    brain.set_memory(&memory::IS_PANICKING, true);
    tick(world, &[&armadillo]);

    assert_eq!(
        armadillo.state(),
        ArmadilloState::Idle,
        "the panic unrolls it"
    );
    assert!(
        tick_until(world, &[&armadillo], SCARE_SENSOR_TICKS, || !brain
            .has_memory_value(&memory::DANGER_DETECTED_RECENTLY)),
        "a panicking armadillo forgets the danger"
    );
}

#[test]
fn rolling_up_stops_the_armadillo_in_its_tracks() {
    let fixture = field("armadillo_roll_up_stops");
    let world = &fixture.world;
    let armadillo = spawn_armadillo(world, on_floor(4.5, 4.5));
    assert!(armadillo.move_to_pos(on_floor(12.5, 4.5), 1.0));
    assert!(!armadillo.mob_base().navigation().lock().is_done());

    armadillo.set_in_love(None);

    armadillo.roll_up();

    assert!(armadillo.mob_base().navigation().lock().is_done());
    assert_eq!(armadillo.velocity(), DVec3::ZERO);
    assert!(!armadillo.is_in_love(), "rolling up ends the love mode");
}

#[test]
fn a_rolled_up_armadillo_pushed_along_keeps_its_body_turned() {
    let fixture = field("armadillo_rolled_body");
    let world = &fixture.world;
    let armadillo = spawn_armadillo(world, on_floor(4.5, 4.5));
    armadillo.living_base().brain().set_memory_with_expiry(
        &memory::DANGER_DETECTED_RECENTLY,
        true,
        LASTING_DANGER_TICKS,
    );
    armadillo.switch_to_state(ArmadilloState::Scared);
    armadillo.set_rotation((PUSHED_YAW, 0.0));
    armadillo.set_y_body_rot(0.0);

    for _ in 0..PUSH_TICKS {
        armadillo.set_velocity(PUSH);
        tick(world, &[&armadillo]);
    }

    assert!(armadillo.position().x > 4.5, "the push moves it");
    assert!(
        armadillo.y_body_rot().abs() < f32::EPSILON,
        "body {}",
        armadillo.y_body_rot()
    );
}

/// The yaw, in degrees, of the glance from `eyes` to `look`, relative to `y_rot`.
fn glance_yaw(eyes: DVec3, look: DVec3, y_rot: f32) -> f32 {
    let direction = look - eyes;
    assert!((direction.length() - 1.0).abs() < 1e-3, "one block ahead");
    assert!(direction.y.abs() < 1e-3, "level, at zero pitch");
    let yaw = (-direction.x).atan2(direction.z).to_degrees() as f32;
    wrap_degrees(yaw - y_rot)
}

#[test]
fn random_look_around_glances_either_way_within_its_yaw_limit() {
    let fixture = field("armadillo_looks_around");
    let world = &fixture.world;
    let armadillo = spawn_armadillo(world, on_floor(4.5, 4.5));
    armadillo.set_rotation((GLANCE_BODY_YAW, 0.0));
    let entity: SharedEntity = Arc::<ArmadilloEntity>::clone(&armadillo);
    let mut look_around =
        RandomLookAround::new(LOOK_AROUND_INTERVAL, LOOK_AROUND_MAX_YAW, 0.0, 0.0);
    let ctx = BehaviorContext {
        world,
        body: armadillo.as_ref(),
        entity: &entity,
        game_time: world.game_time(),
    };
    let brain = armadillo.living_base().brain();
    let eyes = DVec3::new(4.5, armadillo.get_eye_y(), 4.5);
    let (mut left, mut right) = (false, false);

    for _ in 0..GLANCES {
        assert!(look_around.try_start(&ctx));
        let cooldown = brain
            .get_memory(&memory::GAZE_COOLDOWN_TICKS)
            .expect("a gaze cooldown");
        assert!(
            (LOOK_AROUND_INTERVAL.min_inclusive..=LOOK_AROUND_INTERVAL.max_inclusive)
                .contains(&cooldown)
        );
        let look = brain
            .get_memory(&memory::LOOK_TARGET)
            .expect("a look target")
            .current_position();
        let yaw = glance_yaw(eyes, look, GLANCE_BODY_YAW);
        assert!(
            yaw.abs() <= LOOK_AROUND_MAX_YAW + YAW_TOLERANCE,
            "yaw {yaw}"
        );
        left |= yaw < 0.0;
        right |= yaw > 0.0;
        assert!(
            !look_around.try_start(&ctx),
            "the cooldown and look target keep it from glancing again"
        );
        look_around.do_stop(&ctx);
        brain.erase_memory(&memory::LOOK_TARGET);
        brain.erase_memory(&memory::GAZE_COOLDOWN_TICKS);
    }
    assert!(left && right, "glances go both ways");
}

#[test]
fn idle_armadillos_glance_no_more_than_thirty_degrees_aside() {
    let fixture = field("armadillo_glances");
    let world = &fixture.world;
    let armadillo = spawn_armadillo(world, on_floor(4.5, 4.5));
    let brain = armadillo.living_base().brain();
    let mut glances = 0;

    for _ in 0..GLANCE_WATCH_TICKS {
        brain.erase_memory(&memory::LOOK_TARGET);
        brain.erase_memory(&memory::GAZE_COOLDOWN_TICKS);
        let y_rot = armadillo.rotation().0;
        let position = armadillo.position();
        let eyes = DVec3::new(position.x, armadillo.get_eye_y(), position.z);
        tick(world, &[&armadillo]);
        let (Some(cooldown), Some(look)) = (
            brain.get_memory(&memory::GAZE_COOLDOWN_TICKS),
            brain.get_memory(&memory::LOOK_TARGET),
        ) else {
            continue;
        };
        // The cooldown counts down once in the tick that set it.
        assert!(
            (LOOK_AROUND_INTERVAL.min_inclusive - 1..LOOK_AROUND_INTERVAL.max_inclusive)
                .contains(&cooldown),
            "cooldown {cooldown}"
        );
        let yaw = glance_yaw(eyes, look.current_position(), y_rot);
        assert!(
            yaw.abs() <= LOOK_AROUND_MAX_YAW + YAW_TOLERANCE,
            "yaw {yaw}"
        );
        glances += 1;
    }
    assert!(glances >= GLANCES, "only {glances} glances");
}

#[test]
fn a_rolled_up_armadillo_does_not_walk() {
    let fixture = field("armadillo_rolled_still");
    let world = &fixture.world;
    let start = on_floor(4.5, 4.5);
    let armadillo = spawn_armadillo(world, start);
    let brain = armadillo.living_base().brain();
    brain.set_memory_with_expiry(
        &memory::DANGER_DETECTED_RECENTLY,
        true,
        LASTING_DANGER_TICKS,
    );
    armadillo.switch_to_state(ArmadilloState::Scared);
    let target = on_floor(10.5, 4.5);
    brain.set_memory(
        &memory::WALK_TARGET,
        WalkTarget::to_position(target, 1.0, 0),
    );

    for _ in 0..WATCH_TICKS {
        tick(world, &[&armadillo]);
    }

    assert_eq!(armadillo.state(), ArmadilloState::Scared);
    assert!(!brain.has_memory_value(&memory::PATH));
    assert!(
        armadillo.position().distance(start) < 0.5,
        "moved to {}",
        armadillo.position()
    );
}

fn walks_to(armadillo: &ArmadilloEntity, player: &Player) -> bool {
    armadillo
        .living_base()
        .brain()
        .get_memory(&memory::WALK_TARGET)
        .is_some_and(|target| {
            target.target().current_block_position() == player.block_position()
                && (target.speed_modifier() - TEMPTED_SPEED).abs() < f32::EPSILON
        })
}

#[test]
fn spider_eyes_tempt_armadillos() {
    let fixture = field("armadillo_tempted");
    let world = &fixture.world;
    let start = on_floor(4.5, 4.5);
    let armadillo = spawn_armadillo(world, start);
    let player = spawn_player(world, "Tempter", on_floor(4.5, 10.5));

    hold(&player, ItemStack::new(&vanilla_items::WHEAT));
    assert!(
        !tick_until(world, &[&armadillo], TEMPT_TICKS, || armadillo
            .living_base()
            .brain()
            .has_memory_value(&memory::TEMPTING_PLAYER)),
        "wheat does not tempt"
    );

    armadillo.snap_to(start, 0.0, 0.0);
    hold(&player, ItemStack::new(&vanilla_items::SPIDER_EYE));
    assert!(
        tick_until(world, &[&armadillo], TEMPT_TICKS, || walks_to(
            &armadillo, &player
        )),
        "the armadillo follows the spider eye"
    );
}

#[test]
fn armadillos_in_love_breed_a_baby() {
    let fixture = field("armadillo_breeding");
    let world = &fixture.world;
    let player = spawn_player(world, "Breeder", on_floor(12.5, 12.5));
    hold(
        &player,
        ItemStack::with_count(&vanilla_items::SPIDER_EYE, STACK_SIZE),
    );
    let first = spawn_armadillo(world, on_floor(3.5, 4.5));
    let second = spawn_armadillo(world, on_floor(6.5, 4.5));
    for armadillo in [&first, &second] {
        assert_eq!(
            armadillo.mob_interact(&player, InteractionHand::MainHand),
            InteractionResult::SuccessServer
        );
    }

    let babies = || {
        world
            .get_entities_in_aabb_matching(
                &WorldAabb::new(-16.0, 60.0, -16.0, 32.0, 70.0, 32.0),
                |entity| {
                    entity.entity_type() == &vanilla_entities::ARMADILLO
                        && entity.as_living_entity().is_some_and(LivingEntity::is_baby)
                },
            )
            .len()
    };
    assert!(
        tick_until(world, &[&first, &second], BREEDING_TICKS, || babies() == 1),
        "the pair breeds"
    );
    for armadillo in [&first, &second] {
        assert!(!armadillo.is_in_love());
        assert!(AgeableMob::get_age(armadillo.as_ref()) > 0);
    }
}
