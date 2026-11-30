use std::sync::Arc;

use glam::DVec3;
use simdnbt::borrow::{NbtCompound as NbtCompoundView, read_compound};
use simdnbt::owned::NbtCompound;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::{BlockStateProperties, VaultState};
use steel_registry::item_stack::ItemStack;
use steel_registry::{vanilla_blocks, vanilla_items};
use steel_utils::types::{InteractionHand, UpdateFlags};
use steel_utils::{BlockPos, ChunkPos, Downcast as _};

use std::io::Cursor;

use steel_utils::Identifier;

use super::{VaultBlockEntity, VaultConfig};
use crate::behavior::InventoryAccess;
use crate::block_entity::BlockEntity as _;
use crate::bootstrap::init_globals;
use crate::entity::{Entity as _, next_entity_id};
use crate::player::{Player, ResetReason};
use crate::test_support::{
    TestPlayerBuilder, TestWorld, advance_test_game_time_to, dropped_items, fresh_test_world,
    insert_ready_full_chunk,
};
use crate::world::{LevelReader as _, World};

const POS: BlockPos = BlockPos::new(8, 64, 8);
/// Enough ticks for unlocking, every ejection, and the follow-up state update.
const REWARD_TICKS: i64 = 400;
const KEY_STACK_COUNT: i32 = 2;
const OMINOUS_REWARD: Identifier =
    Identifier::vanilla_static("chests/trial_chambers/reward_ominous");

fn fixture(name: &'static str) -> TestWorld {
    init_globals();
    let fixture = fresh_test_world(name);
    let world = &fixture.world;
    insert_ready_full_chunk(world, ChunkPos::from_block_pos(POS));
    assert!(world.set_block(
        POS,
        vanilla_blocks::VAULT.default_state(),
        UpdateFlags::UPDATE_ALL
    ));
    fixture
}

fn with_vault<R>(world: &World, f: impl FnOnce(&VaultBlockEntity) -> R) -> R {
    let Some(block_entity) = world.get_block_entity(POS) else {
        panic!("vault has no block entity");
    };
    let Some(vault) = block_entity.downcast_ref::<VaultBlockEntity>() else {
        panic!("block entity is not a vault");
    };
    f(vault)
}

fn vault_state(world: &World) -> VaultState {
    world
        .get_block_state(POS)
        .get_value(&BlockStateProperties::VAULT_STATE)
}

fn tick_until(world: &Arc<World>, end: i64) {
    while world.game_time() < end {
        advance_test_game_time_to(world, world.game_time() + 1);
        with_vault(world, |vault| vault.tick(world));
    }
}

fn nearby_player(world: &Arc<World>) -> Arc<Player> {
    let player = TestPlayerBuilder::new(Arc::clone(world), "Raider", next_entity_id()).build();
    assert!(
        player
            .try_set_position(DVec3::new(
                f64::from(POS.x()) + 2.5,
                f64::from(POS.y()),
                f64::from(POS.z()) + 0.5
            ))
            .is_ok()
    );
    assert!(world.add_player(Arc::clone(&player), ResetReason::InitialJoin));
    player
}

fn insert_held(world: &Arc<World>, player: &Player) {
    let inv = InventoryAccess::new(Arc::clone(&player.inventory), InteractionHand::MainHand);
    with_vault(world, |vault| {
        vault.try_insert_key(world, POS, world.get_block_state(POS), player, &inv);
    });
}

fn held_count(player: &Player) -> i32 {
    player.inventory.lock().get_selected_item().count()
}

#[test]
fn a_nearby_player_activates_the_vault_and_it_shows_a_reward() {
    let fixture = fixture("vault_activation");
    let world = &fixture.world;
    tick_until(world, world.game_time() + 1);
    assert_eq!(vault_state(world), VaultState::Inactive);

    let _player = nearby_player(world);
    tick_until(world, world.game_time() + REWARD_TICKS / 10);

    assert_eq!(vault_state(world), VaultState::Active);
    assert!(!with_vault(world, VaultBlockEntity::display_item).is_empty());
}

#[test]
fn a_trial_key_unlocks_one_reward_per_player() {
    let fixture = fixture("vault_reward");
    let world = &fixture.world;
    let player = nearby_player(world);
    tick_until(world, world.game_time() + REWARD_TICKS / 10);
    assert_eq!(vault_state(world), VaultState::Active);

    player
        .inventory
        .lock()
        .set_selected_item(ItemStack::new(&vanilla_items::STONE));
    insert_held(world, &player);
    assert_eq!(held_count(&player), 1, "a wrong item is not consumed");

    player
        .inventory
        .lock()
        .set_selected_item(ItemStack::with_count(
            &vanilla_items::TRIAL_KEY,
            KEY_STACK_COUNT,
        ));
    insert_held(world, &player);
    assert_eq!(held_count(&player), KEY_STACK_COUNT - 1);
    assert_eq!(vault_state(world), VaultState::Unlocking);

    tick_until(world, world.game_time() + REWARD_TICKS);
    assert!(!dropped_items(world, POS.above().get_center()).is_empty());
    assert_eq!(
        vault_state(world),
        VaultState::Inactive,
        "a rewarded player no longer keeps the vault active"
    );

    insert_held(world, &player);
    assert_eq!(
        held_count(&player),
        KEY_STACK_COUNT - 1,
        "an inactive vault ignores keys"
    );
}

#[test]
fn config_round_trips_and_omits_defaults() {
    let fixture = fixture("vault_nbt");
    let world = &fixture.world;
    let mut saved = NbtCompound::new();
    with_vault(world, |vault| vault.save_additional(&mut saved));
    let Some(config) = saved.compound("config") else {
        panic!("vault always saves its config");
    };
    assert_eq!(
        config
            .keys()
            .map(|key| key.to_str().into_owned())
            .collect::<Vec<_>>(),
        ["key_item"],
        "only the key item differs from vanilla's omitted defaults"
    );

    let ominous = VaultConfig {
        loot_table: OMINOUS_REWARD,
        key_item: ItemStack::new(&vanilla_items::OMINOUS_TRIAL_KEY),
        ..VaultConfig::default()
    };
    with_vault(world, |vault| vault.set_config(ominous));
    let mut ominous_saved = NbtCompound::new();
    with_vault(world, |vault| vault.save_additional(&mut ominous_saved));
    let Some(config) = ominous_saved.compound("config") else {
        panic!("vault always saves its config");
    };
    let mut bytes = Vec::new();
    config.write(&mut bytes);
    let mut cursor = Cursor::new(bytes.as_slice());
    let Ok(borrowed) = read_compound(&mut cursor) else {
        panic!("saved config should parse");
    };
    let view: NbtCompoundView<'_, '_> = (&borrowed).into();
    let Some(loaded) = VaultConfig::load(&view) else {
        panic!("saved config should load");
    };
    assert_eq!(loaded.loot_table, OMINOUS_REWARD);
    assert!(loaded.key_item.is(&vanilla_items::OMINOUS_TRIAL_KEY));
}
