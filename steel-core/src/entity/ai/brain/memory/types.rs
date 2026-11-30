//! Vanilla `MemoryModuleType` entries, named and identified as in vanilla.
//!
//! Only the memories used by ported brains are defined; later brains add theirs here.

use glam::DVec3;
use steel_utils::{BlockPos, DowncastType, DowncastTypeKey, GlobalPos, Identifier};
use uuid::Uuid;

use super::codec::MemoryCodec;
use super::entities::{
    ItemEntityHandle, LivingEntityHandle, LivingEntityList, PlayerHandle, PlayerList, UuidList,
};
use super::global_pos_list::GlobalPosList;
use super::global_pos_set::GlobalPosSet;
use super::module_type::MemoryModuleType;
use super::nearest_visible::NearestVisibleLivingEntities;
use super::value::MemoryValue;
use super::walk_target::WalkTarget;
use crate::entity::ai::brain::behavior::PositionTracker;
use crate::entity::ai::path::Path;
use crate::entity::damage::RecentDamageSource;

pub static NEAREST_LIVING_ENTITIES: MemoryModuleType<LivingEntityList> =
    MemoryModuleType::new(Identifier::vanilla_static("mobs"));
pub static NEAREST_VISIBLE_LIVING_ENTITIES: MemoryModuleType<NearestVisibleLivingEntities> =
    MemoryModuleType::new(Identifier::vanilla_static("visible_mobs"));
pub static NEAREST_PLAYERS: MemoryModuleType<PlayerList> =
    MemoryModuleType::new(Identifier::vanilla_static("nearest_players"));
pub static NEAREST_VISIBLE_PLAYER: MemoryModuleType<PlayerHandle> =
    MemoryModuleType::new(Identifier::vanilla_static("nearest_visible_player"));
/// Vanilla `MemoryModuleType<AgeableMob>`; the handle holds the adult.
pub static NEAREST_VISIBLE_ADULT: MemoryModuleType<LivingEntityHandle> =
    MemoryModuleType::new(Identifier::vanilla_static("nearest_visible_adult"));
pub static NEAREST_VISIBLE_ATTACKABLE_PLAYER: MemoryModuleType<PlayerHandle> =
    MemoryModuleType::new(Identifier::vanilla_static(
        "nearest_visible_targetable_player",
    ));
pub static NEAREST_VISIBLE_ATTACKABLE_PLAYERS: MemoryModuleType<PlayerList> = MemoryModuleType::new(
    Identifier::vanilla_static("nearest_visible_targetable_players"),
);
pub static WALK_TARGET: MemoryModuleType<WalkTarget> =
    MemoryModuleType::new(Identifier::vanilla_static("walk_target"));
pub static LOOK_TARGET: MemoryModuleType<PositionTracker> =
    MemoryModuleType::new(Identifier::vanilla_static("look_target"));
pub static ATTACK_TARGET: MemoryModuleType<LivingEntityHandle> =
    MemoryModuleType::new(Identifier::vanilla_static("attack_target"));
pub static ATTACK_COOLING_DOWN: MemoryModuleType<bool> =
    MemoryModuleType::new(Identifier::vanilla_static("attack_cooling_down"));
/// Steel navigation owns its live path, so this holds a snapshot of the path a
/// behavior handed to navigation rather than vanilla's shared instance.
pub static PATH: MemoryModuleType<Path> = MemoryModuleType::new(Identifier::vanilla_static("path"));
pub static CANT_REACH_WALK_TARGET_SINCE: MemoryModuleType<i64> =
    MemoryModuleType::new(Identifier::vanilla_static("cant_reach_walk_target_since"));
pub static IS_PANICKING: MemoryModuleType<bool> = MemoryModuleType::serializable(
    Identifier::vanilla_static("is_panicking"),
    MemoryCodec::BOOL,
);
pub static ANGRY_AT: MemoryModuleType<Uuid> =
    MemoryModuleType::serializable(Identifier::vanilla_static("angry_at"), MemoryCodec::UUID);
/// Vanilla `MemoryModuleType<AgeableMob>`; the handle holds the breeding partner.
pub static BREED_TARGET: MemoryModuleType<LivingEntityHandle> =
    MemoryModuleType::new(Identifier::vanilla_static("breed_target"));
