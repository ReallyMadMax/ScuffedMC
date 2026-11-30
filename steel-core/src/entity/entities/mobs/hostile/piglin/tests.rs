use std::io::Cursor;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use glam::DVec3;
use simdnbt::borrow::read_compound;
use simdnbt::owned::NbtCompound;
use steel_registry::item_stack::ItemStack;
use steel_registry::{
    vanilla_blocks, vanilla_damage_types, vanilla_entities, vanilla_items, vanilla_mob_effects,
};
use steel_utils::types::{InteractionHand, UpdateFlags};
use steel_utils::{BlockPos, ChunkPos, Downcast as _, WorldAabb};

use super::ai::PiglinAi;
use super::{PiglinBruteEntity, PiglinEntity};
use crate::behavior::InteractionResult;
use crate::bootstrap::init_globals;
use crate::entity::ai::brain::memory;
use crate::entity::damage::DamageSource;
use crate::entity::entities::{HoglinEntity, ItemEntity, ZombifiedPiglinEntity};
use crate::entity::piglin::CONVERSION_TIME;
use crate::entity::{
    AbstractPiglin, Entity, EntitySpawnReason, LivingEntity, Mob, SharedEntity, next_entity_id,
    start_riding_entities,
};
use crate::inventory::equipment::EquipmentSlot;
use crate::player::{Player, ResetReason};
use crate::test_support::{
    TestPlayerBuilder, TestWorld, advance_test_game_time_to, fresh_test_world,
    insert_ready_full_chunk,
};
use crate::world::World;

const PIGLIN_POS: DVec3 = DVec3::new(8.5, 64.0, 8.5);
const PLAYER_POS: DVec3 = DVec3::new(10.5, 64.0, 8.5);
const FLOOR_Y: i32 = 63;
/// Enough ticks for the sensors to scan and the idle activity to pick a target.
const BRAIN_SMOKE_TICKS: i64 = 60;

fn world(key: &'static str) -> TestWorld {
    init_globals();
    let fixture = fresh_test_world(key);
    let world = &fixture.world;
    insert_ready_full_chunk(world, ChunkPos::new(0, 0));
    for x in 0..16 {
        for z in 0..16 {
            assert!(world.set_block(
                BlockPos::new(x, FLOOR_Y, z),
                vanilla_blocks::STONE.default_state(),
                UpdateFlags::UPDATE_ALL,
            ));
        }
    }
    fixture
}

fn piglin(world: &Arc<World>) -> Arc<PiglinEntity> {
    let piglin = Arc::new(PiglinEntity::new(
        &vanilla_entities::PIGLIN,
        next_entity_id(),
        PIGLIN_POS,
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<PiglinEntity>::clone(&piglin))
        .expect("piglin should attach to the loaded chunk");
    piglin
}

fn player(world: &Arc<World>) -> Arc<Player> {
    let player = TestPlayerBuilder::new(Arc::clone(world), "Trader", next_entity_id()).build();
    player.set_client_loaded(true);
    assert!(player.try_set_position(PLAYER_POS).is_ok());
    assert!(world.add_player(Arc::clone(&player), ResetReason::InitialJoin));
    player
}

fn entities_of<T: Entity + steel_utils::DowncastType + 'static>(
    world: &World,
) -> Vec<SharedEntity> {
    let area = WorldAabb::new(-8.0, 56.0, -8.0, 24.0, 80.0, 24.0);
    world.get_entities_of_class_matching(&area, |entity| entity.downcast_ref::<T>().is_some())
}

