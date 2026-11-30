use std::sync::Arc;

use glam::DVec3;
use steel_registry::blocks::BlockRef;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::{BlockStateProperties, Pose};
use steel_registry::data_components::components::BlockItemStateProperties;
use steel_registry::data_components::vanilla_components::{BLOCK_STATE, CUSTOM_NAME};
use steel_registry::item_stack::ItemStack;
use steel_registry::{init_vanilla_registry, vanilla_blocks, vanilla_entities, vanilla_items};
use steel_utils::types::{InteractionHand, UpdateFlags};
use steel_utils::{BlockPos, BlockStateId, ChunkPos, Direction, Downcast as _};
use text_components::TextComponent;

use crate::behavior::{
    BLOCK_BEHAVIORS, BlockHitResult, BlockLootContext, InteractionResult, init_behaviors,
};
use crate::block_entity::entities::CopperGolemStatueBlockEntity;
use crate::block_entity::{BlockEntity, init_block_entities};
use crate::entity::ai::path::PathComputationType;
use crate::entity::entities::CopperGolemEntity;
use crate::entity::{Entity as _, SharedEntity, init_entities, next_entity_id};
use crate::player::game_mode::use_item_on;
use crate::player::{Player, ResetReason};
use crate::test_support::{
    TestPlayerBuilder, TestWorld, fresh_test_world, insert_ready_full_chunk,
};
use crate::world::World;

const POS: BlockPos = BlockPos::new(5, 64, 5);

fn fixture(name: &'static str) -> TestWorld {
    init_vanilla_registry();
    init_behaviors();
    init_block_entities();
    init_entities();
    let fixture = fresh_test_world(name);
    insert_ready_full_chunk(&fixture.world, ChunkPos::new(0, 0));
    fixture
}

fn statue(block: BlockRef, facing: Direction) -> BlockStateId {
    block
        .default_state()
        .set_value(&BlockStateProperties::HORIZONTAL_FACING, facing)
}

fn place(world: &Arc<World>, state: BlockStateId) {
    assert!(world.set_block(POS, state, UpdateFlags::UPDATE_ALL));
}

fn player(world: &Arc<World>) -> Arc<Player> {
    let player = TestPlayerBuilder::new(Arc::clone(world), "Sculptor", next_entity_id()).build();
    player.set_client_loaded(true);
    assert!(player.try_set_position(DVec3::new(5.5, 64.0, 7.5)).is_ok());
    assert!(world.add_player(Arc::clone(&player), ResetReason::InitialJoin));
    player
}

fn hold(player: &Player, item: ItemStack) {
    player
        .inventory
        .lock()
        .set_item_in_hand(InteractionHand::MainHand, item);
}

fn held(player: &Player) -> ItemStack {
    player
        .inventory
        .lock()
        .get_item_in_hand(InteractionHand::MainHand)
        .clone()
}

/// Right-clicks the statue's top with the main hand.
fn click(world: &Arc<World>, player: &Arc<Player>) -> InteractionResult {
    let hit = BlockHitResult {
        location: POS.get_center(),
        direction: Direction::Up,
        block_pos: POS,
        miss: false,
        inside: false,
        world_border_hit: false,
    };
    use_item_on(player, world, InteractionHand::MainHand, &hit)
}

fn pose(world: &World) -> Pose {
    world
        .get_block_state(POS)
        .get_value(&BlockStateProperties::COPPER_GOLEM_POSE)
}

fn statue_entity(world: &World) -> Arc<dyn BlockEntity> {
    world.get_block_entity(POS).expect("statue block entity")
}

fn name_statue(world: &World, name: &'static str) {
    let entity = statue_entity(world);
    let mut components = entity.base().stored_components();
    components.set(CUSTOM_NAME, Some(TextComponent::plain(name)));
    entity.base().set_components(components);
}

fn golems(world: &World) -> Vec<SharedEntity> {
    world.get_entities_in_aabb_matching(
        &steel_utils::WorldAabb::of_size(POS.get_center(), 4.0, 4.0, 4.0),
        |entity| entity.entity_type() == &vanilla_entities::COPPER_GOLEM,
    )
}