pub static HURT_BY: MemoryModuleType<RecentDamageSource> =
    MemoryModuleType::new(Identifier::vanilla_static("hurt_by"));
pub static HURT_BY_ENTITY: MemoryModuleType<LivingEntityHandle> =
    MemoryModuleType::new(Identifier::vanilla_static("hurt_by_entity"));
pub static NEAREST_ATTACKABLE: MemoryModuleType<LivingEntityHandle> =
    MemoryModuleType::new(Identifier::vanilla_static("nearest_attackable"));
pub static PLAY_DEAD_TICKS: MemoryModuleType<i32> = MemoryModuleType::serializable(
    Identifier::vanilla_static("play_dead_ticks"),
    MemoryCodec::INT,
);
pub static HAS_HUNTING_COOLDOWN: MemoryModuleType<bool> = MemoryModuleType::serializable(
    Identifier::vanilla_static("has_hunting_cooldown"),
    MemoryCodec::BOOL,
);
pub static TEMPTING_PLAYER: MemoryModuleType<PlayerHandle> =
    MemoryModuleType::new(Identifier::vanilla_static("tempting_player"));
pub static TEMPTATION_COOLDOWN_TICKS: MemoryModuleType<i32> = MemoryModuleType::serializable(
    Identifier::vanilla_static("temptation_cooldown_ticks"),
    MemoryCodec::INT,
);
pub static LONG_JUMP_COOLDOWN_TICKS: MemoryModuleType<i32> = MemoryModuleType::serializable(
    Identifier::vanilla_static("long_jump_cooling_down"),
    MemoryCodec::INT,
);
pub static LONG_JUMP_MID_JUMP: MemoryModuleType<bool> =
    MemoryModuleType::new(Identifier::vanilla_static("long_jump_mid_jump"));
pub static IS_IN_WATER: MemoryModuleType<()> =
    MemoryModuleType::serializable(Identifier::vanilla_static("is_in_water"), MemoryCodec::UNIT);
pub static IS_PREGNANT: MemoryModuleType<()> =
    MemoryModuleType::serializable(Identifier::vanilla_static("is_pregnant"), MemoryCodec::UNIT);
pub static UNREACHABLE_TONGUE_TARGETS: MemoryModuleType<UuidList> =
    MemoryModuleType::new(Identifier::vanilla_static("unreachable_tongue_targets"));
pub static SNIFF_COOLDOWN: MemoryModuleType<()> = MemoryModuleType::serializable(
    Identifier::vanilla_static("sniff_cooldown"),
    MemoryCodec::UNIT,
);
pub static GAZE_COOLDOWN_TICKS: MemoryModuleType<i32> = MemoryModuleType::serializable(
    Identifier::vanilla_static("gaze_cooldown_ticks"),
    MemoryCodec::INT,
);
pub static DOORS_TO_CLOSE: MemoryModuleType<GlobalPosSet> =
    MemoryModuleType::new(Identifier::vanilla_static("doors_to_close"));
pub static VISITED_BLOCK_POSITIONS: MemoryModuleType<GlobalPosSet> = MemoryModuleType::serializable(
    Identifier::vanilla_static("visited_block_positions"),
    MemoryCodec::GLOBAL_POS_SET,
);
pub static UNREACHABLE_TRANSPORT_BLOCK_POSITIONS: MemoryModuleType<GlobalPosSet> =
    MemoryModuleType::serializable(
        Identifier::vanilla_static("unreachable_transport_block_positions"),
        MemoryCodec::GLOBAL_POS_SET,
    );
pub static TRANSPORT_ITEMS_COOLDOWN_TICKS: MemoryModuleType<i32> =
    MemoryModuleType::new(Identifier::vanilla_static("transport_items_cooldown_ticks"));
pub static SNIFFER_EXPLORED_POSITIONS: MemoryModuleType<GlobalPosList> =
    MemoryModuleType::serializable(
        Identifier::vanilla_static("sniffer_explored_positions"),
        MemoryCodec::GLOBAL_POS_LIST,
    );
pub static SNIFFER_SNIFFING_TARGET: MemoryModuleType<BlockPos> =
    MemoryModuleType::new(Identifier::vanilla_static("sniffer_sniffing_target"));
pub static SNIFFER_DIGGING: MemoryModuleType<bool> =
    MemoryModuleType::new(Identifier::vanilla_static("sniffer_digging"));