#[test]
fn an_adult_takes_offered_gold_and_barters_it_away() {
    let fixture = world("piglin_barter");
    let world = &fixture.world;
    let piglin = piglin(world);
    let player = player(world);
    player.inventory.lock().set_item_in_hand(
        InteractionHand::MainHand,
        ItemStack::with_count(&vanilla_items::GOLD_INGOT, 3),
    );

    let result = piglin.mob_interact(&player, InteractionHand::MainHand);

    assert_eq!(result, InteractionResult::Success);
    assert!(
        piglin
            .equipment_in_slot(EquipmentSlot::OffHand)
            .is(&vanilla_items::GOLD_INGOT)
    );
    assert!(
        piglin
            .living_base()
            .brain()
            .has_memory_value(&memory::ADMIRING_ITEM)
    );
    assert_eq!(
        player
            .inventory
            .lock()
            .get_item_in_hand(InteractionHand::MainHand)
            .count(),
        2
    );

    PiglinAi::stop_holding_off_hand_item(world, &piglin, true);

    assert!(piglin.equipment_in_slot(EquipmentSlot::OffHand).is_empty());
    assert!(
        !entities_of::<ItemEntity>(world).is_empty(),
        "it throws its trade"
    );
}

#[test]
fn babies_never_take_gold() {
    let fixture = world("piglin_baby_gold");
    let world = &fixture.world;
    let piglin = piglin(world);
    piglin.set_baby(true);
    assert!(!PiglinAi::can_admire(
        &piglin,
        &ItemStack::new(&vanilla_items::GOLD_INGOT)
    ));
}

#[test]
fn a_hit_from_a_player_angers_it_and_stops_its_admiring() {
    let fixture = world("piglin_hurt");
    let world = &fixture.world;
    let piglin = piglin(world);
    let player = player(world);
    let attacker: SharedEntity = Arc::<Player>::clone(&player);
    let source = DamageSource::direct(&vanilla_damage_types::PLAYER_ATTACK, attacker);

    assert!(piglin.hurt_server(world, &source, 1.0));

    let brain = piglin.living_base().brain();
    assert_eq!(brain.get_memory(&memory::ANGRY_AT), Some(player.uuid()));
    assert!(brain.has_memory_value(&memory::ADMIRING_DISABLED));
}

#[test]
fn opening_a_container_angers_idle_piglins_nearby() {
    let fixture = world("piglin_chest_anger");
    let world = &fixture.world;
    let piglin = piglin(world);
    let player = player(world);
    assert!(PiglinAi::is_idle(piglin.as_ref()));

    PiglinAi::anger_nearby_piglins(world, &player, false);

    let brain = piglin.living_base().brain();
    assert_eq!(brain.get_memory(&memory::ANGRY_AT), Some(player.uuid()));
}

#[test]
fn golden_armor_keeps_a_player_safe() {
    let fixture = world("piglin_safe_armor");
    let world = &fixture.world;
    let player = player(world);
    assert!(!PiglinAi::is_wearing_safe_armor(player.as_ref()));
    player.living_base().equipment().lock().set(
        EquipmentSlot::Head,
        ItemStack::new(&vanilla_items::GOLDEN_HELMET),
    );
    assert!(PiglinAi::is_wearing_safe_armor(player.as_ref()));
}

#[test]
fn a_piglin_in_the_overworld_zombifies_and_drops_its_inventory() {
    let fixture = world("piglin_zombify");
    let world = &fixture.world;
    let piglin = piglin(world);
    let entity: SharedEntity = Arc::<PiglinEntity>::clone(&piglin);
    let _ = piglin.add_to_inventory(&ItemStack::new(&vanilla_items::GOLD_NUGGET));
    assert!(piglin.is_converting());
    piglin
        .time_in_overworld()
        .store(CONVERSION_TIME, Ordering::Relaxed);

    piglin.custom_server_ai_step(&entity);

    assert!(piglin.removal_reason().is_some());
    let zombified = entities_of::<ZombifiedPiglinEntity>(world);
    let [zombified] = zombified.as_slice() else {
        panic!("one zombified piglin, found {}", zombified.len());
    };
    let living = zombified.as_living_entity().expect("living");
    assert!(living.has_mob_effect(vanilla_mob_effects::NAUSEA));
    assert!(
        !entities_of::<ItemEntity>(world).is_empty(),
        "the nugget is dropped"
    );
}

