//! Hostile entity implementations.
//!
//! Those mobs are aggressive creatures that attack players on sight.

/// Hostile blaze entity module.
pub mod blaze;
/// Vanilla `Breeze`.
pub mod breeze;
/// Hostile creaking entity module.
pub mod creaking;
/// Hostile creeper entity module.
pub mod creeper;
/// Hostile slime and magma cube entity module.
pub mod cube_mobs;
/// Hostile enderman entity module.
pub mod enderman;
/// Hostile endermite entity module.
pub mod endermite;
/// Vanilla `Ghast`.
pub mod ghast;
/// Vanilla `Giant`.
pub mod giant;
/// Hostile guardian and elder guardian entity module.
pub mod guardian;
/// Vanilla `Hoglin`.
pub mod hoglin;
/// Hostile illager entity module.
pub mod illager;
/// Hostile phantom entity module.
pub mod phantom;
/// Vanilla `Piglin` and `PiglinBrute`.
pub mod piglin;
/// Hostile ravager entity module.
pub mod ravager;
/// Hostile shulker entity module.
pub mod shulker;
/// Hostile silverfish entity module.
pub mod silverfish;
/// Hostile skeleton entity module.
pub mod skeleton;
/// Hostile spider entity module.
pub mod spider;
/// Hostile vex entity module.
pub mod vex;
/// Vanilla `Warden`.
pub mod warden;
/// Hostile witch entity module.
pub mod witch;
/// Vanilla `Zoglin`.
pub mod zoglin;
/// Hostile zombie entity module.
pub mod zombie;
pub use blaze::BlazeEntity;
pub use breeze::BreezeEntity;
pub use creaking::CreakingEntity;
pub use creeper::CreeperEntity;
pub use cube_mobs::{MagmaCubeEntity, SlimeEntity, SulfurCubeEntity};
pub use enderman::EndermanEntity;
pub use endermite::EndermiteEntity;
pub use ghast::GhastEntity;
pub use giant::GiantEntity;
pub use guardian::{ElderGuardianEntity, GuardianEntity};
pub use hoglin::HoglinEntity;
pub use illager::{EvokerEntity, IllusionerEntity, PillagerEntity, VindicatorEntity};
pub use phantom::PhantomEntity;
pub use piglin::{PiglinAi, PiglinBruteEntity, PiglinEntity};
pub use ravager::RavagerEntity;
pub use shulker::ShulkerEntity;
pub use silverfish::SilverfishEntity;
pub use skeleton::{
    BoggedEntity, ParchedEntity, SkeletonEntity, StrayEntity, WitherSkeletonEntity,
};
pub use spider::{CaveSpiderEntity, SpiderEntity};
pub use vex::VexEntity;
pub use warden::WardenEntity;
pub use witch::WitchEntity;
pub use zoglin::ZoglinEntity;
pub use zombie::{
    DrownedEntity, HuskEntity, ZombieEntity, ZombieVillagerEntity, ZombifiedPiglinEntity,
};