pub static SNIFFER_HAPPY: MemoryModuleType<bool> =
    MemoryModuleType::new(Identifier::vanilla_static("sniffer_happy"));
pub static DANGER_DETECTED_RECENTLY: MemoryModuleType<bool> = MemoryModuleType::serializable(
    Identifier::vanilla_static("danger_detected_recently"),
    MemoryCodec::BOOL,
);
pub static RAM_COOLDOWN_TICKS: MemoryModuleType<i32> = MemoryModuleType::serializable(
    Identifier::vanilla_static("ram_cooldown_ticks"),
    MemoryCodec::INT,
);
pub static RAM_TARGET: MemoryModuleType<DVec3> =
    MemoryModuleType::new(Identifier::vanilla_static("ram_target"));
pub static NEAREST_VISIBLE_WANTED_ITEM: MemoryModuleType<ItemEntityHandle> =
    MemoryModuleType::new(Identifier::vanilla_static("nearest_visible_wanted_item"));
pub static LIKED_PLAYER: MemoryModuleType<Uuid> = MemoryModuleType::serializable(
    Identifier::vanilla_static("liked_player"),
    MemoryCodec::UUID,
);
pub static LIKED_NOTEBLOCK_POSITION: MemoryModuleType<GlobalPos> = MemoryModuleType::serializable(
    Identifier::vanilla_static("liked_noteblock"),
    MemoryCodec::GLOBAL_POS,
);
pub static LIKED_NOTEBLOCK_COOLDOWN_TICKS: MemoryModuleType<i32> = MemoryModuleType::serializable(
    Identifier::vanilla_static("liked_noteblock_cooldown_ticks"),
    MemoryCodec::INT,
);
pub static ITEM_PICKUP_COOLDOWN_TICKS: MemoryModuleType<i32> = MemoryModuleType::serializable(
    Identifier::vanilla_static("item_pickup_cooldown_ticks"),
    MemoryCodec::INT,
);
pub static CHARGE_COOLDOWN_TICKS: MemoryModuleType<i32> = MemoryModuleType::serializable(
    Identifier::vanilla_static("charge_cooldown_ticks"),
    MemoryCodec::INT,
);
pub static ATTACK_TARGET_COOLDOWN: MemoryModuleType<i32> = MemoryModuleType::serializable(
    Identifier::vanilla_static("attack_target_cooldown"),
    MemoryCodec::INT,
);
pub static HOME: MemoryModuleType<GlobalPos> =
    MemoryModuleType::serializable(Identifier::vanilla_static("home"), MemoryCodec::GLOBAL_POS);
pub static JOB_SITE: MemoryModuleType<GlobalPos> = MemoryModuleType::serializable(
    Identifier::vanilla_static("job_site"),
    MemoryCodec::GLOBAL_POS,
);
pub static POTENTIAL_JOB_SITE: MemoryModuleType<GlobalPos> = MemoryModuleType::serializable(
    Identifier::vanilla_static("potential_job_site"),
    MemoryCodec::GLOBAL_POS,
);
pub static MEETING_POINT: MemoryModuleType<GlobalPos> = MemoryModuleType::serializable(
    Identifier::vanilla_static("meeting_point"),
    MemoryCodec::GLOBAL_POS,
);
pub static SECONDARY_JOB_SITE: MemoryModuleType<GlobalPosList> =
    MemoryModuleType::new(Identifier::vanilla_static("secondary_job_site"));
pub static INTERACTION_TARGET: MemoryModuleType<LivingEntityHandle> =
    MemoryModuleType::new(Identifier::vanilla_static("interaction_target"));
pub static VISIBLE_VILLAGER_BABIES: MemoryModuleType<LivingEntityList> =
    MemoryModuleType::new(Identifier::vanilla_static("visible_villager_babies"));
pub static NEAREST_HOSTILE: MemoryModuleType<LivingEntityHandle> =
    MemoryModuleType::new(Identifier::vanilla_static("nearest_hostile"));
pub static NEAREST_BED: MemoryModuleType<BlockPos> =
    MemoryModuleType::new(Identifier::vanilla_static("nearest_bed"));
pub static HIDING_PLACE: MemoryModuleType<GlobalPos> =
    MemoryModuleType::new(Identifier::vanilla_static("hiding_place"));