#[test]
fn piglin_state_survives_saving() {
    let fixture = world("piglin_save");
    let world = &fixture.world;
    let piglin = piglin(world);
    piglin.set_baby(true);
    piglin.set_immune_to_zombification(true);
    let _ = piglin.add_to_inventory(&ItemStack::new(&vanilla_items::GOLD_NUGGET));

    let mut saved = NbtCompound::new();
    piglin.save_additional(&mut saved);
    let mut bytes = Vec::new();
    saved.write(&mut bytes);
    let borrowed = read_compound(&mut Cursor::new(&bytes)).expect("saved nbt parses");
    let loaded = self::piglin(world);
    loaded.load_additional((&borrowed).into());

    assert!(loaded.is_baby());
    assert!(loaded.is_immune_to_zombification());
    let items = loaded.inventory.lock().remove_all_items();
    assert!(
        items
            .iter()
            .any(|item| item.is(&vanilla_items::GOLD_NUGGET))
    );
}

#[test]
fn a_baby_piglin_climbs_to_the_top_of_a_hoglin_stack() {
    let fixture = world("piglin_baby_ride");
    let world = &fixture.world;
    let hoglin: SharedEntity = Arc::new(HoglinEntity::new(
        &vanilla_entities::HOGLIN,
        next_entity_id(),
        PIGLIN_POS,
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::clone(&hoglin))
        .expect("hoglin attaches");
    let rider = piglin(world);
    rider.set_baby(true);
    let rider_entity: SharedEntity = Arc::<PiglinEntity>::clone(&rider);
    assert!(start_riding_entities(&rider_entity, &hoglin));
    let baby = piglin(world);
    baby.set_baby(true);

    let target = baby.ride_target_for(&hoglin);

    assert_eq!(target.id(), rider.id());
}

#[test]
fn a_brute_guards_its_spawn_with_a_golden_axe() {
    let fixture = world("piglin_brute_spawn");
    let world = &fixture.world;
    let brute = Arc::new(PiglinBruteEntity::new(
        &vanilla_entities::PIGLIN_BRUTE,
        next_entity_id(),
        PIGLIN_POS,
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<PiglinBruteEntity>::clone(&brute))
        .expect("brute attaches");
    let difficulty = world.get_current_difficulty_at(brute.block_position());

    let _ = brute.finalize_spawn(world, difficulty, EntitySpawnReason::Natural, None);

    assert!(
        brute
            .equipment_in_slot(EquipmentSlot::MainHand)
            .is(&vanilla_items::GOLDEN_AXE)
    );
    assert!(brute.living_base().brain().has_memory_value(&memory::HOME));
    assert!(!brute.can_hunt());
    assert!(!brute.wants_to_pick_up(&ItemStack::new(&vanilla_items::GOLD_INGOT)));
}

#[test]
fn a_ticking_piglin_turns_on_a_player_without_gold() {
    let fixture = world("piglin_brain_smoke");
    let world = &fixture.world;
    let piglin = piglin(world);
    let player = player(world);

    for tick in 1..=BRAIN_SMOKE_TICKS {
        advance_test_game_time_to(world, tick);
        Arc::<PiglinEntity>::clone(&piglin).tick();
        if piglin.target().is_some() {
            break;
        }
    }

    assert_eq!(piglin.target().map(|target| target.id()), Some(player.id()));
}

#[test]
fn a_ticking_brute_turns_on_a_player_even_in_gold() {
    let fixture = world("piglin_brute_brain_smoke");
    let world = &fixture.world;
    let brute = Arc::new(PiglinBruteEntity::new(
        &vanilla_entities::PIGLIN_BRUTE,
        next_entity_id(),
        PIGLIN_POS,
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<PiglinBruteEntity>::clone(&brute))
        .expect("brute attaches");
    let player = player(world);
    player.living_base().equipment().lock().set(
        EquipmentSlot::Head,
        ItemStack::new(&vanilla_items::GOLDEN_HELMET),
    );

    for tick in 1..=BRAIN_SMOKE_TICKS {
        advance_test_game_time_to(world, tick);
        Arc::<PiglinBruteEntity>::clone(&brute).tick();
        if brute.target().is_some() {
            break;
        }
    }

    assert_eq!(brute.target().map(|target| target.id()), Some(player.id()));
}
