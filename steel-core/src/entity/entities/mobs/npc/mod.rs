//! Villagers and wandering traders (vanilla `net.minecraft.world.entity.npc`).

mod abstract_villager;
pub(crate) mod villager;
mod wandering_trader;

pub(crate) use abstract_villager::{AbstractVillager, AbstractVillagerBase, refresh_trading_menu};
pub use villager::VillagerEntity;
pub use wandering_trader::{WanderingTraderData, WanderingTraderEntity, WanderingTraderSpawner};