pub static HEARD_BELL_TIME: MemoryModuleType<i64> =
    MemoryModuleType::new(Identifier::vanilla_static("heard_bell_time"));
pub static GOLEM_DETECTED_RECENTLY: MemoryModuleType<bool> = MemoryModuleType::serializable(
    Identifier::vanilla_static("golem_detected_recently"),
    MemoryCodec::BOOL,
);
pub static LAST_SLEPT: MemoryModuleType<i64> =
    MemoryModuleType::serializable(Identifier::vanilla_static("last_slept"), MemoryCodec::LONG);
pub static LAST_WOKEN: MemoryModuleType<i64> =
    MemoryModuleType::serializable(Identifier::vanilla_static("last_woken"), MemoryCodec::LONG);
pub static LAST_WORKED_AT_POI: MemoryModuleType<i64> = MemoryModuleType::serializable(
    Identifier::vanilla_static("last_worked_at_poi"),
    MemoryCodec::LONG,
);

/// Vanilla `MemoryModuleType<Mob>`; the handle holds the nemesis.
pub static NEAREST_VISIBLE_NEMESIS: MemoryModuleType<LivingEntityHandle> =
    MemoryModuleType::new(Identifier::vanilla_static("nearest_visible_nemesis"));
pub static ROAR_TARGET: MemoryModuleType<LivingEntityHandle> =
    MemoryModuleType::new(Identifier::vanilla_static("roar_target"));
pub static DISTURBANCE_LOCATION: MemoryModuleType<BlockPos> =
    MemoryModuleType::new(Identifier::vanilla_static("disturbance_location"));
pub static RECENT_PROJECTILE: MemoryModuleType<()> = MemoryModuleType::serializable(
    Identifier::vanilla_static("recent_projectile"),
    MemoryCodec::UNIT,
);
pub static IS_SNIFFING: MemoryModuleType<()> =
    MemoryModuleType::serializable(Identifier::vanilla_static("is_sniffing"), MemoryCodec::UNIT);
pub static IS_EMERGING: MemoryModuleType<()> =
    MemoryModuleType::serializable(Identifier::vanilla_static("is_emerging"), MemoryCodec::UNIT);
pub static ROAR_SOUND_DELAY: MemoryModuleType<()> = MemoryModuleType::serializable(
    Identifier::vanilla_static("roar_sound_delay"),
    MemoryCodec::UNIT,
);
pub static DIG_COOLDOWN: MemoryModuleType<()> = MemoryModuleType::serializable(
    Identifier::vanilla_static("dig_cooldown"),
    MemoryCodec::UNIT,
);
pub static ROAR_SOUND_COOLDOWN: MemoryModuleType<()> = MemoryModuleType::serializable(
    Identifier::vanilla_static("roar_sound_cooldown"),
    MemoryCodec::UNIT,
);
pub static TOUCH_COOLDOWN: MemoryModuleType<()> = MemoryModuleType::serializable(
    Identifier::vanilla_static("touch_cooldown"),
    MemoryCodec::UNIT,
);
pub static VIBRATION_COOLDOWN: MemoryModuleType<()> = MemoryModuleType::serializable(
    Identifier::vanilla_static("vibration_cooldown"),
    MemoryCodec::UNIT,
);
pub static SONIC_BOOM_COOLDOWN: MemoryModuleType<()> = MemoryModuleType::serializable(
    Identifier::vanilla_static("sonic_boom_cooldown"),
    MemoryCodec::UNIT,
);
pub static SONIC_BOOM_SOUND_COOLDOWN: MemoryModuleType<()> = MemoryModuleType::serializable(
    Identifier::vanilla_static("sonic_boom_sound_cooldown"),
    MemoryCodec::UNIT,
);
pub static SONIC_BOOM_SOUND_DELAY: MemoryModuleType<()> = MemoryModuleType::serializable(
    Identifier::vanilla_static("sonic_boom_sound_delay"),
    MemoryCodec::UNIT,
);

