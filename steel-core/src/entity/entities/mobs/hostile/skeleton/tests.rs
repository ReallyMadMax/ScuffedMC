use std::io::Cursor;
use std::sync::{Arc, Weak};

use glam::DVec3;
use simdnbt::borrow::read_compound;
use simdnbt::owned::NbtCompound;
use steel_registry::data_components::PotionContents;
use steel_registry::data_components::vanilla_components::POTION_CONTENTS;
use steel_registry::entity_type::EntityTypeRef;
use steel_registry::item_stack::ItemStack;
use steel_registry::{
    init_vanilla_registry, vanilla_attributes, vanilla_blocks, vanilla_entities, vanilla_items,
    vanilla_mob_effects, vanilla_potions,
};
use steel_utils::types::Difficulty;
use steel_utils::types::{InteractionHand, UpdateFlags};
use steel_utils::{BlockPos, ChunkPos, Downcast as _, Identifier};

use super::{BoggedEntity, ParchedEntity, SkeletonEntity, StrayEntity, WitherSkeletonEntity};
use crate::behavior::{InteractionResult, init_behaviors};
use crate::entity::InsideBlockEffectType;
use crate::entity::conversion_tracker::ConversionSubject as _;
use crate::entity::entities::{CowEntity, ItemEntity, WolfEntity};
use crate::entity::skeleton::{AbstractSkeleton, SkeletonWeaponGoal};
use crate::entity::{
    ArrowPickup, Entity, EntitySpawnReason, LivingEntity, Mob, MobEffectInstance, RangedAttackMob,
    SharedEntity, init_entities, mob_item_use, next_entity_id,
};
use crate::inventory::equipment::EquipmentSlot;
use crate::player::ResetReason;
use crate::test_support::{
    TestPlayerBuilder, TestWorld, fresh_test_world, insert_ready_full_chunk,
};
use crate::world::World;

const SKELETON_POS: DVec3 = DVec3::new(8.5, 64.0, 8.5);

fn world(key: &'static str) -> TestWorld {
    init_vanilla_registry();
    init_behaviors();
    init_entities();
    let fixture = fresh_test_world(key);
    insert_ready_full_chunk(&fixture.world, ChunkPos::new(0, 0));
    fixture
}

