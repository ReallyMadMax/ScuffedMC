use std::io::Cursor;
use std::sync::Arc;

use glam::DVec3;
use simdnbt::borrow::read_compound;
use simdnbt::owned::NbtCompound;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::item_stack::ItemStack;
use steel_registry::{
    init_vanilla_registry, vanilla_attributes, vanilla_blocks, vanilla_damage_types,
    vanilla_entities, vanilla_items,
};
use steel_utils::types::{Difficulty, GameType, UpdateFlags};
use steel_utils::{BlockPos, ChunkPos};

use super::EndermanEntity;
use super::goals::{EndermanLeaveBlockGoal, EndermanLookForPlayerGoal, EndermanTakeBlockGoal};
use crate::behavior::init_behaviors;
use crate::entity::ai::goal::Goal;
use crate::entity::damage::DamageSource;
use crate::entity::entities::ArrowEntity;
use crate::entity::{Entity, LivingEntity, Mob, SharedEntity, init_entities, next_entity_id};
use crate::inventory::equipment::EquipmentSlot;
use crate::player::{Player, ResetReason};
use crate::test_support::{
    TestPlayerBuilder, TestWorld, fresh_test_world, insert_ready_full_chunk,
};
use crate::world::World;

const ENDERMAN_POS: DVec3 = DVec3::new(8.5, 64.0, 8.5);

fn world(key: &'static str) -> TestWorld {
    init_vanilla_registry();
    init_behaviors();
    init_entities();
    let fixture = fresh_test_world(key);
    for x in -3..=3 {
        for z in -3..=3 {
            insert_ready_full_chunk(&fixture.world, ChunkPos::new(x, z));
        }
    }
    fixture.world.set_difficulty(Difficulty::Normal);
    fixture
}

/// A stone floor under the whole loaded area, for teleports to land on.
fn floored_world(key: &'static str) -> TestWorld {
    let fixture = world(key);
    for x in -48..64 {
        for z in -48..64 {
            let _ = fixture.world.set_block(
                BlockPos::new(x, 63, z),
                vanilla_blocks::STONE.default_state(),
                UpdateFlags::UPDATE_CLIENTS,
            );
        }
    }
    fixture
}

