use std::sync::Arc;

use smallvec::{SmallVec, smallvec};

use super::{Menu, MenuBehavior, MenuBuilder, MenuKind, kinds::BasicKind};
use crate::{
    behavior::init_behaviors,
    block_entity::init_block_entities,
    chunk::{Chunk, status::ChunkStatus},
    entity::{Entity as _, entities::ItemEntity},
    inventory::{
        click::{Click, DragKind, MouseButton, QuickCraft, SwapTarget},
        container::{Container as _, SimpleContainer},
        lock::{ContainerId, ContainerLockGuard, ContainerRef},
        slots::{NormalSlot, Slot, SlotStorage},
    },
    player::Player,
    test_support::{TestPlayerBuilder, TestWorld, fresh_test_world, insert_ready_full_chunk},
};
use glam::DVec3;
use steel_registry::{
    init_vanilla_registry, item_stack::ItemStack, mob_effect::MobEffectRef, vanilla_blocks,
    vanilla_entities, vanilla_items, vanilla_menu_types,
};
use steel_utils::locks::{IntoShared as _, Shared, SyncMutex};
use steel_utils::types::{GameType, UpdateFlags};
use steel_utils::{ChunkPos, Downcast as _, DowncastType, DowncastTypeKey, WorldAabb};

struct SingleItemSlot {
    base: NormalSlot,
}

// SAFETY: This test-only key uniquely identifies `SingleItemSlot`.
unsafe impl DowncastType for SingleItemSlot {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:test/slot/single_item");
}

impl Slot for SingleItemSlot {
    fn storage(&self) -> &SlotStorage {
        self.base.storage()
    }

    fn get_item<'a>(&self, guard: &'a ContainerLockGuard) -> &'a ItemStack {
        self.base.get_item(guard)
    }

    fn get_item_mut<'a>(&self, guard: &'a mut ContainerLockGuard) -> &'a mut ItemStack {
        self.base.get_item_mut(guard)
    }

    fn set_item(&self, guard: &mut ContainerLockGuard, stack: ItemStack) {
        self.base.set_item(guard, stack);
    }

    fn get_max_stack_size(&self, _guard: &ContainerLockGuard) -> i32 {
        1
    }

    fn set_changed(&self, guard: &mut ContainerLockGuard) {
        self.base.set_changed(guard);
    }

    fn get_container_slot(&self) -> usize {
        self.base.get_container_slot()
    }
}

struct PartialSwapFixture {
    world_fixture: TestWorld,
    player: Arc<Player>,
    target: Shared<SimpleContainer>,
}

fn perform_partial_swap(world_name: &'static str, game_mode: GameType) -> PartialSwapFixture {
    init_vanilla_registry();
    let world_fixture = fresh_test_world(world_name);
    let world = &world_fixture.world;
    insert_ready_full_chunk(world, ChunkPos::new(0, 0));
    let player = TestPlayerBuilder::new(Arc::clone(world), "SwapTester", 1).build();
    player.restore_game_modes(game_mode, None);
    player.base().set_position_local(DVec3::new(0.5, 64.0, 0.5));
    {
        let mut inventory = player.inventory.lock();
        for slot in 0..inventory.get_container_size() {
            inventory.set_item(slot, ItemStack::with_count(&vanilla_items::DIRT, 64));
        }
        inventory.set_item(0, ItemStack::with_count(&vanilla_items::DIRT, 2));
    }

    let target = SimpleContainer::new(1).into_shared();
    target
        .lock()
        .set_item(0, ItemStack::new(&vanilla_items::STONE));
    let target_ref = ContainerRef::from(Arc::clone(&target));
    let mut builder = MenuBuilder::new(None, 1);
    let target_slots = builder.custom_section([SingleItemSlot {
        base: NormalSlot::new(target_ref, 0),
    }]);
    let mut menu = builder.build(BasicKind {});
    menu.clicked(
        Click::Swap {
            slot: target_slots.start(),
            with: SwapTarget::Hotbar(0),
        },
        &player,
    );

    PartialSwapFixture {
        world_fixture,
        player,
        target,
    }
}