fn skeleton(world: &Arc<World>) -> Arc<SkeletonEntity> {
    let skeleton = Arc::new(SkeletonEntity::new(
        &vanilla_entities::SKELETON,
        next_entity_id(),
        SKELETON_POS,
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<SkeletonEntity>::clone(&skeleton))
        .expect("the skeleton attaches to the loaded chunk");
    skeleton
}

fn cow(world: &Arc<World>, position: DVec3) -> SharedEntity {
    let cow: SharedEntity = Arc::new(CowEntity::new(
        &vanilla_entities::COW,
        next_entity_id(),
        position,
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::clone(&cow))
        .expect("the cow attaches to the loaded chunk");
    cow
}

fn finalize(skeleton: &dyn Mob, world: &Arc<World>) {
    let difficulty = world.get_current_difficulty_at(skeleton.block_position());
    let _ = skeleton.finalize_spawn(world, difficulty, EntitySpawnReason::Natural, None);
}

fn in_powder_snow(skeleton: &SkeletonEntity) {
    skeleton.base().apply_inside_block_effect(
        InsideBlockEffectType::Freeze,
        false,
        false,
        0,
        140,
        None,
    );
}

fn arrows_near(world: &World, skeleton: &SkeletonEntity) -> Vec<SharedEntity> {
    world.get_entities_in_aabb_matching(&skeleton.bounding_box().inflate(3.0), |entity| {
        entity.entity_type() == &vanilla_entities::ARROW
    })
}

#[test]
fn spawned_skeletons_carry_a_bow_and_shoot_with_it() {
    let fixture = world("skeleton_spawn_bow");
    let world = &fixture.world;
    world.set_difficulty(Difficulty::Normal);
    let skeleton = skeleton(world);

    finalize(skeleton.as_ref(), world);

    assert!(
        skeleton
            .equipment_in_slot(EquipmentSlot::MainHand)
            .is(&vanilla_items::BOW)
    );
    assert_eq!(
        skeleton.skeleton_weapon_goal(),
        Some(SkeletonWeaponGoal::Bow {
            min_attack_interval: 40
        })
    );
}

#[test]
fn hard_skeletons_shoot_twice_as_often() {
    let fixture = world("skeleton_hard_interval");
    let world = &fixture.world;
    world.set_difficulty(Difficulty::Hard);
    let skeleton = skeleton(world);

    finalize(skeleton.as_ref(), world);

    assert_eq!(
        skeleton.skeleton_weapon_goal(),
        Some(SkeletonWeaponGoal::Bow {
            min_attack_interval: 20
        })
    );
}

#[test]
fn a_skeleton_without_a_bow_fights_in_melee_and_switches_when_armed() {
    let fixture = world("skeleton_melee_swap");
    let world = &fixture.world;
    world.set_difficulty(Difficulty::Normal);
    let skeleton = skeleton(world);
    assert_eq!(
        skeleton.skeleton_weapon_goal(),
        Some(SkeletonWeaponGoal::Melee),
        "a bare skeleton starts in melee"
    );

    skeleton
        .living_base()
        .equipment()
        .lock()
        .set(EquipmentSlot::OffHand, ItemStack::new(&vanilla_items::BOW));
    skeleton.reassess_weapon_goal_if_changed();
    assert_eq!(
        skeleton.skeleton_weapon_goal(),
        Some(SkeletonWeaponGoal::Bow {
            min_attack_interval: 40
        }),
        "an off-hand bow counts"
    );

    skeleton
        .living_base()
        .equipment()
        .lock()
        .set(EquipmentSlot::OffHand, ItemStack::empty());
    skeleton.reassess_weapon_goal_if_changed();
    assert_eq!(
        skeleton.skeleton_weapon_goal(),
        Some(SkeletonWeaponGoal::Melee)
    );
}

#[test]
fn ranged_attacks_fire_an_unpickable_arrow_with_mob_damage() {
    let fixture = world("skeleton_ranged_attack");
    let world = &fixture.world;
    world.set_difficulty(Difficulty::Normal);
    let skeleton = skeleton(world);
    skeleton
        .living_base()
        .equipment()
        .lock()
        .set(EquipmentSlot::MainHand, ItemStack::new(&vanilla_items::BOW));
    let skeleton_entity: SharedEntity = Arc::<SkeletonEntity>::clone(&skeleton);
    let target = cow(world, SKELETON_POS + DVec3::new(6.0, 0.0, 0.0));

    RangedAttackMob::perform_ranged_attack(skeleton.as_ref(), &skeleton_entity, &target, 1.0);

    let arrows = arrows_near(world, &skeleton);
    let [arrow] = arrows.as_slice() else {
        panic!("one arrow, found {}", arrows.len());
    };
    assert_eq!(
        arrow.projectile_owner().map(|owner| owner.id()),
        Some(skeleton.id())
    );
    let arrow = arrow.as_abstract_arrow().expect("an arrow entity");
    assert_eq!(arrow.pickup(), ArrowPickup::Disallowed);
    // power * 2 + triangle(normal 2 * 0.11, 0.57425)
    let damage = arrow.base_damage();
    assert!(
        (2.0 + 0.22 - 0.574_25..=2.0 + 0.22 + 0.574_25).contains(&damage),
        "mob arrow damage {damage}"
    );
    assert!(
        arrow
            .weapon_item()
            .is_some_and(|weapon| weapon.is(&vanilla_items::BOW))
    );
    assert!(arrow.velocity().x > 1.0, "the arrow flies at the target");
}

#[test]
fn ranged_attacks_shoot_a_held_tipped_arrow() {
    let fixture = world("skeleton_tipped_arrow");
    let world = &fixture.world;
    let skeleton = skeleton(world);
    skeleton
        .living_base()
        .equipment()
        .lock()
        .set(EquipmentSlot::MainHand, ItemStack::new(&vanilla_items::BOW));
    let tipped =
        PotionContents::create_item_stack(&vanilla_items::TIPPED_ARROW, &vanilla_potions::POISON);
    skeleton
        .living_base()
        .equipment()
        .lock()
        .set(EquipmentSlot::OffHand, tipped);
    let skeleton_entity: SharedEntity = Arc::<SkeletonEntity>::clone(&skeleton);
    let target = cow(world, SKELETON_POS + DVec3::new(6.0, 0.0, 0.0));

    RangedAttackMob::perform_ranged_attack(skeleton.as_ref(), &skeleton_entity, &target, 1.0);

    let arrows = arrows_near(world, &skeleton);
    let [arrow] = arrows.as_slice() else {
        panic!("one arrow, found {}", arrows.len());
    };
    let pickup = arrow
        .as_abstract_arrow()
        .expect("an arrow entity")
        .pickup_item_stack_origin();
    assert!(pickup.is(&vanilla_items::TIPPED_ARROW));
    assert!(pickup.get(POTION_CONTENTS).is_some());
}

#[test]
fn the_bow_goal_draws_for_twenty_ticks_then_shoots() {
    let fixture = world("skeleton_bow_goal");
    let world = &fixture.world;
    world.set_difficulty(Difficulty::Normal);
    let skeleton = skeleton(world);
    finalize(skeleton.as_ref(), world);
    let skeleton_entity: SharedEntity = Arc::<SkeletonEntity>::clone(&skeleton);
    let target = cow(world, SKELETON_POS + DVec3::new(6.0, 0.0, 0.0));
    skeleton.set_target(Some(&target));

    let mut drew = false;
    for _ in 0..40 {
        skeleton
            .mob_base()
            .goal_selector()
            .lock()
            .tick(skeleton.as_ref(), &skeleton_entity);
        mob_item_use::tick_using_item(skeleton.as_ref(), &skeleton_entity);
        drew |= skeleton.is_using_item();
        if !arrows_near(world, &skeleton).is_empty() {
            break;
        }
    }

    assert!(drew, "the skeleton draws its bow");
    assert_eq!(
        arrows_near(world, &skeleton).len(),
        1,
        "then looses an arrow"
    );
    assert!(!skeleton.is_using_item(), "and lowers the bow");
}

#[test]
fn skeletons_never_pick_up_spears() {
    let fixture = world("skeleton_spears");
    let skeleton = skeleton(&fixture.world);

    assert!(!skeleton.wants_to_pick_up(&ItemStack::new(&vanilla_items::IRON_SPEAR)));
    assert!(skeleton.wants_to_pick_up(&ItemStack::new(&vanilla_items::BOW)));
    assert!(skeleton.can_use_non_melee_weapon(&ItemStack::new(&vanilla_items::BOW)));
}

#[test]
fn skeletons_in_powder_snow_start_turning_into_strays() {
    let fixture = world("skeleton_freezing");
    let skeleton = skeleton(&fixture.world);
    assert!(!skeleton.can_freeze());
    in_powder_snow(&skeleton);
    assert!(skeleton.is_afflicted());

    skeleton.freezing_tracker().set_affliction_time(138);
    skeleton.freezing_tracker().tick(skeleton.as_ref());
    assert!(!skeleton.is_converting());
    skeleton.freezing_tracker().tick(skeleton.as_ref());
    assert!(skeleton.is_converting(), "140 ticks in powder snow");
}

#[test]
fn the_stray_conversion_survives_saving() {
    let fixture = world("skeleton_freezing_save");
    let saved = skeleton(&fixture.world);
    in_powder_snow(&saved);
    saved
        .freezing_tracker()
        .start_conversion(saved.as_ref(), 300);
    let mut nbt = NbtCompound::new();
    saved.save_additional(&mut nbt);
    assert_eq!(nbt.int("StrayConversionTime"), Some(300));

    let loaded = skeleton(&fixture.world);
    let mut bytes = Vec::new();
    nbt.write(&mut bytes);
    let borrowed = read_compound(&mut Cursor::new(&bytes)).expect("saved NBT reborrows");
    loaded.load_additional((&borrowed).into());

    assert!(loaded.is_converting());
}

#[test]
fn untamed_wolves_hunt_skeletons() {
    let fixture = world("skeleton_hunted_by_wolves");
    let world = &fixture.world;
    world.set_difficulty(Difficulty::Normal);
    let skeleton = skeleton(world);
    let wolf = Arc::new(WolfEntity::new(
        &vanilla_entities::WOLF,
        next_entity_id(),
        SKELETON_POS + DVec3::new(4.0, 0.0, 0.0),
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<WolfEntity>::clone(&wolf))
        .expect("the wolf attaches to the loaded chunk");
    let wolf_entity: SharedEntity = Arc::<WolfEntity>::clone(&wolf);

    for _ in 0..200 {
        wolf.mob_base()
            .target_selector()
            .lock()
            .tick(wolf.as_ref(), &wolf_entity);
        if wolf.target().is_some() {
            break;
        }
    }

    assert_eq!(wolf.target().map(|target| target.id()), Some(skeleton.id()));
}

fn spawn_skeleton_kind<E: Entity + 'static>(
    world: &Arc<World>,
    entity_type: EntityTypeRef,
    new: fn(EntityTypeRef, i32, DVec3, Weak<World>) -> E,
) -> Arc<E> {
    let mob = Arc::new(new(
        entity_type,
        next_entity_id(),
        SKELETON_POS,
        Arc::downgrade(world),
    ));
    world
        .try_add_entity(Arc::<E>::clone(&mob))
        .expect("the skeleton attaches to the loaded chunk");
    mob
}

fn shoot_one_arrow(world: &Arc<World>, archer: &SharedEntity) -> SharedEntity {
    let mob = archer.as_mob().expect("archers are mobs");
    mob.living_base()
        .equipment()
        .lock()
        .set(EquipmentSlot::MainHand, ItemStack::new(&vanilla_items::BOW));
    let target = cow(world, SKELETON_POS + DVec3::new(6.0, 0.0, 0.0));
    archer
        .as_ranged_attack_mob()
        .expect("skeletons shoot")
        .perform_ranged_attack(archer, &target, 1.0);
    let arrows = world
        .get_entities_in_aabb_matching(&archer.bounding_box().inflate(3.0), |entity| {
            entity.entity_type() == &vanilla_entities::ARROW
        });
    let [arrow] = arrows.as_slice() else {
        panic!("one arrow, found {}", arrows.len());
    };
    Arc::clone(arrow)
}

fn arrow_effect(arrow: &SharedEntity) -> (Identifier, i32) {
    let contents = arrow
        .as_abstract_arrow()
        .expect("an arrow")
        .pickup_item_stack_origin()
        .get_or_default(POTION_CONTENTS, PotionContents::empty());
    let [effect] = contents.custom_effects() else {
        panic!(
            "one arrow effect, found {}",
            contents.custom_effects().len()
        );
    };
    (effect.effect().key.clone(), effect.duration())
}

#[test]
fn frozen_skeletons_become_strays() {
    let fixture = world("skeleton_to_stray");
    let world = &fixture.world;
    world.set_difficulty(Difficulty::Normal);
    let skeleton = skeleton(world);
    in_powder_snow(&skeleton);
    skeleton
        .freezing_tracker()
        .start_conversion(skeleton.as_ref(), 0);

    skeleton.freezing_tracker().tick(skeleton.as_ref());

    assert!(skeleton.is_removed());
    let strays = world
        .get_entities_in_aabb_matching(&skeleton.bounding_box().inflate(2.0), |entity| {
            entity.entity_type() == &vanilla_entities::STRAY
        });
    assert_eq!(strays.len(), 1, "a stray takes its place");
}

#[test]
fn stray_arrows_slow_for_thirty_seconds() {
    let fixture = world("stray_arrow");
    let world = &fixture.world;
    let stray: SharedEntity =
        spawn_skeleton_kind::<StrayEntity>(world, &vanilla_entities::STRAY, StrayEntity::new);

    let arrow = shoot_one_arrow(world, &stray);

    assert_eq!(
        arrow_effect(&arrow),
        (vanilla_mob_effects::SLOWNESS.key.clone(), 600)
    );
}

#[test]
fn strays_spawn_only_under_open_sky() {
    let fixture = world("stray_sky");
    let world = &fixture.world;
    let pos = BlockPos::new(8, 64, 8);
    let place = |pos: BlockPos, state| {
        assert!(world.set_block(pos, state, UpdateFlags::UPDATE_ALL));
        // The world tick loop drains queued light updates; tests do it by hand.
        world.chunk_map.broadcast_changed_chunks();
    };
    assert!(StrayEntity::sees_sky_through_powder_snow(world, pos));

    for y in 65..67 {
        place(
            BlockPos::new(8, y, 8),
            vanilla_blocks::POWDER_SNOW.default_state(),
        );
    }
    // Vanilla looks from the top powder snow block, but powder snow dims sky light by
    // one, so in vanilla a powder snow cover still hides the sky.
    assert!(!StrayEntity::sees_sky_through_powder_snow(world, pos));
    place(BlockPos::new(8, 65, 8), vanilla_blocks::AIR.default_state());
    place(BlockPos::new(8, 66, 8), vanilla_blocks::AIR.default_state());
    assert!(StrayEntity::sees_sky_through_powder_snow(world, pos));

    place(
        BlockPos::new(8, 70, 8),
        vanilla_blocks::STONE.default_state(),
    );
    assert!(!StrayEntity::sees_sky_through_powder_snow(world, pos));
}

#[test]
fn bogged_arrows_poison_for_five_seconds() {
    let fixture = world("bogged_arrow");
    let world = &fixture.world;
    let bogged: SharedEntity =
        spawn_skeleton_kind::<BoggedEntity>(world, &vanilla_entities::BOGGED, BoggedEntity::new);

    let arrow = shoot_one_arrow(world, &bogged);

    assert_eq!(
        arrow_effect(&arrow),
        (vanilla_mob_effects::POISON.key.clone(), 100)
    );
}

#[test]
fn shearing_a_bogged_takes_its_mushrooms_once() {
    let fixture = world("bogged_shear");
    let world = &fixture.world;
    let bogged = spawn_skeleton_kind(world, &vanilla_entities::BOGGED, BoggedEntity::new);
    let player = TestPlayerBuilder::new(Arc::clone(world), "Shearer", next_entity_id()).build();
    player.set_client_loaded(true);
    assert!(player.try_set_position(SKELETON_POS + DVec3::Z).is_ok());
    assert!(world.add_player(Arc::clone(&player), ResetReason::InitialJoin));
    player.inventory.lock().set_item_in_hand(
        InteractionHand::MainHand,
        ItemStack::new(&vanilla_items::SHEARS),
    );

    assert_eq!(
        bogged.mob_interact(&player, InteractionHand::MainHand),
        InteractionResult::Success
    );
    assert!(bogged.is_sheared());
    let mushrooms =
        world.get_entities_in_aabb_matching(&bogged.bounding_box().inflate(3.0), |entity| {
            entity.downcast_ref::<ItemEntity>().is_some_and(|item| {
                let item = item.get_item();
                item.is(&vanilla_items::RED_MUSHROOM) || item.is(&vanilla_items::BROWN_MUSHROOM)
            })
        });
    assert!(!mushrooms.is_empty(), "the shearing loot drops");
    assert_eq!(
        player
            .inventory
            .lock()
            .get_item_in_hand(InteractionHand::MainHand)
            .get_damage_value(),
        1
    );

    assert_eq!(
        bogged.mob_interact(&player, InteractionHand::MainHand),
        InteractionResult::Pass,
        "nothing left to shear"
    );

    let mut nbt = NbtCompound::new();
    bogged.save_additional(&mut nbt);
    let loaded = spawn_skeleton_kind(world, &vanilla_entities::BOGGED, BoggedEntity::new);
    let mut bytes = Vec::new();
    nbt.write(&mut bytes);
    let borrowed = read_compound(&mut Cursor::new(&bytes)).expect("saved NBT reborrows");
    loaded.load_additional((&borrowed).into());
    assert!(loaded.is_sheared());
}

#[test]
fn bogged_and_parched_draw_slower() {
    let fixture = world("bogged_parched_interval");
    let world = &fixture.world;
    world.set_difficulty(Difficulty::Normal);
    let bogged = spawn_skeleton_kind(world, &vanilla_entities::BOGGED, BoggedEntity::new);
    let parched = spawn_skeleton_kind(world, &vanilla_entities::PARCHED, ParchedEntity::new);
    finalize(bogged.as_ref(), world);
    finalize(parched.as_ref(), world);
    let normal = Some(SkeletonWeaponGoal::Bow {
        min_attack_interval: 70,
    });
    assert_eq!(bogged.skeleton_weapon_goal(), normal);
    assert_eq!(parched.skeleton_weapon_goal(), normal);

    world.set_difficulty(Difficulty::Hard);
    bogged.reassess_weapon_goal();
    assert_eq!(
        bogged.skeleton_weapon_goal(),
        Some(SkeletonWeaponGoal::Bow {
            min_attack_interval: 50
        })
    );
}

#[test]
fn parched_weaken_with_arrows_but_never_weaken() {
    let fixture = world("parched_weakness");
    let world = &fixture.world;
    let parched = spawn_skeleton_kind(world, &vanilla_entities::PARCHED, ParchedEntity::new);
    assert!(!parched.add_mob_effect(MobEffectInstance::with_duration(
        vanilla_mob_effects::WEAKNESS,
        200,
        0
    )));
    let parched: SharedEntity = parched;

    let arrow = shoot_one_arrow(world, &parched);

    assert_eq!(
        arrow_effect(&arrow),
        (vanilla_mob_effects::WEAKNESS.key.clone(), 600)
    );
}

#[test]
fn a_spawned_wither_skeleton_holds_a_stone_sword_and_hits_for_four() {
    let fixture = world("wither_skeleton_spawn");
    let world = &fixture.world;
    let wither_skeleton = spawn_skeleton_kind(
        world,
        &vanilla_entities::WITHER_SKELETON,
        WitherSkeletonEntity::new,
    );
    finalize(wither_skeleton.as_ref(), world);

    let held = wither_skeleton.equipment_in_slot(EquipmentSlot::MainHand);
    assert!(held.is(&vanilla_items::STONE_SWORD));
    let damage = wither_skeleton
        .attributes()
        .lock()
        .get_base_value(vanilla_attributes::ATTACK_DAMAGE);
    assert_eq!(damage, Some(4.0));
}

#[test]
fn wither_skeletons_wither_what_they_hit_and_never_wither_themselves() {
    let fixture = world("wither_skeleton_hit");
    let world = &fixture.world;
    let wither_skeleton = spawn_skeleton_kind(
        world,
        &vanilla_entities::WITHER_SKELETON,
        WitherSkeletonEntity::new,
    );
    let entity: SharedEntity = Arc::<WitherSkeletonEntity>::clone(&wither_skeleton);
    let target = cow(world, SKELETON_POS + DVec3::new(1.0, 0.0, 0.0));

    assert!(wither_skeleton.do_hurt_target(&entity, world, &target));
    let cow = target.as_living_entity().expect("cows are living");
    assert!(cow.has_mob_effect(vanilla_mob_effects::WITHER));
    assert!(
        !wither_skeleton.can_be_affected(&MobEffectInstance::with_duration(
            vanilla_mob_effects::WITHER,
            200,
            0
        ))
    );
}

#[test]
fn wither_skeleton_arrows_burn_and_bows_are_refused() {
    let fixture = world("wither_skeleton_arrow");
    let world = &fixture.world;
    let wither_skeleton = spawn_skeleton_kind(
        world,
        &vanilla_entities::WITHER_SKELETON,
        WitherSkeletonEntity::new,
    );
    let archer: SharedEntity = Arc::<WitherSkeletonEntity>::clone(&wither_skeleton);
    let arrow = shoot_one_arrow(world, &archer);
    assert!(arrow.remaining_fire_ticks() > 0);
    assert!(!wither_skeleton.wants_to_pick_up(&ItemStack::new(&vanilla_items::BOW)));
}
