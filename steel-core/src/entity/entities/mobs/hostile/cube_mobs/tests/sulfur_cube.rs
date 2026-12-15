//! Sulfur cubes: their two sizes, swallowed blocks and archetypes, fuses, kicks and
//! buckets.

use std::io::Cursor;
use std::sync::Arc;

use glam::DVec3;
use simdnbt::borrow::read_compound;
use simdnbt::owned::NbtCompound;
use steel_registry::attribute::AttributeRef;
use steel_registry::item_stack::ItemStack;
use steel_registry::items::ItemRef;
use steel_registry::{
    vanilla_attributes, vanilla_blocks, vanilla_damage_types, vanilla_entities, vanilla_items,
};
use steel_utils::types::{InteractionHand, UpdateFlags};
use steel_utils::{BlockPos, Downcast as _};

use super::{cubes_of_type, field, on_floor, tick, tick_until};
use crate::entity::attack_range::piercing_can_hit_entity;
use crate::entity::bucketable::Bucketable as _;
use crate::entity::damage::DamageSource;
use crate::entity::entities::{ItemEntity, SulfurCubeEntity};
use crate::entity::{
    AbstractCubeMob as _, AgeableMob, AgeableMobGroupData, Entity, EntitySpawnReason,
    LivingEntity as _, Mob as _, SharedEntity, SpawnGroupData, next_entity_id,
};
use crate::inventory::equipment::EquipmentSlot;
use crate::player::{Player, ResetReason};
use crate::test_support::TestPlayerBuilder;
use crate::world::World;

/// Death takes 20 ticks before the corpse is removed; allow a little slack.
const DEATH_TICKS: usize = 40;
/// The explosive archetype's fuse.
const EXPLOSIVE_FUSE: i32 = 120;

fn new_sulfur_cube(world: &Arc<World>, position: DVec3) -> Arc<SulfurCubeEntity> {
    Arc::new(SulfurCubeEntity::new(
        &vanilla_entities::SULFUR_CUBE,
        next_entity_id(),
        position,
        Arc::downgrade(world),
    ))
}

/// Adds an adult sulfur cube at `position`.
fn spawn_sulfur_cube(world: &Arc<World>, position: DVec3) -> Arc<SulfurCubeEntity> {
    let cube = new_sulfur_cube(world, position);
    cube.set_size(2, true);
    world
        .try_add_entity(Arc::<SulfurCubeEntity>::clone(&cube))
        .expect("the sulfur cube attaches to the loaded chunk");
    cube
}

fn spawn_player(world: &Arc<World>, name: &str, position: DVec3) -> Arc<Player> {
    let player = TestPlayerBuilder::new(Arc::clone(world), name, next_entity_id()).build();
    player.set_client_loaded(true);
    assert!(player.try_set_position(position).is_ok());
    assert!(world.add_player(Arc::clone(&player), ResetReason::InitialJoin));
    player
}

fn hold(player: &Player, item: ItemRef, count: i32) {
    player.inventory.lock().set_item_in_hand(
        InteractionHand::MainHand,
        ItemStack::new(item).copy_with_count(count),
    );
}

fn held(player: &Player) -> ItemStack {
    player
        .inventory
        .lock()
        .get_item_in_hand(InteractionHand::MainHand)
        .clone()
}

fn interact(player: &Player, cube: &SulfurCubeEntity) {
    let _ = player.interact_on(cube, InteractionHand::MainHand, DVec3::ZERO);
}

/// Feeds `cube` one `item` and lets the next equipment check take its archetype in.
fn swallow(world: &Arc<World>, cube: &Arc<SulfurCubeEntity>, item: ItemRef) {
    let player = spawn_player(world, "Feeder", cube.position() + DVec3::new(0.0, 0.0, 2.0));
    hold(&player, item, 1);
    interact(&player, cube);
    assert!(cube.has_body_item(), "the cube swallowed the block");
    cube.detect_equipment_updates();
}

fn attribute(cube: &SulfurCubeEntity, attribute: AttributeRef) -> f64 {
    cube.attributes().lock().required_value(attribute)
}

