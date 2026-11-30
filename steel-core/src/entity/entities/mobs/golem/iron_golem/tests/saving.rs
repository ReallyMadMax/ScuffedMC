//! Saving and loading an iron golem.

use std::io::Cursor;
use std::sync::Arc;

use glam::DVec3;
use simdnbt::borrow::read_compound as read_borrowed_compound;
use simdnbt::owned::NbtCompound;
use steel_registry::vanilla_entities;

use super::super::IronGolemEntity;
use super::{field, is_target, on_floor, shared, spawn_golem, spawn_player};
use crate::entity::{Entity, EntityReference, LivingEntity, Mob, NO_ANGER_END_TIME, NeutralMob};
use crate::world::World;

const ANGER_TICKS: i64 = 600;
const LEGACY_ANGER_TIME: i32 = 300;

fn reload(world: &Arc<World>, nbt: &NbtCompound) -> IronGolemEntity {
    let mut bytes = Vec::new();
    nbt.write(&mut bytes);
    let borrowed = read_borrowed_compound(&mut Cursor::new(&bytes))
        .unwrap_or_else(|error| panic!("test nbt should reborrow: {error}"));
    let loaded = IronGolemEntity::new(
        &vanilla_entities::IRON_GOLEM,
        2,
        DVec3::ZERO,
        Arc::downgrade(world),
    );
    loaded.load_persistent_living_data((&borrowed).into());
    loaded.load_additional((&borrowed).into());
    loaded
}

fn save(golem: &IronGolemEntity) -> NbtCompound {
    let mut nbt = NbtCompound::new();
    golem.save_persistent_living_data(&mut nbt);
    golem.save_additional(&mut nbt);
    nbt
}

#[test]
fn the_grudge_survives_saving_and_retargets_a_loaded_target() {
    let fixture = field("iron_golem_saving_grudge");
    let world = &fixture.world;
    let golem = spawn_golem(world, on_floor(8.5, 8.5));
    let player = spawn_player(world, on_floor(8.5, 11.5));
    golem.set_persistent_anger_target(Some(EntityReference::from_entity(&shared(&player))));
    golem.set_time_to_remain_angry(ANGER_TICKS);

    let nbt = save(&golem);
    assert_eq!(
        nbt.long("anger_end_time"),
        Some(world.game_time() + ANGER_TICKS)
    );
    assert!(nbt.int_array("angry_at").is_some());

    let loaded = reload(world, &nbt);
    assert_eq!(
        loaded.persistent_anger_end_time(),
        world.game_time() + ANGER_TICKS
    );
    assert!(loaded.is_angry());
    assert_eq!(
        loaded.persistent_anger_target().map(|target| target.uuid()),
        Some(player.uuid())
    );
    assert!(
        is_target(&loaded, player.as_ref()),
        "a loaded grudge whose target is around targets it again"
    );
}

#[test]
fn being_player_built_survives_saving_and_keeps_players_safe() {
    let fixture = field("iron_golem_saving_player_built");
    let world = &fixture.world;
    let golem = spawn_golem(world, on_floor(8.5, 8.5));
    let player = spawn_player(world, on_floor(8.5, 11.5));
    golem.set_player_created(true);
    golem.set_persistent_anger_target(Some(EntityReference::from_entity(&shared(&player))));
    golem.set_time_to_remain_angry(ANGER_TICKS);

    let nbt = save(&golem);
    assert_eq!(nbt.byte("PlayerCreated"), Some(1));

    let loaded = reload(world, &nbt);
    assert!(loaded.is_player_created());
    assert!(
        loaded.target().is_none(),
        "a player-built golem cannot target the player it is angry at"
    );
}

#[test]
fn a_calm_golem_saves_no_grudge() {
    let fixture = field("iron_golem_saving_calm");
    let world = &fixture.world;
    let golem = spawn_golem(world, on_floor(8.5, 8.5));

    let nbt = save(&golem);
    assert_eq!(nbt.byte("PlayerCreated"), Some(0));
    assert_eq!(nbt.long("anger_end_time"), Some(NO_ANGER_END_TIME));
    assert!(nbt.int_array("angry_at").is_none());

    let loaded = reload(world, &nbt);
    assert!(!loaded.is_player_created());
    assert!(!loaded.is_angry());
    assert!(loaded.persistent_anger_target().is_none());
    assert!(loaded.target().is_none());
}

#[test]
fn an_older_save_keeps_its_remaining_anger_time() {
    let fixture = field("iron_golem_saving_legacy");
    let world = &fixture.world;
    let mut nbt = NbtCompound::new();
    nbt.insert("AngerTime", LEGACY_ANGER_TIME);

    let loaded = reload(world, &nbt);
    assert_eq!(
        loaded.persistent_anger_end_time(),
        world.game_time() + i64::from(LEGACY_ANGER_TIME)
    );
    assert!(loaded.is_angry());
}