#[test]
fn swap_locks_player_inventory_when_menu_has_no_inventory_slots() {
    init_vanilla_registry();
    let world_fixture = fresh_test_world("menu_swap_without_inventory_slots");
    let world = &world_fixture.world;
    let player = TestPlayerBuilder::new(Arc::clone(world), "SwapTester", 1).build();
    let container = SimpleContainer::new(45).into_shared();
    container
        .lock()
        .set_item(0, ItemStack::new(&vanilla_items::STONE));

    let mut builder = MenuBuilder::new(&vanilla_menu_types::GENERIC_9X1, 1);
    let menu_slots = builder.section(Arc::clone(&container), 45);
    let mut menu = builder.build(BasicKind {});

    menu.clicked(
        Click::Swap {
            slot: menu_slots.start(),
            with: SwapTarget::Hotbar(0),
        },
        &player,
    );

    assert!(container.lock().get_item(0).is_empty());
    assert!(
        player
            .inventory
            .lock()
            .get_item(0)
            .is(&vanilla_items::STONE)
    );
}

#[test]
fn draining_a_block_entity_slot_marks_its_chunk_dirty() {
    init_vanilla_registry();
    init_behaviors();
    init_block_entities();
    let world_fixture = fresh_test_world("persistent_menu_drain");
    let world = &world_fixture.world;
    let pos = steel_utils::BlockPos::new(0, 64, 0);
    let holder = insert_ready_full_chunk(world, ChunkPos::from_block_pos(pos));
    assert!(world.set_block(
        pos,
        vanilla_blocks::BARREL.default_state(),
        UpdateFlags::UPDATE_NONE,
    ));
    let container = ContainerRef::from_block_entity(
        world
            .get_block_entity(pos)
            .expect("barrel should create its block entity"),
    )
    .expect("barrel should expose a container");
    {
        let mut guard =
            ContainerLockGuard::lock_all(&[&container]).expect("container access should succeed");
        assert!(guard.set_item(
            container.container_id(),
            0,
            ItemStack::new(&vanilla_items::STONE),
        ));
    }
    holder
        .try_chunk(ChunkStatus::Full)
        .expect("full chunk should remain loaded")
        .clear_dirty();

    let player = TestPlayerBuilder::new(Arc::clone(world), "DrainTester", 1).build();
    player.base().set_position_local(DVec3::new(0.5, 64.0, 0.5));
    let mut builder = MenuBuilder::new(None, 1);
    let drained = builder.section(container, 1);
    builder.drain(drained);
    let mut menu = builder.build(BasicKind {});

    menu.removed(&player);

    assert!(
        holder
            .try_chunk(ChunkStatus::Full)
            .is_some_and(Chunk::is_dirty)
    );
}

#[test]
fn one_slot_creative_clone_drag_is_a_vanilla_noop() {
    init_vanilla_registry();
    let world_fixture = fresh_test_world("one_slot_clone_drag");
    let world = &world_fixture.world;
    let player = TestPlayerBuilder::new(Arc::clone(world), "CloneTester", 1).build();
    player.restore_game_modes(GameType::Creative, None);
    let container = SimpleContainer::new(1).into_shared();
    container
        .lock()
        .set_item(0, ItemStack::new(&vanilla_items::STONE));
    let mut builder = MenuBuilder::new(None, 1);
    let slots = builder.section(Arc::clone(&container), 1);
    let mut menu = builder.build(BasicKind {});
    *menu.behavior_mut().carried_mut() = ItemStack::new(&vanilla_items::STONE);

    menu.clicked(
        Click::QuickCraft(QuickCraft::Start {
            kind: DragKind::Clone,
        }),
        &player,
    );
    menu.clicked(
        Click::QuickCraft(QuickCraft::AddSlot {
            slot: slots.start(),
        }),
        &player,
    );
    menu.clicked(Click::QuickCraft(QuickCraft::End), &player);

    assert_eq!(container.lock().get_item(0).count(), 1);
    assert_eq!(menu.behavior().carried().count(), 1);
    assert_eq!(menu.behavior().quickcraft(), None);
}