#[test]
fn sulfur_cubes_spawn_at_size_two_or_as_size_one_babies() {
    let fixture = field("sulfur_cube_spawn_size");
    let world = &fixture.world;
    let difficulty = world.get_current_difficulty_at(BlockPos::new(0, 64, 0));

    let adult = new_sulfur_cube(world, on_floor(0.5, 0.5));
    let _ = adult.finalize_spawn(world, difficulty, EntitySpawnReason::Natural, None);
    assert!(!AgeableMob::is_baby(adult.as_ref()));
    assert_eq!(adult.size(), 2);
    assert_eq!(adult.get_max_health(), 8.0, "four health per size");

    let mut group = AgeableMobGroupData::new(true, 1.0);
    group.increase_group_size_by_one();
    let baby = new_sulfur_cube(world, on_floor(4.5, 0.5));
    let _ = baby.finalize_spawn(
        world,
        difficulty,
        EntitySpawnReason::Natural,
        Some(SpawnGroupData::AgeableMob(group)),
    );
    assert!(AgeableMob::is_baby(baby.as_ref()));
    assert_eq!(baby.size(), 1);
    assert_eq!(baby.get_max_health(), 4.0);
}

#[test]
fn a_growing_baby_sulfur_cube_doubles_in_size() {
    let fixture = field("sulfur_cube_growth");
    let cube = spawn_sulfur_cube(&fixture.world, on_floor(0.5, 0.5));
    cube.set_size(1, true);
    assert!(
        AgeableMob::is_baby(cube.as_ref()),
        "a size one sulfur cube is a baby"
    );

    cube.set_age(0);

    assert_eq!(cube.size(), 2);
    assert_eq!(cube.get_health(), 8.0);
}

#[test]
fn a_dying_sulfur_cube_splits_into_two_babies() {
    let fixture = field("sulfur_cube_split");
    let world = &fixture.world;
    let cube = spawn_sulfur_cube(world, on_floor(0.5, 0.5));

    cube.kill(world);
    assert!(tick_until(world, &cube, DEATH_TICKS, || cube.is_removed()));

    let children = cubes_of_type(world, &vanilla_entities::SULFUR_CUBE, cube.as_ref());
    assert_eq!(children.len(), 2);
    for child in &children {
        let child = child
            .as_cube_mob()
            .expect("a split sulfur cube is a cube mob");
        assert_eq!(child.size(), 1);
        assert!(AgeableMob::is_baby(child));
    }
}

#[test]
fn sulfur_cubes_never_hurt_what_they_touch() {
    let fixture = field("sulfur_cube_harmless");
    let world = &fixture.world;
    let cube = spawn_sulfur_cube(world, on_floor(0.5, 0.5));
    let player = spawn_player(world, "Toucher", on_floor(0.5, 0.5));
    let health = player.get_health();

    Arc::clone(&cube).player_touch(&player);

    assert_eq!(player.get_health(), health);
}

#[test]
fn a_fed_block_is_swallowed_and_lends_its_archetype() {
    let fixture = field("sulfur_cube_swallow");
    let world = &fixture.world;
    let cube = spawn_sulfur_cube(world, on_floor(0.5, 0.5));
    let base_bounciness = attribute(&cube, vanilla_attributes::BOUNCINESS);
    let player = spawn_player(world, "Feeder", on_floor(0.5, 2.5));
    hold(&player, &vanilla_items::OAK_PLANKS, 3);

    interact(&player, &cube);
    cube.detect_equipment_updates();

    assert!(
        cube.equipment_in_slot(EquipmentSlot::Body)
            .is(&vanilla_items::OAK_PLANKS)
    );
    assert_eq!(held(&player).count(), 2, "one plank is swallowed");
    assert!(
        (attribute(&cube, vanilla_attributes::BOUNCINESS) - base_bounciness - 0.9).abs() < 1e-6,
        "planks make it bouncy"
    );
    assert!(
        cube.mob_base()
            .goal_selector()
            .lock()
            .available_goal_priorities()
            .is_empty(),
        "a full cube sits still"
    );
    assert_eq!(cube.max_up_step(), 0.0);
    assert!(cube.requires_custom_persistence());
    assert!(cube.mob_can_be_leashed());
}