pub static BREEZE_JUMP_COOLDOWN: MemoryModuleType<()> = MemoryModuleType::serializable(
    Identifier::vanilla_static("breeze_jump_cooldown"),
    MemoryCodec::UNIT,
);
pub static BREEZE_SHOOT: MemoryModuleType<()> = MemoryModuleType::serializable(
    Identifier::vanilla_static("breeze_shoot"),
    MemoryCodec::UNIT,
);
pub static BREEZE_SHOOT_CHARGING: MemoryModuleType<()> = MemoryModuleType::serializable(
    Identifier::vanilla_static("breeze_shoot_charging"),
    MemoryCodec::UNIT,
);
pub static BREEZE_SHOOT_RECOVERING: MemoryModuleType<()> = MemoryModuleType::serializable(
    Identifier::vanilla_static("breeze_shoot_recover"),
    MemoryCodec::UNIT,
);
pub static BREEZE_SHOOT_COOLDOWN: MemoryModuleType<()> = MemoryModuleType::serializable(
    Identifier::vanilla_static("breeze_shoot_cooldown"),
    MemoryCodec::UNIT,
);
pub static BREEZE_JUMP_INHALING: MemoryModuleType<()> = MemoryModuleType::serializable(
    Identifier::vanilla_static("breeze_jump_inhaling"),
    MemoryCodec::UNIT,
);
pub static BREEZE_JUMP_TARGET: MemoryModuleType<BlockPos> = MemoryModuleType::serializable(
    Identifier::vanilla_static("breeze_jump_target"),
    MemoryCodec::BLOCK_POS,
);
pub static BREEZE_LEAVING_WATER: MemoryModuleType<()> = MemoryModuleType::serializable(
    Identifier::vanilla_static("breeze_leaving_water"),
    MemoryCodec::UNIT,
);

pub static AVOID_TARGET: MemoryModuleType<LivingEntityHandle> =
    MemoryModuleType::new(Identifier::vanilla_static("avoid_target"));
pub static PACIFIED: MemoryModuleType<bool> =
    MemoryModuleType::new(Identifier::vanilla_static("pacified"));
pub static NEAREST_REPELLENT: MemoryModuleType<BlockPos> =
    MemoryModuleType::new(Identifier::vanilla_static("nearest_repellent"));
/// Vanilla `MemoryModuleType<AbstractPiglin>`.
pub static NEAREST_VISIBLE_ADULT_PIGLIN: MemoryModuleType<LivingEntityHandle> =
    MemoryModuleType::new(Identifier::vanilla_static("nearest_visible_adult_piglin"));
/// Vanilla `MemoryModuleType<List<Hoglin>>`.
pub static NEAREST_VISIBLE_ADULT_HOGLINS: MemoryModuleType<LivingEntityList> =
    MemoryModuleType::new(Identifier::vanilla_static("nearest_visible_adult_hoglins"));
pub static VISIBLE_ADULT_PIGLIN_COUNT: MemoryModuleType<i32> =
    MemoryModuleType::new(Identifier::vanilla_static("visible_adult_piglin_count"));
pub static VISIBLE_ADULT_HOGLIN_COUNT: MemoryModuleType<i32> =
    MemoryModuleType::new(Identifier::vanilla_static("visible_adult_hoglin_count"));

pub static UNIVERSAL_ANGER: MemoryModuleType<bool> = MemoryModuleType::serializable(
    Identifier::vanilla_static("universal_anger"),
    MemoryCodec::BOOL,
);
pub static ADMIRING_ITEM: MemoryModuleType<bool> = MemoryModuleType::serializable(
    Identifier::vanilla_static("admiring_item"),
    MemoryCodec::BOOL,
);
pub static TIME_TRYING_TO_REACH_ADMIRE_ITEM: MemoryModuleType<i32> = MemoryModuleType::new(
    Identifier::vanilla_static("time_trying_to_reach_admire_item"),
);
pub static DISABLE_WALK_TO_ADMIRE_ITEM: MemoryModuleType<bool> =
    MemoryModuleType::new(Identifier::vanilla_static("disable_walk_to_admire_item"));
pub static ADMIRING_DISABLED: MemoryModuleType<bool> = MemoryModuleType::serializable(
    Identifier::vanilla_static("admiring_disabled"),
    MemoryCodec::BOOL,
);
pub static HUNTED_RECENTLY: MemoryModuleType<bool> = MemoryModuleType::serializable(
    Identifier::vanilla_static("hunted_recently"),
    MemoryCodec::BOOL,
);
pub static CELEBRATE_LOCATION: MemoryModuleType<BlockPos> =
    MemoryModuleType::new(Identifier::vanilla_static("celebrate_location"));