#[test]
fn partial_swap_overflow_marks_displaced_item_as_thrown() {
    let fixture = perform_partial_swap("menu_partial_swap_overflow", GameType::Survival);
    let player_id = fixture.player.gameprofile.id();

    assert_eq!(fixture.player.inventory.lock().get_item(0).count(), 1);
    let target_item = fixture.target.lock().get_item(0).clone();
    assert!(target_item.is(&vanilla_items::DIRT));
    assert_eq!(target_item.count(), 1);
    let dropped = fixture.world_fixture.world.get_entities_in_aabb_matching(
        &WorldAabb::new(-2.0, 62.0, -2.0, 2.0, 68.0, 2.0),
        |entity| entity.entity_type() == &vanilla_entities::ITEM,
    );
    assert_eq!(dropped.len(), 1);
    let Some(item) = dropped[0].as_ref().downcast_ref::<ItemEntity>() else {
        panic!("dropped entity should retain its concrete item type");
    };
    assert!(item.get_item().is(&vanilla_items::STONE));
    assert_eq!(item.get_thrower(), Some(player_id));
}

#[test]
fn partial_swap_overflow_is_discarded_in_creative() {
    let fixture = perform_partial_swap("creative_menu_partial_swap_overflow", GameType::Creative);

    assert_eq!(fixture.player.inventory.lock().get_item(0).count(), 1);
    let target_item = fixture.target.lock().get_item(0).clone();
    assert!(target_item.is(&vanilla_items::DIRT));
    assert_eq!(target_item.count(), 1);
    assert!(
        fixture
            .player
            .inventory
            .lock()
            .items()
            .iter()
            .all(|item| !item.is(&vanilla_items::STONE))
    );
    assert!(
        fixture
            .world_fixture
            .world
            .get_entities_in_aabb_matching(
                &WorldAabb::new(-2.0, 62.0, -2.0, 2.0, 68.0, 2.0),
                |entity| entity.entity_type() == &vanilla_entities::ITEM,
            )
            .is_empty()
    );
}

/// Records the containers its menu reports as changed.
struct RecordingKind {
    listened: ContainerId,
    changes: Arc<SyncMutex<Vec<ContainerId>>>,
}

// SAFETY: This test-only key uniquely identifies `RecordingKind`.
unsafe impl DowncastType for RecordingKind {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:test/menu/recording_changes");
}

impl MenuKind for RecordingKind {
    fn listened_containers(&self) -> SmallVec<[ContainerId; 2]> {
        smallvec![self.listened]
    }

    fn slots_changed(
        &mut self,
        _behavior: &mut MenuBehavior,
        _guard: &mut ContainerLockGuard,
        container: ContainerId,
        _player: &Player,
    ) {
        self.changes.lock().push(container);
    }

    fn on_rename(&mut self, behavior: &mut MenuBehavior, _name: String, _player: &Player) {
        if let Ok(mut guard) = behavior.lock_all_containers() {
            guard.set_changed(self.listened);
        }
    }

    fn click_menu_button(
        &mut self,
        behavior: &mut MenuBehavior,
        _button_id: i32,
        _player: &Player,
    ) -> bool {
        if let Ok(mut guard) = behavior.lock_all_containers() {
            guard.set_changed(self.listened);
        }
        true
    }

    fn on_update_effects(
        &mut self,
        _behavior: &mut MenuBehavior,
        guard: &mut ContainerLockGuard,
        _primary: Option<MobEffectRef>,
        _secondary: Option<MobEffectRef>,
    ) -> bool {
        guard.set_changed(self.listened);
        true
    }
}