#[test]
fn shears_eject_the_swallowed_block() {
    let fixture = field("sulfur_cube_shear");
    let world = &fixture.world;
    let cube = spawn_sulfur_cube(world, on_floor(0.5, 0.5));
    swallow(world, &cube, &vanilla_items::OAK_PLANKS);
    let player = spawn_player(world, "Shearer", on_floor(0.5, 2.5));
    hold(&player, &vanilla_items::SHEARS, 1);

    interact(&player, &cube);
    cube.detect_equipment_updates();

    assert!(!cube.has_body_item());
    assert!(
        !cube
            .mob_base()
            .goal_selector()
            .lock()
            .available_goal_priorities()
            .is_empty(),
        "an empty cube hops about again"
    );
    let items = world.get_entities_in_aabb_matching(&cube.bounding_box().inflate(2.0), |entity| {
        entity
            .downcast_ref::<ItemEntity>()
            .is_some_and(|item| item.get_item().is(&vanilla_items::OAK_PLANKS))
    });
    assert_eq!(items.len(), 1, "the plank pops out");
    let item = items[0]
        .downcast_ref::<ItemEntity>()
        .expect("an item entity");
    item.set_no_pickup_delay();
    cube.pick_up_item(world, item);
    assert!(
        !cube.has_body_item(),
        "a sheared cube waits before swallowing again"
    );
}

#[test]
fn adult_sulfur_cubes_swallow_items_they_pick_up() {
    let fixture = field("sulfur_cube_pick_up");
    let world = &fixture.world;
    let cube = spawn_sulfur_cube(world, on_floor(0.5, 0.5));
    assert!(cube.can_pick_up_loot());
    let item = Arc::new(ItemEntity::with_item(
        &vanilla_entities::ITEM,
        next_entity_id(),
        on_floor(0.5, 0.5),
        ItemStack::new(&vanilla_items::OAK_PLANKS).copy_with_count(4),
        Arc::downgrade(world),
    ));
    item.set_no_pickup_delay();
    world
        .try_add_entity(Arc::clone(&item) as SharedEntity)
        .expect("the item attaches to the loaded chunk");

    cube.pick_up_item(world, &item);

    assert!(
        cube.equipment_in_slot(EquipmentSlot::Body)
            .is(&vanilla_items::OAK_PLANKS)
    );
    assert_eq!(item.get_item().count(), 3);
    assert!(!cube.can_pick_up_loot(), "a full cube picks up nothing");
}

#[test]
fn a_lit_explosive_sulfur_cube_blows_up_when_its_fuse_runs_out() {
    let fixture = field("sulfur_cube_fuse");
    let world = &fixture.world;
    let cube = spawn_sulfur_cube(world, on_floor(0.5, 0.5));
    swallow(world, &cube, &vanilla_items::TNT);
    let player = spawn_player(world, "Igniter", on_floor(0.5, 2.5));
    hold(&player, &vanilla_items::FLINT_AND_STEEL, 1);

    interact(&player, &cube);

    assert!(cube.is_primed());
    assert_eq!(cube.fuse(), EXPLOSIVE_FUSE);
    assert!(cube.is_invulnerable());
    let ticks = usize::try_from(EXPLOSIVE_FUSE).expect("a positive fuse") + 1;
    assert!(
        tick_until(world, &cube, ticks, || cube.is_removed()),
        "the cube explodes"
    );
}

#[test]
fn explosions_light_an_explosive_sulfur_cube_on_a_short_fuse() {
    let fixture = field("sulfur_cube_chain");
    let world = &fixture.world;
    let cube = spawn_sulfur_cube(world, on_floor(0.5, 0.5));
    swallow(world, &cube, &vanilla_items::TNT);

    let _ = cube.hurt_server(
        world,
        &DamageSource::environment(&vanilla_damage_types::EXPLOSION),
        4.0,
    );

    assert!(cube.is_primed());
    assert!(
        (EXPLOSIVE_FUSE / 8..EXPLOSIVE_FUSE / 8 + EXPLOSIVE_FUSE / 4).contains(&cube.fuse()),
        "a short fuse, got {}",
        cube.fuse()
    );
}

#[test]
fn a_redstone_signal_lights_an_explosive_sulfur_cube() {
    let fixture = field("sulfur_cube_redstone");
    let world = &fixture.world;
    let cube = spawn_sulfur_cube(world, on_floor(0.5, 0.5));
    swallow(world, &cube, &vanilla_items::TNT);
    assert!(world.set_block(
        BlockPos::new(1, 64, 0),
        vanilla_blocks::REDSTONE_BLOCK.default_state(),
        UpdateFlags::UPDATE_ALL
    ));

    tick(world, &cube);

    assert!(cube.is_primed());
}

