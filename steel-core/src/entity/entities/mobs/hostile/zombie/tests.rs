use std::io::Cursor;
use std::sync::Arc;

use glam::DVec3;
use simdnbt::borrow::read_compound;
use simdnbt::owned::NbtCompound;
use steel_registry::{init_vanilla_registry, vanilla_attributes, vanilla_blocks, vanilla_entities};
use steel_utils::types::UpdateFlags;
use steel_utils::{BlockPos, ChunkPos};

use super::{DrownedEntity, HuskEntity, ZombieEntity, ZombifiedPiglinEntity};
use crate::behavior::init_behaviors;
use crate::entity::RangedAttackMob;
use crate::entity::conversion_tracker::ConversionSubject as _;
use crate::entity::entities::{CowEntity, LightningBoltEntity, PigEntity};
use crate::entity::zombie::{BABY_HEIGHT, IN_WATER_TIME};
use crate::entity::{
    Entity, EntityPose, EntitySpawnReason, LivingEntity, Mob, NeutralMob as _, SharedEntity,
    Zombie, init_entities, next_entity_id,
};
use crate::inventory::equipment::EquipmentSlot;
use crate::test_support::{TestWorld, fresh_test_world, insert_ready_full_chunk, legacy_random};
use crate::world::World;
use steel_registry::item_stack::ItemStack;
use steel_registry::{vanilla_items, vanilla_mob_effects};
use steel_utils::Downcast as _;
use steel_utils::types::Difficulty;

const ZOMBIE_POS: DVec3 = DVec3::new(8.5, 64.0, 8.5);

fn world(key: &'static str) -> TestWorld {
    init_vanilla_registry();
    init_behaviors();
    init_entities();
    let fixture = fresh_test_world(key);
    insert_ready_full_chunk(&fixture.world, ChunkPos::new(0, 0));
    fixture
}