pub static DANCING: MemoryModuleType<bool> =
    MemoryModuleType::new(Identifier::vanilla_static("dancing"));
/// Vanilla `MemoryModuleType<Hoglin>`.
pub static NEAREST_VISIBLE_HUNTABLE_HOGLIN: MemoryModuleType<LivingEntityHandle> =
    MemoryModuleType::new(Identifier::vanilla_static(
        "nearest_visible_huntable_hoglin",
    ));
/// Vanilla `MemoryModuleType<Hoglin>`.
pub static NEAREST_VISIBLE_BABY_HOGLIN: MemoryModuleType<LivingEntityHandle> =
    MemoryModuleType::new(Identifier::vanilla_static("nearest_visible_baby_hoglin"));
pub static NEAREST_TARGETABLE_PLAYER_NOT_WEARING_GOLD: MemoryModuleType<PlayerHandle> =
    MemoryModuleType::new(Identifier::vanilla_static(
        "nearest_targetable_player_not_wearing_gold",
    ));
/// Vanilla `MemoryModuleType<List<AbstractPiglin>>`.
pub static NEARBY_ADULT_PIGLINS: MemoryModuleType<LivingEntityList> =
    MemoryModuleType::new(Identifier::vanilla_static("nearby_adult_piglins"));
/// Vanilla `MemoryModuleType<List<AbstractPiglin>>`.
pub static NEAREST_VISIBLE_ADULT_PIGLINS: MemoryModuleType<LivingEntityList> =
    MemoryModuleType::new(Identifier::vanilla_static("nearest_visible_adult_piglins"));
pub static NEAREST_VISIBLE_ZOMBIFIED: MemoryModuleType<LivingEntityHandle> =
    MemoryModuleType::new(Identifier::vanilla_static("nearest_visible_zombified"));
pub static NEAREST_PLAYER_HOLDING_WANTED_ITEM: MemoryModuleType<PlayerHandle> =
    MemoryModuleType::new(Identifier::vanilla_static(
        "nearest_player_holding_wanted_item",
    ));
pub static ATE_RECENTLY: MemoryModuleType<bool> =
    MemoryModuleType::new(Identifier::vanilla_static("ate_recently"));
/// Vanilla `MemoryModuleType<Entity>`; the handle holds the vehicle.
pub static RIDE_TARGET: MemoryModuleType<LivingEntityHandle> =
    MemoryModuleType::new(Identifier::vanilla_static("ride_target"));
pub static SPEAR_FLEEING_TIME: MemoryModuleType<i32> =
    MemoryModuleType::new(Identifier::vanilla_static("spear_fleeing_time"));
pub static SPEAR_FLEEING_POSITION: MemoryModuleType<DVec3> =
    MemoryModuleType::new(Identifier::vanilla_static("spear_fleeing_position"));
pub static SPEAR_CHARGE_POSITION: MemoryModuleType<DVec3> =
    MemoryModuleType::new(Identifier::vanilla_static("spear_charge_position"));
pub static SPEAR_ENGAGE_TIME: MemoryModuleType<i32> =
    MemoryModuleType::new(Identifier::vanilla_static("spear_engage_time"));
pub static SPEAR_STATUS: MemoryModuleType<SpearStatus> =
    MemoryModuleType::new(Identifier::vanilla_static("spear_status"));

/// Vanilla `SpearAttack.SpearStatus`: the phase of a brain spear attack.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpearStatus {
    /// Closing in.
    Approach,
    /// Charging with the spear raised.
    Charging,
    /// Backing off after a charge.
    Retreat,
}

// SAFETY: The owner-scoped type key uniquely identifies SpearStatus.
unsafe impl DowncastType for SpearStatus {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:brain_memory/spear_status");
}

impl MemoryValue for SpearStatus {}

// SAFETY: The owner-scoped type key uniquely identifies Path.
unsafe impl DowncastType for Path {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/ai/path");
}

impl MemoryValue for Path {}

// SAFETY: The owner-scoped type key uniquely identifies RecentDamageSource.
unsafe impl DowncastType for RecentDamageSource {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/damage/recent_source");
}

impl MemoryValue for RecentDamageSource {}
