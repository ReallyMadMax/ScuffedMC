//! Vanilla `CopperGolemStatueBlockEntity`: keeps the name of the copper golem a statue
//! was made of.

use std::sync::{Arc, Weak};

use glam::DVec3;
use simdnbt::borrow::BaseNbtCompound as BorrowedNbtCompound;
use simdnbt::owned::NbtCompound;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::{BlockStateProperties, Pose};
use steel_registry::data_components::components::BlockItemStateProperties;
use steel_registry::data_components::vanilla_components::{BLOCK_STATE, CUSTOM_NAME};
use steel_registry::item_stack::ItemStack;
use steel_registry::{vanilla_block_entity_types, vanilla_entities};
use steel_utils::{BlockPos, BlockStateId, Downcast as _, DowncastType, DowncastTypeKey};

use crate::block_entity::{BlockEntity, BlockEntityBase};
use crate::entity::entities::CopperGolemEntity;
use crate::entity::{Entity as _, LivingEntity as _, SharedEntity, create_entity_instance};
use crate::world::World;

/// The block entity of every copper golem statue.
pub struct CopperGolemStatueBlockEntity {
    base: BlockEntityBase,
}

// SAFETY: This key is owned by Steel and uniquely identifies `CopperGolemStatueBlockEntity`.
unsafe impl DowncastType for CopperGolemStatueBlockEntity {
    const TYPE_KEY: DowncastTypeKey =
        DowncastTypeKey::new("steel:block_entity/copper_golem_statue");
}

impl CopperGolemStatueBlockEntity {
    /// Creates a statue block entity.
    #[must_use]
    pub fn new(level: Weak<World>, pos: BlockPos, state: BlockStateId) -> Self {
        Self {
            base: BlockEntityBase::new(
                &vanilla_block_entity_types::COPPER_GOLEM_STATUE,
                level,
                pos,
                state,
            ),
        }
    }

    /// Takes over the name of the golem turning into this statue.
    pub fn create_statue(&self, copper_golem: &CopperGolemEntity) {
        let mut components = self.base.stored_components();
        components.set(CUSTOM_NAME, copper_golem.custom_name());
        self.base.set_components(components);
        self.set_changed();
    }

    /// A copper golem standing where the statue is, facing its way and carrying its
    /// name, or `None` when none can be created here. The caller adds it to the world.
    #[must_use]
    pub fn remove_statue(&self, world: &Arc<World>, state: BlockStateId) -> Option<SharedEntity> {
        let pos = self.get_block_pos();
        let entity = match create_entity_instance(
            world,
            &vanilla_entities::COPPER_GOLEM,
            pos.get_center(),
        ) {
            Ok(entity) => entity,
            Err(error) => {
                log::debug!("no copper golem can leave the statue at {pos:?}: {error:?}");
                return None;
            }
        };
        let copper_golem = entity.downcast_ref::<CopperGolemEntity>()?;
        copper_golem.set_custom_name(self.base.stored_components().get(CUSTOM_NAME));
        self.init_copper_golem(state, copper_golem);
        Some(entity)
    }

    fn init_copper_golem(&self, state: BlockStateId, copper_golem: &CopperGolemEntity) {
        let pos = self.get_block_pos();
        let center = pos.get_center();
        let yaw = state
            .get_value(&BlockStateProperties::HORIZONTAL_FACING)
            .to_yaw();
        copper_golem.snap_to(DVec3::new(center.x, f64::from(pos.y()), center.z), yaw, 0.0);
        copper_golem.set_y_head_rot(yaw);
        copper_golem.set_y_body_rot(yaw);
        copper_golem.play_spawn_sound();
    }

    /// The statue as an item: its components and its pose.
    #[must_use]
    pub fn get_item(&self, mut item: ItemStack, pose: Pose) -> ItemStack {
        for (key, data) in self.collect_components().iter() {
            if !item.set_raw(key.clone(), data.clone()) {
                log::warn!("copper golem statue skipped invalid component {key}");
            }
        }
        item.set(
            BLOCK_STATE,
            BlockItemStateProperties::empty().with(
                BlockStateProperties::COPPER_GOLEM_POSE.name,
                pose_name(pose),
            ),
        );
        item
    }
}

const fn pose_name(pose: Pose) -> &'static str {
    match pose {
        Pose::Standing => "standing",
        Pose::Sitting => "sitting",
        Pose::Running => "running",
        Pose::Star => "star",
    }
}

impl BlockEntity for CopperGolemStatueBlockEntity {
    fn base(&self) -> &BlockEntityBase {
        &self.base
    }

    fn load_additional(&self, _nbt: &BorrowedNbtCompound<'_>) {}

    fn save_additional(&self, _nbt: &mut NbtCompound) {}

    /// Vanilla sends a block entity data packet with the default, empty update tag.
    fn get_update_tag(&self) -> Option<NbtCompound> {
        Some(NbtCompound::new())
    }
}