fn zombie(world: &Arc<World>) -> Arc<ZombieEntity> {
    let zombie = Arc::new(ZombieEntity::new(
        &vanilla_entities::ZOMBIE,
        next_entity_id(),
        ZOMBIE_POS,
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<ZombieEntity>::clone(&zombie))
        .expect("the zombie attaches to the loaded chunk");
    zombie
}

#[test]
fn door_breaking_adds_and_removes_the_break_door_goal() {
    let fixture = world("zombie_break_door_goal");
    let zombie = zombie(&fixture.world);
    let goal_count = || {
        zombie
            .mob_base()
            .goal_selector()
            .lock()
            .available_goal_count()
    };
    let base_goals = goal_count();

    zombie.set_can_break_doors(true);
    assert!(zombie.can_break_doors());
    assert_eq!(goal_count(), base_goals + 1);
    assert!(zombie.mob_base().navigation().lock().can_open_doors());

    zombie.set_can_break_doors(true);
    assert_eq!(goal_count(), base_goals + 1, "enabling twice adds one goal");

    zombie.set_can_break_doors(false);
    assert!(!zombie.can_break_doors());
    assert_eq!(goal_count(), base_goals);
    assert!(!zombie.mob_base().navigation().lock().can_open_doors());
}

#[test]
fn baby_zombies_are_small_and_fast() {
    let fixture = world("zombie_baby");
    let zombie = zombie(&fixture.world);
    let adult_speed = zombie
        .attributes()
        .lock()
        .get_value(vanilla_attributes::MOVEMENT_SPEED)
        .expect("zombies move");

    zombie.set_baby(true);

    assert!(LivingEntity::is_baby(zombie.as_ref()));
    let height = zombie.dimensions_for_pose(EntityPose::Standing).height;
    assert!((height - BABY_HEIGHT).abs() < f32::EPSILON);
    let baby_speed = zombie
        .attributes()
        .lock()
        .get_value(vanilla_attributes::MOVEMENT_SPEED)
        .expect("zombies move");
    assert!((baby_speed - adult_speed * 1.5).abs() < 1.0e-9);

    zombie.set_baby(false);
    let speed = zombie
        .attributes()
        .lock()
        .get_value(vanilla_attributes::MOVEMENT_SPEED)
        .expect("zombies move");
    assert!((speed - adult_speed).abs() < 1.0e-9);
}

#[test]
fn zombie_save_data_round_trips_baby_and_door_breaking() {
    let fixture = world("zombie_save");
    let saved = zombie(&fixture.world);
    saved.set_baby(true);
    saved.set_can_break_doors(true);
    let mut nbt = NbtCompound::new();
    saved.save_additional(&mut nbt);

    let loaded = zombie(&fixture.world);
    let mut bytes = Vec::new();
    nbt.write(&mut bytes);
    let borrowed = read_compound(&mut Cursor::new(&bytes)).expect("saved NBT reborrows");
    loaded.load_additional((&borrowed).into());

    assert!(LivingEntity::is_baby(loaded.as_ref()));
    assert!(loaded.can_break_doors());
}

#[test]
fn eyes_under_water_start_the_drowned_conversion_and_leaving_cancels_it() {
    let fixture = world("zombie_drowning");
    let world = &fixture.world;
    let zombie = zombie(world);
    let eye = BlockPos::containing(ZOMBIE_POS.x, zombie.get_eye_y(), ZOMBIE_POS.z);
    for pos in [eye.below(), eye] {
        assert!(world.set_block(
            pos,
            vanilla_blocks::WATER.default_state(),
            UpdateFlags::UPDATE_CLIENTS
        ));
    }
    zombie.update_fluid_interaction();
    assert!(zombie.is_afflicted());

    zombie
        .zombie_base()
        .drowning_tracker()
        .set_affliction_time(IN_WATER_TIME - 2);
    zombie
        .zombie_base()
        .drowning_tracker()
        .tick(zombie.as_ref());
    assert!(!zombie.is_under_water_converting());
    zombie
        .zombie_base()
        .drowning_tracker()
        .tick(zombie.as_ref());
    assert!(zombie.is_under_water_converting());

    for pos in [eye.below(), eye] {
        assert!(world.set_block(
            pos,
            vanilla_blocks::AIR.default_state(),
            UpdateFlags::UPDATE_CLIENTS
        ));
    }
    zombie.update_fluid_interaction();
    zombie
        .zombie_base()
        .drowning_tracker()
        .tick(zombie.as_ref());
    assert!(!zombie.is_under_water_converting());
}

#[test]
fn leader_bonus_heals_to_the_raised_max_and_breaks_doors_unless_converted() {
    let fixture = world("zombie_leader");
    let leader = |reason: EntitySpawnReason| {
        let zombie = zombie(&fixture.world);
        // A 5% leader roll at full difficulty; this many tries miss with odds below 1e-20.
        for _ in 0..1000 {
            zombie.handle_attributes(1.0, reason);
            if zombie.can_break_doors() {
                return zombie;
            }
        }
        panic!("no leader roll in 1000 tries");
    };

    let natural = leader(EntitySpawnReason::Natural);
    assert!(natural.get_max_health() > 20.0);
    assert!((natural.get_health() - natural.get_max_health()).abs() < f32::EPSILON);

    let converted = leader(EntitySpawnReason::Conversion);
    assert!(converted.get_max_health() > 20.0);
    assert!((converted.get_health() - 20.0).abs() < f32::EPSILON);
}

fn husk(world: &Arc<World>) -> Arc<HuskEntity> {
    let husk = Arc::new(HuskEntity::new(
        &vanilla_entities::HUSK,
        next_entity_id(),
        ZOMBIE_POS,
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<HuskEntity>::clone(&husk))
        .expect("the husk attaches to the loaded chunk");
    husk
}

/// Floods the two blocks at the mob's eyes and below.
fn flood_eyes(world: &Arc<World>, mob: &dyn Entity) {
    let eye = BlockPos::containing(ZOMBIE_POS.x, mob.get_eye_y(), ZOMBIE_POS.z);
    for pos in [eye.below(), eye] {
        assert!(world.set_block(
            pos,
            vanilla_blocks::WATER.default_state(),
            UpdateFlags::UPDATE_CLIENTS
        ));
    }
    mob.update_fluid_interaction();
}

#[test]
fn drowned_husks_turn_into_zombies_keeping_their_gear() {
    let fixture = world("husk_drowning");
    let world = &fixture.world;
    let husk = husk(world);
    husk.living_base().equipment().lock().set(
        EquipmentSlot::Head,
        ItemStack::new(&vanilla_items::IRON_HELMET),
    );
    flood_eyes(world, husk.as_ref());

    let tracker = husk.zombie_base().drowning_tracker();
    tracker.start_conversion(husk.as_ref(), 0);
    tracker.tick(husk.as_ref());

    assert!(husk.is_removed());
    let area = husk.bounding_box().inflate(1.0);
    let zombies = world.get_entities_in_aabb_matching(&area, |entity| {
        entity.downcast_ref::<ZombieEntity>().is_some()
    });
    let [zombie] = zombies.as_slice() else {
        panic!("one zombie replaces the husk, found {}", zombies.len());
    };
    let zombie = zombie
        .downcast_ref::<ZombieEntity>()
        .expect("checked above");
    assert!(
        zombie
            .equipment_in_slot(EquipmentSlot::Head)
            .is(&vanilla_items::IRON_HELMET)
    );
}

#[test]
fn empty_handed_husk_hits_make_the_target_hungry() {
    let fixture = world("husk_hunger");
    let world = &fixture.world;
    world.set_difficulty(Difficulty::Hard);
    let husk = husk(world);
    let husk_entity: SharedEntity = Arc::<HuskEntity>::clone(&husk);
    let spawn_cow = || -> SharedEntity {
        let cow = Arc::new(CowEntity::new(
            &vanilla_entities::COW,
            next_entity_id(),
            ZOMBIE_POS + DVec3::new(1.0, 0.0, 0.0),
            Arc::downgrade(world),
        ));
        world
            .try_add_entity(Arc::<CowEntity>::clone(&cow))
            .expect("the cow attaches to the loaded chunk");
        cow
    };

    let bare_target = spawn_cow();
    assert!(husk.do_hurt_target(&husk_entity, world, &bare_target));
    let hungry = |target: &SharedEntity| {
        target
            .as_living_entity()
            .is_some_and(|living| living.has_mob_effect(vanilla_mob_effects::HUNGER))
    };
    assert!(hungry(&bare_target));

    husk.living_base().equipment().lock().set(
        EquipmentSlot::MainHand,
        ItemStack::new(&vanilla_items::IRON_SWORD),
    );
    let armed_target = spawn_cow();
    assert!(husk.do_hurt_target(&husk_entity, world, &armed_target));
    assert!(!hungry(&armed_target));
}

fn drowned(world: &Arc<World>, position: DVec3) -> Arc<DrownedEntity> {
    let drowned = Arc::new(DrownedEntity::new(
        &vanilla_entities::DROWNED,
        next_entity_id(),
        position,
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<DrownedEntity>::clone(&drowned))
        .expect("the drowned attaches to the loaded chunk");
    drowned
}

#[test]
fn zombies_drowning_long_enough_turn_into_drowned() {
    let fixture = world("zombie_to_drowned");
    let world = &fixture.world;
    let zombie = zombie(world);
    zombie.living_base().equipment().lock().set(
        EquipmentSlot::Head,
        ItemStack::new(&vanilla_items::IRON_HELMET),
    );
    flood_eyes(world, zombie.as_ref());

    let tracker = zombie.zombie_base().drowning_tracker();
    tracker.start_conversion(zombie.as_ref(), 0);
    tracker.tick(zombie.as_ref());

    assert!(zombie.is_removed());
    let area = zombie.bounding_box().inflate(1.0);
    let converted = world.get_entities_in_aabb_matching(&area, |entity| {
        entity.downcast_ref::<DrownedEntity>().is_some()
    });
    let [drowned] = converted.as_slice() else {
        panic!("one drowned replaces the zombie, found {}", converted.len());
    };
    let drowned = drowned
        .downcast_ref::<DrownedEntity>()
        .expect("checked above");
    assert!(
        drowned
            .equipment_in_slot(EquipmentSlot::Head)
            .is(&vanilla_items::IRON_HELMET)
    );
    assert!(!drowned.converts_in_water());
}

#[test]
fn drowned_spawn_rules_need_water_below_outside_spawners() {
    let fixture = world("drowned_spawn_rule");
    let world = &fixture.world;
    world.set_difficulty(Difficulty::Normal);
    let pos = BlockPos::containing(ZOMBIE_POS.x, ZOMBIE_POS.y, ZOMBIE_POS.z);
    let mut random = legacy_random(0);

    assert!(!DrownedEntity::check_drowned_spawn_rules(
        &vanilla_entities::DROWNED,
        world,
        EntitySpawnReason::Natural,
        pos,
        &mut random,
    ));
    // Trial spawners skip both the water and the light checks.
    assert!(DrownedEntity::check_drowned_spawn_rules(
        &vanilla_entities::DROWNED,
        world,
        EntitySpawnReason::TrialSpawner,
        pos,
        &mut random,
    ));
}

#[test]
fn trident_drowned_throw_their_trident_at_the_target() {
    let fixture = world("drowned_trident_throw");
    let world = &fixture.world;
    let drowned = drowned(world, ZOMBIE_POS);
    drowned.living_base().equipment().lock().set(
        EquipmentSlot::MainHand,
        ItemStack::new(&vanilla_items::TRIDENT),
    );
    let drowned_entity: SharedEntity = Arc::<DrownedEntity>::clone(&drowned);
    let target: SharedEntity = zombie(world);

    RangedAttackMob::perform_ranged_attack(drowned.as_ref(), &drowned_entity, &target, 1.0);

    let tridents = world
        .get_entities_in_aabb_matching(&drowned.bounding_box().inflate(2.0), |entity| {
            entity.entity_type() == &vanilla_entities::TRIDENT
        });
    let [trident] = tridents.as_slice() else {
        panic!("one thrown trident, found {}", tridents.len());
    };
    assert_eq!(
        trident.projectile_owner().map(|owner| owner.id()),
        Some(drowned.id())
    );
    assert!(trident.velocity().length() > 1.0, "the trident flies");
    assert!(
        drowned
            .equipment_in_slot(EquipmentSlot::MainHand)
            .is(&vanilla_items::TRIDENT),
        "the drowned keeps its own trident"
    );
}

fn zombified_piglin(world: &Arc<World>, position: DVec3) -> Arc<ZombifiedPiglinEntity> {
    let piglin = Arc::new(ZombifiedPiglinEntity::new(
        &vanilla_entities::ZOMBIFIED_PIGLIN,
        next_entity_id(),
        position,
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<ZombifiedPiglinEntity>::clone(&piglin))
        .expect("the zombified piglin attaches to the loaded chunk");
    piglin
}

#[test]
fn zombified_piglins_carry_gold_and_never_call_reinforcements() {
    let fixture = world("zombified_piglin_spawn");
    let world = &fixture.world;
    let piglin = zombified_piglin(world, ZOMBIE_POS);
    let difficulty = world.get_current_difficulty_at(piglin.block_position());
    let _ = piglin.finalize_spawn(world, difficulty, EntitySpawnReason::Natural, None);

    let held = piglin.equipment_in_slot(EquipmentSlot::MainHand);
    assert!(held.is(&vanilla_items::GOLDEN_SWORD) || held.is(&vanilla_items::GOLDEN_SPEAR));
    let chance = piglin
        .attributes()
        .lock()
        .get_base_value(vanilla_attributes::SPAWN_REINFORCEMENTS);
    assert_eq!(chance, Some(0.0));
    assert!(!piglin.converts_in_water());
}

#[test]
fn hurting_a_zombified_piglin_rallies_the_others_nearby() {
    let fixture = world("zombified_piglin_rally");
    let world = &fixture.world;
    let hit = zombified_piglin(world, ZOMBIE_POS);
    let other = zombified_piglin(world, ZOMBIE_POS + DVec3::new(4.0, 0.0, 0.0));
    let attacker: SharedEntity = Arc::new(CowEntity::new(
        &vanilla_entities::COW,
        next_entity_id(),
        ZOMBIE_POS + DVec3::new(-2.0, 0.0, 0.0),
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::clone(&attacker))
        .expect("the cow attaches to the loaded chunk");

    assert!(hit.set_target(Some(&attacker)));
    hit.alert_others_for_test(world, &attacker);

    assert_eq!(
        other.target().map(|target| target.id()),
        Some(attacker.id())
    );
}

#[test]
fn persistent_anger_survives_saving() {
    let fixture = world("zombified_piglin_save");
    let world = &fixture.world;
    let piglin = zombified_piglin(world, ZOMBIE_POS);
    piglin.start_persistent_anger_timer();
    assert!(piglin.is_angry());

    let mut saved = NbtCompound::new();
    piglin.save_additional(&mut saved);
    let mut bytes = Vec::new();
    saved.write(&mut bytes);
    let borrowed = read_compound(&mut Cursor::new(&bytes)).expect("saved nbt parses");
    let loaded = zombified_piglin(world, ZOMBIE_POS);
    loaded.load_additional((&borrowed).into());
    assert!(loaded.is_angry());
}

#[test]
fn lightning_turns_a_pig_into_an_armed_zombified_piglin() {
    let fixture = world("pig_lightning");
    let world = &fixture.world;
    world.set_difficulty(Difficulty::Normal);
    let pig = Arc::new(PigEntity::new(
        &vanilla_entities::PIG,
        next_entity_id(),
        ZOMBIE_POS,
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<PigEntity>::clone(&pig))
        .expect("the pig attaches to the loaded chunk");
    let bolt = LightningBoltEntity::new(
        &vanilla_entities::LIGHTNING_BOLT,
        next_entity_id(),
        ZOMBIE_POS,
        Arc::downgrade(world),
    );

    pig.thunder_hit(world, &bolt);

    assert!(pig.removal_reason().is_some());
    let area = pig.bounding_box().inflate(2.0);
    let converted = world.get_entities_of_class_matching(&area, |entity| {
        entity.downcast_ref::<ZombifiedPiglinEntity>().is_some()
    });
    let [piglin] = converted.as_slice() else {
        panic!("one zombified piglin, found {}", converted.len());
    };
    let mob = piglin.as_mob().expect("a mob");
    assert!(mob.is_persistence_required());
    let held = mob.equipment_in_slot(EquipmentSlot::MainHand);
    assert!(held.is(&vanilla_items::GOLDEN_SWORD) || held.is(&vanilla_items::GOLDEN_SPEAR));
}

/// Vanilla `Husk.finalizeSpawn` rolls a tenth; this many tries all but guarantee one.
const HUSK_JOCKEY_TRIES: usize = 300;

#[test]
fn some_natural_husks_ride_a_camel_husk_with_a_parched() {
    let fixture = world("husk_camel_jockey");
    let world = &fixture.world;
    let difficulty = world.get_current_difficulty_at(BlockPos::new(8, 64, 8));
    // Zombie gear can hold an iron spear too, so a jockey shows by its mount.
    let jockey = (0..HUSK_JOCKEY_TRIES)
        .map(|_| {
            let husk = Arc::new(HuskEntity::new(
                &vanilla_entities::HUSK,
                next_entity_id(),
                ZOMBIE_POS,
                Arc::downgrade(world),
            ));
            let _ = husk.finalize_spawn(world, difficulty, EntitySpawnReason::Natural, None);
            let entity: SharedEntity = Arc::<HuskEntity>::clone(&husk);
            world
                .try_add_fresh_entity_with_passengers(entity)
                .expect("the husk joins the world");
            husk
        })
        .find(|husk| husk.is_passenger())
        .expect("a tenth of natural husks ride a camel husk");
    assert!(
        jockey
            .equipment_in_slot(EquipmentSlot::MainHand)
            .is(&vanilla_items::IRON_SPEAR),
        "a camel husk rider takes an iron spear"
    );
    let camel_husk = jockey.vehicle().expect("the husk rides its camel husk");
    assert_eq!(camel_husk.entity_type(), &vanilla_entities::CAMEL_HUSK);
    let riders: Vec<_> = camel_husk
        .passengers()
        .iter()
        .map(|rider| rider.entity_type())
        .collect();
    assert_eq!(
        riders,
        [&vanilla_entities::HUSK, &vanilla_entities::PARCHED],
        "the husk drives and a parched rides behind"
    );
    assert!(world.get_entity_by_id(camel_husk.id()).is_some());
}

#[test]
fn spawned_husks_never_bring_a_camel_husk() {
    let fixture = world("husk_camel_jockey_spawn_egg");
    let world = &fixture.world;
    let difficulty = world.get_current_difficulty_at(BlockPos::new(8, 64, 8));
    for _ in 0..HUSK_JOCKEY_TRIES {
        let husk = HuskEntity::new(
            &vanilla_entities::HUSK,
            next_entity_id(),
            ZOMBIE_POS,
            Arc::downgrade(world),
        );
        let _ = husk.finalize_spawn(world, difficulty, EntitySpawnReason::SpawnItemUse, None);
        assert!(husk.base().take_spawn_vehicle().is_none());
    }
}

/// Vanilla `Drowned.finalizeSpawn`: a sixteenth of drowned spawn with a trident and half
/// of those ride; this many tries all but guarantee one.
const DROWNED_JOCKEY_TRIES: usize = 2000;

#[test]
fn some_natural_trident_drowned_ride_a_zombie_nautilus() {
    let fixture = world("drowned_zombie_nautilus_jockey");
    let world = &fixture.world;
    let difficulty = world.get_current_difficulty_at(BlockPos::new(8, 64, 8));
    let (drowned, mount) = (0..DROWNED_JOCKEY_TRIES)
        .find_map(|_| {
            let drowned = Arc::new(DrownedEntity::new(
                &vanilla_entities::DROWNED,
                next_entity_id(),
                ZOMBIE_POS,
                Arc::downgrade(world),
            ));
            let _ = drowned.finalize_spawn(world, difficulty, EntitySpawnReason::Natural, None);
            let (mount, force) = drowned.base().take_spawn_vehicle()?;
            drowned
                .base()
                .queue_spawn_vehicle(Arc::clone(&mount), force);
            Some((drowned, mount))
        })
        .expect("some natural trident drowned ride a zombie nautilus");
    assert!(
        drowned
            .equipment_in_slot(EquipmentSlot::MainHand)
            .is(&vanilla_items::TRIDENT),
        "only trident drowned ride"
    );
    assert_eq!(mount.entity_type(), &vanilla_entities::ZOMBIE_NAUTILUS);
    let rider: SharedEntity = Arc::<DrownedEntity>::clone(&drowned);

    world
        .try_add_fresh_entity_with_passengers(rider)
        .expect("the drowned joins the world with its mount");

    assert_eq!(
        drowned.vehicle().map(|vehicle| vehicle.id()),
        Some(mount.id())
    );
    assert!(world.get_entity_by_id(mount.id()).is_some());
}

#[test]
fn spawner_drowned_never_bring_a_zombie_nautilus() {
    let fixture = world("drowned_zombie_nautilus_spawner");
    let world = &fixture.world;
    let difficulty = world.get_current_difficulty_at(BlockPos::new(8, 64, 8));
    for _ in 0..DROWNED_JOCKEY_TRIES {
        let drowned = DrownedEntity::new(
            &vanilla_entities::DROWNED,
            next_entity_id(),
            ZOMBIE_POS,
            Arc::downgrade(world),
        );
        let _ = drowned.finalize_spawn(world, difficulty, EntitySpawnReason::Spawner, None);
        assert!(drowned.base().take_spawn_vehicle().is_none());
    }
}
