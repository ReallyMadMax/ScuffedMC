//! Villager-only vanilla behaviors and sensors, typed on [`VillagerEntity`](super::VillagerEntity).

mod assign_profession_from_job_site;
mod give_gift_to_hero;
mod go_to_potential_job_site;
mod harvest_farmland;
mod look_and_follow_trading_player_sink;
mod poi_competitor_scan;
mod raid_status;
mod reset_profession;
mod secondary_poi_sensor;
mod show_trades_to_player;
#[cfg(test)]
mod test_fixture;
mod trade_with_villager;
mod use_bonemeal;
mod villager_calm_down;
mod villager_make_love;
mod villager_panic_trigger;
mod work_at_composter;
mod work_at_poi;
mod yield_job_site;

pub use assign_profession_from_job_site::AssignProfessionFromJobSite;
pub use give_gift_to_hero::GiveGiftToHero;
pub use go_to_potential_job_site::GoToPotentialJobSite;
pub use harvest_farmland::HarvestFarmland;
pub use look_and_follow_trading_player_sink::LookAndFollowTradingPlayerSink;
pub use poi_competitor_scan::PoiCompetitorScan;
pub use raid_status::{
    CelebrateVillagersSurvivedRaid, ResetRaidStatus, SetRaidStatus, raid_exists_and_active,
    raid_exists_and_not_victory,
};
pub use reset_profession::ResetProfession;
pub use show_trades_to_player::ShowTradesToPlayer;
pub use trade_with_villager::TradeWithVillager;
pub use use_bonemeal::UseBonemeal;
pub use villager_calm_down::VillagerCalmDown;
pub use villager_make_love::VillagerMakeLove;
pub use villager_panic_trigger::VillagerPanicTrigger;
pub use work_at_composter::WorkAtComposter;
pub use work_at_poi::WorkAtPoi;
pub use yield_job_site::YieldJobSite;