#[test]
fn using_a_statue_cycles_its_pose_and_the_comparator_reads_it() {
    let fixture = fixture("statue_pose_cycle");
    let world = &fixture.world;
    place(
        world,
        statue(&vanilla_blocks::COPPER_GOLEM_STATUE, Direction::North),
    );
    let player = player(world);
    let behavior = BLOCK_BEHAVIORS.get_behavior(&vanilla_blocks::COPPER_GOLEM_STATUE);

    let mut signals = Vec::new();
    for _ in 0..4 {
        signals.push(behavior.get_analog_output_signal(
            world.get_block_state(POS),
            world,
            POS,
            Direction::North,
        ));
        assert_eq!(click(world, &player), InteractionResult::Success);
    }

    assert!(behavior.has_analog_output_signal(world.get_block_state(POS)));
    assert_eq!(signals, [1, 2, 3, 4], "standing, sitting, running, star");
    assert_eq!(pose(world), Pose::Standing, "the star pose wraps around");
}

#[test]
fn honeycomb_passes_through_to_waxing_and_keeps_the_statue_entity() {
    let fixture = fixture("statue_honeycomb");
    let world = &fixture.world;
    place(
        world,
        statue(
            &vanilla_blocks::EXPOSED_COPPER_GOLEM_STATUE,
            Direction::East,
        ),
    );
    name_statue(world, "Rusty");
    let player = player(world);
    hold(&player, ItemStack::new(&vanilla_items::HONEYCOMB));

    click(world, &player);

    let state = world.get_block_state(POS);
    assert_eq!(
        state.get_block(),
        &vanilla_blocks::WAXED_EXPOSED_COPPER_GOLEM_STATUE as BlockRef
    );
    assert_eq!(
        pose(world),
        Pose::Standing,
        "waxing does not change the pose"
    );
    assert_eq!(
        statue_entity(world)
            .base()
            .stored_components()
            .get(CUSTOM_NAME),
        Some(TextComponent::plain("Rusty")),
        "waxing keeps the statue's block entity"
    );
}

#[test]
fn an_axe_brings_an_unaffected_statue_back_to_life() {
    let fixture = fixture("statue_axe_revive");
    let world = &fixture.world;
    place(
        world,
        statue(&vanilla_blocks::COPPER_GOLEM_STATUE, Direction::East),
    );
    name_statue(world, "Bolt");
    let player = player(world);
    hold(&player, ItemStack::new(&vanilla_items::IRON_AXE));

    assert_eq!(click(world, &player), InteractionResult::Success);

    assert!(world.get_block_state(POS).is_air(), "the statue is gone");
    assert_eq!(held(&player).get_damage_value(), 1, "the axe takes damage");
    let golems = golems(world);
    assert_eq!(golems.len(), 1);
    let golem = golems[0]
        .downcast_ref::<CopperGolemEntity>()
        .expect("a copper golem");
    assert_eq!(golem.custom_name(), Some(TextComponent::plain("Bolt")));
    assert_eq!(golem.rotation().0, Direction::East.to_yaw());
    assert_eq!(golem.position(), DVec3::new(5.5, 64.0, 5.5));
}

#[test]
fn an_axe_scrapes_an_oxidized_statue_instead_of_reviving_it() {
    let fixture = fixture("statue_axe_scrape");
    let world = &fixture.world;
    place(
        world,
        statue(
            &vanilla_blocks::WEATHERED_COPPER_GOLEM_STATUE,
            Direction::South,
        ),
    );
    let player = player(world);
    hold(&player, ItemStack::new(&vanilla_items::IRON_AXE));

    click(world, &player);

    assert_eq!(
        world.get_block_state(POS).get_block(),
        &vanilla_blocks::EXPOSED_COPPER_GOLEM_STATUE as BlockRef
    );
    assert!(golems(world).is_empty());
}

