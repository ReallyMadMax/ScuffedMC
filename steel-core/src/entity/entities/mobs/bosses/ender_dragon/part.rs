//! Vanilla `EnderDragonPart`: one of the dragon's eight hitboxes.

use std::sync::Weak;

use glam::DVec3;
use steel_registry::entity_type::{EntityDimensions, EntityTypeRef};
use steel_registry::vanilla_entities;
use steel_utils::{Downcast as _, DowncastType, DowncastTypeKey};

use super::EnderDragonEntity;
use crate::entity::damage::DamageSource;
use crate::entity::{Entity, EntityBase, EntityPose, PartEntity, PartEntityBase};
use crate::world::World;

/// Which of the dragon's parts a hitbox is, in vanilla `subEntities` order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DragonPartKind {
    /// Vanilla `head`.
    Head,
    /// Vanilla `neck`.
    Neck,
    /// Vanilla `body`.
    Body,
    /// Vanilla `tail1`.
    Tail1,
    /// Vanilla `tail2`.
    Tail2,
    /// Vanilla `tail3`.
    Tail3,
    /// Vanilla `wing1`.
    Wing1,
    /// Vanilla `wing2`.
    Wing2,
}

impl DragonPartKind {
    /// Vanilla `subEntities`, in order.
    pub const ALL: [Self; 8] = [
        Self::Head,
        Self::Neck,
        Self::Body,
        Self::Tail1,
        Self::Tail2,
        Self::Tail3,
        Self::Wing1,
        Self::Wing2,
    ];

    /// The part's vanilla name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Head => "head",
            Self::Neck => "neck",
            Self::Body => "body",
            Self::Tail1 | Self::Tail2 | Self::Tail3 => "tail",
            Self::Wing1 | Self::Wing2 => "wing",
        }
    }

    /// Vanilla `EntityDimensions.scalable(w, h)` for the part.
    #[must_use]
    pub const fn size(self) -> (f32, f32) {
        match self {
            Self::Head => (1.0, 1.0),
            Self::Neck => (3.0, 3.0),
            Self::Body => (5.0, 3.0),
            Self::Tail1 | Self::Tail2 | Self::Tail3 => (2.0, 2.0),
            Self::Wing1 | Self::Wing2 => (4.0, 2.0),
        }
    }

    /// Where the part sits in vanilla `subEntities`.
    #[must_use]
    pub const fn index(self) -> usize {
        self as usize
    }
}

/// One of the dragon's hitboxes. Hits on it hurt the dragon through
/// [`EnderDragonEntity::hurt_part`].
pub struct EnderDragonPartEntity {
    base: EntityBase,
    part_base: PartEntityBase,
    kind: DragonPartKind,
}

// SAFETY: This key is owned by Steel and uniquely identifies `EnderDragonPartEntity`.
unsafe impl DowncastType for EnderDragonPartEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/ender_dragon_part");
}

impl EnderDragonPartEntity {
    /// A part with entity ID `id` at `position`.
    #[must_use]
    pub fn new(kind: DragonPartKind, id: i32, position: DVec3, world: Weak<World>) -> Self {
        let (width, height) = kind.size();
        let size = EntityDimensions::with_default_eye_height(width, height);
        Self {
            base: EntityBase::new(id, position, size, world),
            part_base: PartEntityBase::new(kind.name(), size),
            kind,
        }
    }

    /// Which part this is.
    #[must_use]
    pub const fn kind(&self) -> DragonPartKind {
        self.kind
    }
}

impl Entity for EnderDragonPartEntity {
    fn base(&self) -> &EntityBase {
        &self.base
    }

    /// Vanilla parts take their parent's type.
    fn entity_type(&self) -> EntityTypeRef {
        &vanilla_entities::ENDER_DRAGON
    }

    fn dimensions_for_pose(&self, _pose: EntityPose) -> EntityDimensions {
        self.part_base.size()
    }

    fn is_pickable(&self) -> bool {
        true
    }

    /// Vanilla `hurtServer`: hits pass to the dragon with this part attached.
    fn hurt(&self, world: &World, source: &DamageSource, amount: f32) -> bool {
        if self.is_invulnerable_to_base(source) {
            return false;
        }
        self.parent().is_some_and(|parent| {
            parent
                .downcast_ref::<EnderDragonEntity>()
                .is_some_and(|dragon| dragon.hurt_part(world, self.kind, source, amount))
        })
    }
}

impl PartEntity for EnderDragonPartEntity {
    fn part_base(&self) -> &PartEntityBase {
        &self.part_base
    }
}
