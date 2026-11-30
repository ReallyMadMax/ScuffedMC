//! Saving and loading a bee.

use simdnbt::owned::{NbtCompound, NbtTag};
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::{BlockStateProperties, DoubleBlockHalf};
use steel_registry::vanilla_blocks;
use steel_utils::BlockPos;

use super::super::BeeEntity;
use super::{center, field, init, on_floor, reload, save, shared, spawn_bee, spawn_player};
use crate::entity::{Entity as _, EntityReference, NO_ANGER_END_TIME, NeutralMob};

const ANGER_TICKS: i64 = 400;
const TICKS_WITHOUT_NECTAR: i32 = 1234;
const STAY_OUT_TICKS: i32 = 77;
const CROPS_GROWN: i32 = 3;

#[test]
fn every_bee_field_survives_saving_under_its_vanilla_key() {
    let fixture = field("bee_saving_fields");
    let world = &fixture.world;
    let bee = spawn_bee(world, center(on_floor(0, 0)));
    let player = spawn_player(world, center(on_floor(0, 3)));
    let hive = BlockPos::new(4, 66, 5);
    let flower = BlockPos::new(-3, 64, 2);
    bee.set_hive_pos(hive);
    bee.set_saved_flower_pos(flower);
    bee.set_has_nectar(true);
    bee.set_has_stung(true);
    bee.set_stay_out_of_hive_countdown(STAY_OUT_TICKS);
    {
        let mut state = bee.state.lock();
        // Set after the nectar, which resets this count.
        state.ticks_without_nectar_since_exiting_hive = TICKS_WITHOUT_NECTAR;
        state.num_crops_grown_since_pollination = CROPS_GROWN;
    }
    bee.set_persistent_anger_target(Some(EntityReference::from_entity(&shared(&player))));
    bee.set_time_to_remain_angry(ANGER_TICKS);

    let nbt = save(&bee);
    assert_eq!(
        nbt.get("hive_pos"),
        Some(&NbtTag::IntArray(vec![hive.x(), hive.y(), hive.z()]))
    );
    assert_eq!(
        nbt.get("flower_pos"),
        Some(&NbtTag::IntArray(vec![flower.x(), flower.y(), flower.z()]))
    );
    assert_eq!(nbt.byte("HasNectar"), Some(1));
    assert_eq!(nbt.byte("HasStung"), Some(1));
    assert_eq!(nbt.int("TicksSincePollination"), Some(TICKS_WITHOUT_NECTAR));
    assert_eq!(nbt.int("CannotEnterHiveTicks"), Some(STAY_OUT_TICKS));
    assert_eq!(nbt.int("CropsGrownSincePollination"), Some(CROPS_GROWN));
    assert_eq!(
        nbt.long("anger_end_time"),
        Some(world.game_time() + ANGER_TICKS)
    );
    assert!(nbt.int_array("angry_at").is_some());

    let loaded = reload(world, &nbt);
    assert_eq!(loaded.hive_pos(), Some(hive));
    assert_eq!(loaded.saved_flower_pos(), Some(flower));
    assert!(loaded.has_nectar());
    assert!(loaded.has_stung());
    assert_eq!(
        loaded.ticks_without_nectar_since_exiting_hive(),
        TICKS_WITHOUT_NECTAR
    );
    assert_eq!(loaded.stay_out_of_hive_countdown(), STAY_OUT_TICKS);
    assert_eq!(loaded.crops_grown_since_pollination(), CROPS_GROWN);
    assert!(loaded.is_angry());
    assert_eq!(
        loaded.persistent_anger_target().map(|target| target.uuid()),
        Some(player.uuid())
    );
}

#[test]
fn a_bare_bee_saves_no_hive_or_flower_and_loads_vanilla_defaults() {
    let fixture = field("bee_saving_defaults");
    let world = &fixture.world;
    let bee = spawn_bee(world, center(on_floor(0, 0)));

    let nbt = save(&bee);
    assert!(nbt.get("hive_pos").is_none());
    assert!(nbt.get("flower_pos").is_none());
    assert_eq!(nbt.byte("HasNectar"), Some(0));
    assert_eq!(nbt.byte("HasStung"), Some(0));
    assert_eq!(nbt.long("anger_end_time"), Some(NO_ANGER_END_TIME));

    let loaded = reload(world, &NbtCompound::new());
    assert_eq!(loaded.hive_pos(), None);
    assert_eq!(loaded.saved_flower_pos(), None);
    assert!(!loaded.has_nectar());
    assert!(!loaded.has_stung());
    assert_eq!(loaded.ticks_without_nectar_since_exiting_hive(), 0);
    assert_eq!(loaded.stay_out_of_hive_countdown(), 0);
    assert_eq!(loaded.crops_grown_since_pollination(), 0);
    assert!(!loaded.is_angry());
}

/// Vanilla `attractsBees`: dry `bee_attractive` blocks, and of a sunflower only its top.
#[test]
fn bees_are_drawn_to_dry_flowers_and_sunflower_tops_only() {
    init();
    let half = &BlockStateProperties::DOUBLE_BLOCK_HALF;
    let sunflower = vanilla_blocks::SUNFLOWER.default_state();
    assert!(BeeEntity::attracts_bees(
        sunflower.set_value(half, DoubleBlockHalf::Upper)
    ));
    assert!(!BeeEntity::attracts_bees(
        sunflower.set_value(half, DoubleBlockHalf::Lower)
    ));

    let waterlogged = &BlockStateProperties::WATERLOGGED;
    let propagule = vanilla_blocks::MANGROVE_PROPAGULE.default_state();
    assert!(BeeEntity::attracts_bees(
        propagule.set_value(waterlogged, false)
    ));
    assert!(!BeeEntity::attracts_bees(
        propagule.set_value(waterlogged, true)
    ));

    assert!(BeeEntity::attracts_bees(
        vanilla_blocks::POPPY.default_state()
    ));
    assert!(!BeeEntity::attracts_bees(
        vanilla_blocks::GRASS_BLOCK.default_state()
    ));
}