#[test]
fn picking_a_statue_keeps_its_pose_and_name() {
    let fixture = fixture("statue_pick");
    let world = &fixture.world;
    place(
        world,
        statue(&vanilla_blocks::COPPER_GOLEM_STATUE, Direction::North)
            .set_value(&BlockStateProperties::COPPER_GOLEM_POSE, Pose::Running),
    );
    name_statue(world, "Sprinter");
    let state = world.get_block_state(POS);

    let item = BLOCK_BEHAVIORS
        .get_behavior(&vanilla_blocks::COPPER_GOLEM_STATUE)
        .get_clone_item_stack(
            &vanilla_blocks::COPPER_GOLEM_STATUE,
            state,
            world.get_block_entity(POS),
            false,
        )
        .expect("a statue item");

    assert!(item.is(&vanilla_items::COPPER_GOLEM_STATUE));
    assert_eq!(
        item.get(BLOCK_STATE),
        Some(&BlockItemStateProperties::empty().with("copper_golem_pose", "running"))
    );
    assert_eq!(
        item.get(CUSTOM_NAME),
        Some(&TextComponent::plain("Sprinter"))
    );
}

#[test]
fn breaking_a_named_statue_drops_it_with_its_name_and_pose() {
    let fixture = fixture("statue_drop");
    let world = &fixture.world;
    place(
        world,
        statue(&vanilla_blocks::COPPER_GOLEM_STATUE, Direction::North)
            .set_value(&BlockStateProperties::COPPER_GOLEM_POSE, Pose::Star),
    );
    name_statue(world, "Twinkle");

    let drops = BlockLootContext::new(world, POS).get_drops(world.get_block_state(POS));

    assert_eq!(drops.len(), 1);
    let item = &drops[0];
    assert!(item.is(&vanilla_items::COPPER_GOLEM_STATUE));
    assert_eq!(
        item.get(CUSTOM_NAME),
        Some(&TextComponent::plain("Twinkle"))
    );
    assert_eq!(
        item.get(BLOCK_STATE),
        Some(&BlockItemStateProperties::empty().with("copper_golem_pose", "star"))
    );
}

#[test]
fn statues_are_only_pathfindable_by_swimmers_when_waterlogged() {
    init_vanilla_registry();
    init_behaviors();
    let behavior = BLOCK_BEHAVIORS.get_behavior(&vanilla_blocks::COPPER_GOLEM_STATUE);
    let dry = vanilla_blocks::COPPER_GOLEM_STATUE.default_state();
    let wet = dry.set_value(&BlockStateProperties::WATERLOGGED, true);

    assert!(!behavior.is_pathfindable(dry, PathComputationType::Land));
    assert!(!behavior.is_pathfindable(dry, PathComputationType::Water));
    assert!(!behavior.is_pathfindable(wet, PathComputationType::Land));
    assert!(behavior.is_pathfindable(wet, PathComputationType::Water));
}

#[test]
fn statues_keep_their_entity_only_within_their_family() {
    init_vanilla_registry();
    init_behaviors();
    let behavior = BLOCK_BEHAVIORS.get_behavior(&vanilla_blocks::EXPOSED_COPPER_GOLEM_STATUE);
    let new = vanilla_blocks::EXPOSED_COPPER_GOLEM_STATUE.default_state();

    assert!(
        behavior.should_keep_block_entity(vanilla_blocks::COPPER_GOLEM_STATUE.default_state(), new)
    );
    assert!(!behavior.should_keep_block_entity(vanilla_blocks::CHEST.default_state(), new));
}

#[test]
fn a_golem_turning_to_stone_names_its_statue() {
    let fixture = fixture("statue_create");
    let world = &fixture.world;
    place(
        world,
        statue(
            &vanilla_blocks::OXIDIZED_COPPER_GOLEM_STATUE,
            Direction::North,
        ),
    );
    let golem = CopperGolemEntity::new(
        &vanilla_entities::COPPER_GOLEM,
        next_entity_id(),
        POS.get_center(),
        Arc::downgrade(world),
    );
    golem.set_custom_name(Some(TextComponent::plain("Patina")));

    statue_entity(world)
        .downcast_ref::<CopperGolemStatueBlockEntity>()
        .expect("statue entity")
        .create_statue(&golem);

    assert_eq!(
        statue_entity(world)
            .base()
            .stored_components()
            .get(CUSTOM_NAME),
        Some(TextComponent::plain("Patina"))
    );
}
