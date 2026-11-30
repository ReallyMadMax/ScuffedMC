//! Vanilla fish: cod, salmon, pufferfish and tropical fish.

mod cod;
mod pufferfish;
mod salmon;
#[cfg(test)]
mod tests;
mod tropical_fish;

pub use cod::CodEntity;
pub use pufferfish::PufferfishEntity;
pub use salmon::SalmonEntity;
pub(crate) use tropical_fish::TropicalFishGroupData;
pub use tropical_fish::{TropicalFishEntity, TropicalFishVariant};

use steel_registry::entity_type::EntityTypeRef;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::sound_events;

use crate::entity::ai::navigation::NavigationType;
use crate::entity::ai::path::PathType;
use crate::entity::{LivingEntityBase, MobBase};

/// Vanilla `AbstractFish.getPickupSound`.
const FISH_PICKUP_SOUND: SoundEventRef = &sound_events::ITEM_BUCKET_FILL_FISH;

/// The living and mob state a new fish starts with: vanilla `WaterAnimal`'s free water
/// pathing and `AbstractFish.createNavigation`'s water-bound navigation.
fn new_fish_living_and_mob_base(entity_type: EntityTypeRef) -> (LivingEntityBase, MobBase) {
    let living_base = LivingEntityBase::new(entity_type);
    let mob_base = MobBase::new();
    mob_base
        .navigation()
        .lock()
        .set_navigation_type(NavigationType::WaterBound);
    mob_base
        .pathfinding_malus()
        .lock()
        .set(PathType::Water, 0.0);
    (living_base, mob_base)
}