#[test]
fn a_hot_sulfur_cube_burns_players_it_touches() {
    let fixture = field("sulfur_cube_hot");
    let world = &fixture.world;
    let cube = spawn_sulfur_cube(world, on_floor(0.5, 0.5));
    swallow(world, &cube, &vanilla_items::MAGMA_BLOCK);
    let player = spawn_player(world, "Toucher", on_floor(0.5, 0.5));
    let health = player.get_health();

    Arc::clone(&cube).player_touch(&player);

    assert_eq!(
        health - player.get_health(),
        1.0,
        "the hot archetype burns for one"
    );
}

#[test]
fn a_swallowed_block_turns_hits_into_kicks() {
    let fixture = field("sulfur_cube_kick");
    let world = &fixture.world;
    let full = spawn_sulfur_cube(world, on_floor(0.5, 0.5) + DVec3::Y * 2.0);
    swallow(world, &full, &vanilla_items::OAK_PLANKS);
    let empty = spawn_sulfur_cube(world, on_floor(8.5, 0.5) + DVec3::Y * 2.0);
    let kicker = spawn_player(world, "Kicker", on_floor(3.5, 0.5));
    // Facing -x, at the full cube: vanilla bends a kick by where the kicker aims.
    kicker.set_rotation((90.0, 0.0));
    let attacker: SharedEntity = Arc::<Player>::clone(&kicker);
    let kick = DamageSource::direct(&vanilla_damage_types::PLAYER_ATTACK, attacker);

    assert!(full.hurt_server(world, &kick, 2.0));
    assert!(empty.hurt_server(world, &kick, 2.0));

    assert_eq!(
        full.get_health(),
        full.get_max_health(),
        "the block takes the hit"
    );
    assert!(
        full.velocity().y > 0.0,
        "a kick lifts a full cube off the ground"
    );
    assert!(full.velocity().x < 0.0, "and sends it away from the kicker");
    assert!(empty.get_health() < empty.get_max_health());
    assert_eq!(
        empty.velocity().y,
        0.0,
        "plain knockback leaves an airborne cube's fall"
    );
}

#[test]
fn a_bucket_scoops_up_a_sulfur_cube() {
    let fixture = field("sulfur_cube_bucket");
    let world = &fixture.world;
    let cube = spawn_sulfur_cube(world, on_floor(0.5, 0.5));
    let player = spawn_player(world, "Scooper", on_floor(0.5, 2.5));
    hold(&player, &vanilla_items::BUCKET, 1);

    interact(&player, &cube);

    assert!(held(&player).is(&vanilla_items::SULFUR_CUBE_BUCKET));
    assert!(cube.is_removed());
}

#[test]
fn the_fuse_and_bucket_origin_survive_a_save() {
    let fixture = field("sulfur_cube_saving");
    let world = &fixture.world;
    let original = spawn_sulfur_cube(world, on_floor(0.5, 0.5));
    swallow(world, &original, &vanilla_items::TNT);
    assert!(original.prime_time(false));
    original.set_from_bucket(true);
    let mut saved = NbtCompound::new();
    original.save_additional(&mut saved);

    let loaded = spawn_sulfur_cube(world, on_floor(4.5, 0.5));
    let mut bytes = Vec::new();
    saved.write(&mut bytes);
    let borrowed = read_compound(&mut Cursor::new(&bytes)).expect("saved NBT reborrows");
    loaded.load_additional((&borrowed).into());

    assert_eq!(loaded.fuse(), EXPLOSIVE_FUSE);
    assert!(loaded.from_bucket());
}

#[test]
fn a_lit_sulfur_cube_can_still_be_hit_by_a_spear() {
    let fixture = field("sulfur_cube_spear_lit");
    let world = &fixture.world;
    let cube = spawn_sulfur_cube(world, on_floor(0.5, 0.5));
    swallow(world, &cube, &vanilla_items::TNT);
    let player = spawn_player(world, "Jabber", on_floor(0.5, 2.5));
    assert!(cube.prime_time(false));
    assert!(
        cube.is_invulnerable(),
        "a lit cube shrugs off ordinary hits"
    );

    assert!(piercing_can_hit_entity(player.as_ref(), cube.as_ref()));
}
