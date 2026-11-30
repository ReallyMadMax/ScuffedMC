use std::io::Cursor;
use std::sync::Arc;

use glam::DVec3;
use simdnbt::borrow::read_compound;
use simdnbt::owned::NbtCompound;
use steel_registry::{vanilla_damage_types, vanilla_entities};
use steel_utils::{ChunkPos, Downcast as _, WorldAabb};

use super::GhastEntity;
use super::goals::GhastShootFireballGoal;
use crate::bootstrap::init_globals;
use crate::entity::damage::DamageSource;
use crate::entity::entities::{LargeFireballEntity, PigEntity};
use crate::entity::{Entity, LivingEntity, Projectile as _, SharedEntity, next_entity_id};
use crate::player::{Player, ResetReason};
use crate::test_support::{
    TestPlayerBuilder, TestWorld, fresh_test_world, insert_ready_full_chunk,
};
use crate::world::World;

const GHAST_POS: DVec3 = DVec3::new(4.5, 70.0, 8.5);
const TARGET_POS: DVec3 = DVec3::new(14.5, 70.0, 8.5);

fn world(key: &'static str) -> TestWorld {
    init_globals();
    let fixture = fresh_test_world(key);
    insert_ready_full_chunk(&fixture.world, ChunkPos::new(0, 0));
    fixture
}

fn ghast(world: &Arc<World>) -> Arc<GhastEntity> {
    let ghast = Arc::new(GhastEntity::new(
        &vanilla_entities::GHAST,
        next_entity_id(),
        GHAST_POS,
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<GhastEntity>::clone(&ghast))
        .expect("ghast should attach to the loaded chunk");
    ghast
}

fn pig(world: &Arc<World>) -> SharedEntity {
    let pig: SharedEntity = Arc::new(PigEntity::new(
        &vanilla_entities::PIG,
        next_entity_id(),
        TARGET_POS,
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::clone(&pig))
        .expect("pig should attach to the loaded chunk");
    pig
}

fn fireballs(world: &World) -> Vec<SharedEntity> {
    let area = WorldAabb::new(0.0, 60.0, 0.0, 16.0, 80.0, 16.0);
    world.get_entities_of_class_matching(&area, |entity| {
        entity.downcast_ref::<LargeFireballEntity>().is_some()
    })
}

#[test]
fn a_ghast_shoots_its_fireball_at_the_target() {
    let fixture = world("ghast_shoot");
    let world = &fixture.world;
    let ghast = ghast(world);
    let owner: SharedEntity = Arc::<GhastEntity>::clone(&ghast);
    let target = pig(world);

    GhastShootFireballGoal::shoot(&ghast, &owner, &target);

    let shot = fireballs(world);
    assert_eq!(shot.len(), 1);
    let fireball = shot[0]
        .downcast_ref::<LargeFireballEntity>()
        .expect("a large fireball");
    assert_eq!(
        fireball.get_owner().map(|owner| owner.id()),
        Some(ghast.id())
    );
    assert_eq!(fireball.explosion_power(), 1);
    assert!(fireball.velocity().x > 0.0, "it flies toward the target");
}

#[test]
fn a_fireball_a_player_sends_back_kills_the_ghast() {
    let fixture = world("ghast_reflected");
    let world = &fixture.world;
    let ghast = ghast(world);
    let player = TestPlayerBuilder::new(Arc::clone(world), "Batter", next_entity_id()).build();
    player.set_client_loaded(true);
    assert!(player.try_set_position(TARGET_POS).is_ok());
    assert!(world.add_player(Arc::clone(&player), ResetReason::InitialJoin));
    let fireball: SharedEntity = Arc::new(LargeFireballEntity::new(
        &vanilla_entities::FIREBALL,
        next_entity_id(),
        GHAST_POS,
        Arc::downgrade(world),
    ));
    let source = DamageSource::environment(&vanilla_damage_types::FIREBALL)
        .with_direct_entity(fireball)
        .with_causing_entity(Arc::<Player>::clone(&player));

    assert!(ghast.hurt_server(world, &source, 6.0));
    assert!(ghast.is_dead_or_dying());
}

#[test]
fn a_fireball_hit_deals_six_and_its_power_is_saved() {
    let fixture = world("ghast_fireball_hit");
    let world = &fixture.world;
    let target = pig(world);
    let fireball = Arc::new(LargeFireballEntity::new(
        &vanilla_entities::FIREBALL,
        next_entity_id(),
        GHAST_POS,
        Arc::downgrade(world),
    ));
    let health = target.as_living_entity().expect("living").get_health();

    Arc::clone(&fireball).on_hit_entity(&target, TARGET_POS);

    let after = target.as_living_entity().expect("living").get_health();
    assert!((health - after - 6.0).abs() < f32::EPSILON);

    fireball.set_explosion_power(3);
    let mut saved = NbtCompound::new();
    fireball.save_additional(&mut saved);
    let mut bytes = Vec::new();
    saved.write(&mut bytes);
    let borrowed = read_compound(&mut Cursor::new(&bytes)).expect("saved nbt parses");
    let loaded = LargeFireballEntity::new(
        &vanilla_entities::FIREBALL,
        next_entity_id(),
        GHAST_POS,
        Arc::downgrade(world),
    );
    loaded.load_additional((&borrowed).into());
    assert_eq!(loaded.explosion_power(), 3);
}
