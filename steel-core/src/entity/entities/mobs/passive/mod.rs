//! Passive entity implementations.
/// Those mobs are passive creatures that run away when attacked by a player.
mod allay;
mod armadillo;
mod axolotl;
mod bee;
mod camel;
mod cat;
mod chicken;
mod cow;
mod dolphin;
mod equine;
mod fish;
mod fox;
mod frog;
mod goat;
mod happy_ghast;
mod mooshroom;
mod nautilus;
mod ocelot;
mod panda;
mod parrot;
mod pig;
mod rabbit;
mod sheep;
mod sniffer;
mod squid;
mod strider;
mod tadpole;
mod turtle;

pub use allay::{AllayAi, AllayEntity};
pub use armadillo::ArmadilloEntity;
pub use axolotl::{AxolotlEntity, AxolotlGroupData};
pub use bee::BeeEntity;
pub use camel::{Camel, CamelEntity, CamelHuskEntity};
pub use cat::CatEntity;
pub use chicken::ChickenEntity;
pub use cow::CowEntity;
pub use dolphin::DolphinEntity;
pub use equine::{
    DonkeyEntity, HorseEntity, HorseGroupData, Llama, LlamaBase, LlamaEntity, LlamaGroupData,
    Markings, MuleEntity, SkeletonHorseEntity, TraderLlamaEntity, ZombieHorseEntity,
};
pub(crate) use fish::TropicalFishGroupData;
pub use fish::{
    CodEntity, PufferfishEntity, SalmonEntity, TropicalFishEntity, TropicalFishVariant,
};
pub use fox::{FoxEntity, FoxGroupData};
pub use frog::{FrogAi, FrogEntity};
pub use goat::GoatEntity;
pub use happy_ghast::{HappyGhastAi, HappyGhastEntity};
pub use mooshroom::MushroomCowEntity;
pub use nautilus::{
    AbstractNautilus, AbstractNautilusBase, NautilusAi, NautilusEntity, ZombieNautilusEntity,
};
pub use ocelot::OcelotEntity;
pub use panda::{Gene as PandaGene, PandaEntity};
pub use parrot::ParrotEntity;
pub use pig::PigEntity;
pub use rabbit::{RabbitEntity, RabbitGroupData};
pub use sheep::SheepEntity;
pub use sniffer::{SnifferAi, SnifferEntity};
pub use squid::{GlowSquidEntity, Squid, SquidBase, SquidEntity};
pub use strider::StriderEntity;
pub use tadpole::TadpoleEntity;
pub use turtle::TurtleEntity;
