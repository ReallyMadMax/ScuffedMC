//! The vanilla `animal.equine` package: horses, donkeys, mules, skeleton and zombie
//! horses, llamas and trader llamas.

mod donkey;
mod horse;
mod llama;
mod mule;
mod skeleton_horse;
mod skeleton_trap_goal;
mod trader_llama;
mod zombie_horse;

pub use donkey::DonkeyEntity;
pub use horse::{HorseEntity, HorseGroupData};
pub use llama::{Llama, LlamaBase, LlamaEntity, LlamaGroupData};
pub use mule::MuleEntity;
pub use skeleton_horse::SkeletonHorseEntity;
pub use trader_llama::TraderLlamaEntity;
pub use zombie_horse::ZombieHorseEntity;

/// Vanilla `Markings`: the white patterns over a horse's coat.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Markings {
    /// A plain coat.
    #[default]
    None,
    /// White socks and blaze.
    White,
    /// White patches.
    WhiteField,
    /// White spots.
    WhiteDots,
    /// Black spots.
    BlackDots,
}

impl Markings {
    /// Every marking, in id order.
    pub const VALUES: [Self; 5] = [
        Self::None,
        Self::White,
        Self::WhiteField,
        Self::WhiteDots,
        Self::BlackDots,
    ];

    /// The marking's network and save id.
    #[must_use]
    pub const fn id(self) -> i32 {
        match self {
            Self::None => 0,
            Self::White => 1,
            Self::WhiteField => 2,
            Self::WhiteDots => 3,
            Self::BlackDots => 4,
        }
    }

    /// The marking for `id`, wrapping out-of-range ids like vanilla's `ByIdMap.WRAP`.
    #[must_use]
    pub const fn by_id(id: i32) -> Self {
        Self::VALUES[id.rem_euclid(Self::VALUES.len() as i32) as usize]
    }
}

#[cfg(test)]
mod tests;
