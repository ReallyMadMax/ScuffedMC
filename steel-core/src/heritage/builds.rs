//! Keep player-placed terrain out of automatic mining. Vanilla has no provenance
//! flag for older blocks, so this index starts when tracking is enabled.
use rustc_hash::FxHashSet;
use serde::{Deserialize, Serialize};
use steel_registry::{blocks::block_state_ext::BlockStateExt, vanilla_block_tags::BlockTag};
use steel_utils::{
    BlockPos, BlockStateId, PackedBlockPos,
    locks::SyncRwLock,
    saved_data::{SavedDataManager, SavedDataName},
};

#[derive(Default, Serialize, Deserialize)]
pub(crate) struct SavedBuilds {
    placed: Vec<i64>,
}
#[derive(Default)]
pub(crate) struct Builds {
    positions: SyncRwLock<FxHashSet<i64>>,
    unreadable: bool,
    persisted: std::sync::atomic::AtomicBool,
}

fn name() -> SavedDataName {
    SavedDataName::try_new("ancestry_builds").expect("valid static saved data name")
}

impl Builds {
    pub(crate) async fn load(data: &SavedDataManager) -> Self {
        match data.load_or_default::<SavedBuilds>(name()).await {
            Ok(saved) => Self {
                persisted: (!saved.placed.is_empty()).into(),
                positions: SyncRwLock::new(saved.placed.into_iter().collect()),
                unreadable: false,
            },
            Err(e) => {
                log::error!(
                    "Ancestry terrain index unavailable. Disabling automatic excavation in this world: {e}"
                );
                Self {
                    unreadable: true,
                    ..Self::default()
                }
            }
        }
    }
    pub(crate) fn snapshot(&self) -> Option<SavedBuilds> {
        if self.unreadable {
            return None;
        }
        let positions = self.positions.read();
        if positions.is_empty() && !self.persisted.load(std::sync::atomic::Ordering::Relaxed) {
            return None;
        }
        self.persisted
            .store(true, std::sync::atomic::Ordering::Relaxed);
        let mut placed: Vec<_> = positions.iter().copied().collect();
        placed.sort_unstable();
        Some(SavedBuilds { placed })
    }
    pub(crate) fn mark(&self, pos: BlockPos, state: BlockStateId) {
        if [
            BlockTag::BASE_STONE_OVERWORLD,
            BlockTag::BASE_STONE_NETHER,
            BlockTag::C_ORES,
        ]
        .iter()
        .any(|tag| state.get_block().has_tag(tag))
        {
            self.positions
                .write()
                .insert(PackedBlockPos::from(pos).as_raw());
        }
    }
    pub(crate) fn forget(&self, pos: BlockPos) {
        self.positions
            .write()
            .remove(&PackedBlockPos::from(pos).as_raw());
    }
    pub(crate) fn protected(&self, pos: BlockPos) -> bool {
        self.unreadable
            || self
                .positions
                .read()
                .contains(&PackedBlockPos::from(pos).as_raw())
    }
}
impl SavedBuilds {
    pub(crate) async fn write(self, data: &SavedDataManager) -> bool {
        if let Err(e) = data.save(name(), &self).await {
            log::error!("Failed to save Ancestry build protection: {e}");
            return false;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use steel_registry::{init_vanilla_registry, vanilla_blocks as b};

    #[tokio::test]
    async fn placed_terrain_survives_reload_and_removing_last_block_clears_file() {
        init_vanilla_registry();
        let dir =
            std::env::temp_dir().join(format!("steel-ancestry-builds-{}", uuid::Uuid::new_v4()));
        let storage = SavedDataManager::new(Some(&dir));
        let builds = Builds::load(&storage).await;
        assert!(builds.snapshot().is_none());
        let pos = BlockPos::new(-24, -33, 81);
        builds.mark(pos, b::DEEPSLATE.default_state());
        builds.mark(pos.above(), b::GOLD_ORE.default_state());
        builds.mark(pos.east(), b::TORCH.default_state());
        assert!(builds.snapshot().unwrap().write(&storage).await);
        let loaded = Builds::load(&storage).await;
        assert!(loaded.protected(pos) && loaded.protected(pos.above()));
        assert!(!loaded.protected(pos.east()));
        loaded.forget(pos);
        loaded.forget(pos.above());
        assert!(loaded.snapshot().unwrap().write(&storage).await);
        let cleared = Builds::load(&storage).await;
        assert!(!cleared.protected(pos) && !cleared.protected(pos.above()));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