/// A menu over `listened` then `other`, one slot each, recording `listened`'s changes.
fn recording_menu(
    listened: &Shared<SimpleContainer>,
    other: &Shared<SimpleContainer>,
) -> (Menu, Arc<SyncMutex<Vec<ContainerId>>>) {
    let changes = Arc::new(SyncMutex::new(Vec::new()));
    let mut builder = MenuBuilder::new(None, 1);
    builder.section(Arc::clone(listened), 1);
    builder.section(Arc::clone(other), 1);
    let menu = builder.build(RecordingKind {
        listened: ContainerId::from_arc(listened),
        changes: Arc::clone(&changes),
    });
    (menu, changes)
}

fn click_slot(menu: &mut Menu, slot: usize, player: &Player) {
    menu.clicked(
        Click::Pickup {
            slot,
            button: MouseButton::Left,
        },
        player,
    );
}

#[test]
fn a_click_reports_each_listened_change_once_even_when_nothing_differs() {
    init_vanilla_registry();
    let world_fixture = fresh_test_world("menu_change_reports");
    let player = TestPlayerBuilder::new(Arc::clone(&world_fixture.world), "Listener", 1).build();
    let listened = SimpleContainer::new(1).into_shared();
    let other = SimpleContainer::new(1).into_shared();
    listened.lock().set_changed();
    let (mut menu, changes) = recording_menu(&listened, &other);
    let listened_id = ContainerId::from_arc(&listened);

    click_slot(&mut menu, 1, &player);
    assert!(
        changes.lock().is_empty(),
        "neither other containers nor changes before the menu existed are reported"
    );

    // An empty-handed click on an empty slot still calls `Slot.setChanged`.
    click_slot(&mut menu, 0, &player);
    assert_eq!(*changes.lock(), [listened_id]);

    *menu.behavior_mut().carried_mut() = ItemStack::new(&vanilla_items::STONE);
    click_slot(&mut menu, 0, &player);
    assert_eq!(*changes.lock(), [listened_id, listened_id]);
}

#[test]
fn a_change_from_outside_the_menu_reaches_it_on_its_next_tick() {
    init_vanilla_registry();
    let world_fixture = fresh_test_world("menu_outside_change_reports");
    let player = TestPlayerBuilder::new(Arc::clone(&world_fixture.world), "Listener", 1).build();
    let listened = SimpleContainer::new(1).into_shared();
    let other = SimpleContainer::new(1).into_shared();
    let (mut first, first_changes) = recording_menu(&listened, &other);
    let (mut second, second_changes) = recording_menu(&listened, &other);

    click_slot(&mut first, 0, &player);
    assert_eq!(first_changes.lock().len(), 1);
    assert!(second_changes.lock().is_empty());

    second.on_tick(&player);
    assert_eq!(*second_changes.lock(), [ContainerId::from_arc(&listened)]);
    second.on_tick(&player);
    assert_eq!(second_changes.lock().len(), 1, "a change is reported once");

    // Like vanilla `SimpleContainer.setItem`, setting a stack reports a change.
    listened
        .lock()
        .set_item(0, ItemStack::new(&vanilla_items::STONE));
    second.on_tick(&player);
    assert_eq!(second_changes.lock().len(), 2);
}

#[test]
fn kind_hooks_report_their_container_changes_before_returning() {
    init_vanilla_registry();
    let world_fixture = fresh_test_world("menu_hook_change_reports");
    let player = TestPlayerBuilder::new(Arc::clone(&world_fixture.world), "Listener", 1).build();
    let listened = SimpleContainer::new(1).into_shared();
    let other = SimpleContainer::new(1).into_shared();
    let (mut menu, changes) = recording_menu(&listened, &other);

    menu.set_item_name("Renamed", &player);
    assert_eq!(changes.lock().len(), 1);
    assert!(menu.click_menu_button(0, &player));
    assert_eq!(changes.lock().len(), 2);
    assert!(menu.update_effects(None, None, &player));
    assert_eq!(changes.lock().len(), 3);
}