fn enderman(world: &Arc<World>) -> Arc<EndermanEntity> {
    let enderman = Arc::new(EndermanEntity::new(
        &vanilla_entities::ENDERMAN,
        next_entity_id(),
        ENDERMAN_POS,
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<EndermanEntity>::clone(&enderman))
        .expect("the enderman attaches to the loaded chunk");
    enderman
}

fn player_looking_at(world: &Arc<World>, enderman: &EndermanEntity, offset: DVec3) -> Arc<Player> {
    let player = TestPlayerBuilder::new(Arc::clone(world), "Starer", next_entity_id()).build();
    player.set_client_loaded(true);
    let _ = player.set_game_mode(GameType::Survival);
    let position = enderman.position() + offset;
    assert!(player.try_set_position(position).is_ok());
    assert!(world.add_player(Arc::clone(&player), ResetReason::InitialJoin));
    let to_eyes = DVec3::new(
        enderman.position().x - position.x,
        enderman.get_eye_y() - player.get_eye_y(),
        enderman.position().z - position.z,
    );
    let horizontal = (to_eyes.x * to_eyes.x + to_eyes.z * to_eyes.z).sqrt();
    let yaw = (to_eyes.z.atan2(to_eyes.x).to_degrees() - 90.0) as f32;
    let pitch = (-to_eyes.y.atan2(horizontal).to_degrees()) as f32;
    player.set_rotation((yaw, pitch));
    player.set_y_head_rot(yaw);
    player
}

#[test]
fn projectiles_make_an_enderman_teleport_instead_of_hurting_it() {
    let fixture = floored_world("enderman_projectile");
    let world = &fixture.world;
    let enderman = enderman(world);
    let arrow: SharedEntity = Arc::new(ArrowEntity::new(
        &vanilla_entities::ARROW,
        next_entity_id(),
        ENDERMAN_POS + DVec3::new(2.0, 1.0, 0.0),
        Arc::downgrade(world),
    ));
    let source = DamageSource::direct(&vanilla_damage_types::ARROW, arrow);

    assert!(!enderman.hurt_server(world, &source, 5.0));

    assert!((enderman.get_health() - enderman.get_max_health()).abs() < f32::EPSILON);
    assert!(
        enderman.position().distance(ENDERMAN_POS) > 1.0,
        "it dodged by teleporting"
    );
}

#[test]
fn a_target_makes_an_enderman_creepy_and_fast() {
    let fixture = world("enderman_target");
    let world = &fixture.world;
    let enderman = enderman(world);
    let speed = || {
        enderman
            .attributes()
            .lock()
            .get_value(vanilla_attributes::MOVEMENT_SPEED)
            .expect("endermen move")
    };
    let calm_speed = speed();
    let player = player_looking_at(world, &enderman, DVec3::new(0.0, 0.0, 6.0));
    let player: SharedEntity = player;

    assert!(enderman.set_target(Some(&player)));
    assert!(enderman.is_creepy());
    assert!((speed() - calm_speed - 0.15).abs() < 1.0e-6);

    let _ = enderman.set_target(None);
    assert!(!enderman.is_creepy());
    assert!((speed() - calm_speed).abs() < 1.0e-9);
}

#[test]
fn staring_at_an_enderman_angers_it_unless_wearing_a_pumpkin() {
    let fixture = world("enderman_stare");
    let world = &fixture.world;
    let enderman = enderman(world);
    let player = player_looking_at(world, &enderman, DVec3::new(0.0, 0.0, 6.0));
    let mut goal = EndermanLookForPlayerGoal::new();

    player.with_equipment_slot_mut(EquipmentSlot::Head, &mut |helmet| {
        *helmet = ItemStack::new(&vanilla_items::CARVED_PUMPKIN);
    });
    assert!(
        !goal.can_use(enderman.as_ref()),
        "a pumpkin hides the stare"
    );

    player.with_equipment_slot_mut(EquipmentSlot::Head, &mut |helmet| {
        *helmet = ItemStack::empty();
    });
    assert!(goal.can_use(enderman.as_ref()));
    goal.start(enderman.as_ref());
    assert!(enderman.has_been_stared_at());
    let entity: SharedEntity = Arc::<EndermanEntity>::clone(&enderman);
    for _ in 0..5 {
        assert!(goal.can_continue_to_use(enderman.as_ref()));
        goal.tick(enderman.as_ref(), &entity);
    }

    assert_eq!(
        enderman.target().map(|target| target.id()),
        Some(player.id())
    );
}

#[test]
fn endermen_pick_up_holdable_blocks_and_put_them_down_again() {
    let fixture = world("enderman_blocks");
    let world = &fixture.world;
    let enderman = enderman(world);
    let entity: SharedEntity = Arc::<EndermanEntity>::clone(&enderman);
    // Stone underfoot and a ring of dirt around the enderman's feet.
    for x in 5..=11 {
        for z in 5..=11 {
            let dirt = if (x, z) == (8, 8) {
                vanilla_blocks::AIR.default_state()
            } else {
                vanilla_blocks::DIRT.default_state()
            };
            for (y, state) in [
                (63, vanilla_blocks::STONE.default_state()),
                (64, dirt),
                (65, vanilla_blocks::AIR.default_state()),
                (66, vanilla_blocks::AIR.default_state()),
            ] {
                let _ = world.set_block(BlockPos::new(x, y, z), state, UpdateFlags::UPDATE_CLIENTS);
            }
        }
    }

    let mut take = EndermanTakeBlockGoal::new();
    for _ in 0..200 {
        take.tick(enderman.as_ref(), &entity);
        if enderman.carried_block().is_some() {
            break;
        }
    }
    assert_eq!(
        enderman
            .carried_block()
            .map(|state| state.get_block().key.clone()),
        Some(vanilla_blocks::DIRT.key.clone())
    );
    assert!(
        enderman.requires_custom_persistence(),
        "carrying keeps it around"
    );

    let mut leave = EndermanLeaveBlockGoal::new();
    for _ in 0..400 {
        leave.tick(enderman.as_ref(), &entity);
        if enderman.carried_block().is_none() {
            break;
        }
    }
    assert!(enderman.carried_block().is_none(), "the block is set down");
}

#[test]
fn the_carried_block_survives_saving() {
    let fixture = world("enderman_save");
    let saved = enderman(&fixture.world);
    saved.set_carried_block(Some(vanilla_blocks::MELON.default_state()));
    let mut nbt = NbtCompound::new();
    saved.save_additional(&mut nbt);

    let loaded = enderman(&fixture.world);
    let mut bytes = Vec::new();
    nbt.write(&mut bytes);
    let borrowed = read_compound(&mut Cursor::new(&bytes)).expect("saved NBT reborrows");
    loaded.load_additional((&borrowed).into());

    assert_eq!(
        loaded.carried_block(),
        Some(vanilla_blocks::MELON.default_state())
    );
}

#[test]
fn endermen_never_teleport_onto_water() {
    let fixture = world("enderman_water");
    let world = &fixture.world;
    let enderman = enderman(world);
    assert!(enderman.is_sensitive_to_water());
    for (x, state) in [
        (2, vanilla_blocks::WATER.default_state()),
        (3, vanilla_blocks::STONE.default_state()),
    ] {
        assert!(world.set_block(BlockPos::new(x, 63, 2), state, UpdateFlags::UPDATE_CLIENTS));
    }

    assert!(!enderman.can_randomly_teleport_to(2.5, 64.0, 2.5));
    assert!(enderman.can_randomly_teleport_to(3.5, 64.0, 2.5));
}
