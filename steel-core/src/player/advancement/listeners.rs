//! Vanilla `PlayerAdvancements` trigger listeners: which unfinished criteria each trigger
//! can grant for one player.

use rustc_hash::{FxHashMap, FxHashSet};
use steel_registry::advancement::criterion::{CriterionInstance, TriggerKind};
use steel_registry::advancement::registry::{AdvancementIdx, FrozenAdvancementRegistry};

use super::progress::AdvancementProgress;

/// Per-trigger sets of (advancement, criterion) that firing the trigger can grant.
#[derive(Debug, Clone, Default)]
pub(crate) struct AdvancementListeners {
    by_trigger: FxHashMap<TriggerKind, FxHashSet<(AdvancementIdx, String)>>,
}

impl AdvancementListeners {
    /// Vanilla `registerListeners(holder)`: an unfinished advancement listens with each of
    /// its unfinished criteria whose trigger Steel fires. No progress yet means nothing is
    /// done.
    pub(crate) fn register(
        &mut self,
        registry: &FrozenAdvancementRegistry,
        progress: Option<&AdvancementProgress>,
        advancement: AdvancementIdx,
    ) {
        if progress.is_some_and(AdvancementProgress::is_done) {
            return;
        }
        let value = registry.value_by_idx(advancement);
        for name in value.requirements().names() {
            if progress.is_some_and(|progress| progress.is_criterion_done(&name)) {
                continue;
            }
            let Some(kind) = value
                .get_criterion(&name)
                .and_then(CriterionInstance::trigger_kind)
            else {
                continue;
            };
            self.by_trigger
                .entry(kind)
                .or_default()
                .insert((advancement, name.into_owned()));
        }
    }

    /// Vanilla `unregisterListeners(holder)`: done criteria stop listening, and every
    /// criterion stops once the advancement is done.
    pub(crate) fn unregister(
        &mut self,
        progress: &AdvancementProgress,
        advancement: AdvancementIdx,
    ) {
        let done = progress.is_done();
        for listeners in self.by_trigger.values_mut() {
            listeners.retain(|(idx, name)| {
                *idx != advancement || !(done || progress.is_criterion_done(name))
            });
        }
    }

    pub(crate) fn clear(&mut self) {
        self.by_trigger.clear();
    }

    /// The (advancement, criterion) pairs listening to `kind`.
    pub(crate) fn iter(&self, kind: TriggerKind) -> impl Iterator<Item = (AdvancementIdx, &str)> {
        self.by_trigger
            .get(&kind)
            .into_iter()
            .flatten()
            .map(|(idx, name)| (*idx, name.as_str()))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, mpsc};
    use std::thread;
    use std::time::Duration;

    use steel_registry::REGISTRY;
    use steel_registry::advancement::criterion::TriggerKind;
    use steel_registry::vanilla_advancements::{
        ADVENTURE_KILL_A_MOB, RECIPES_BUILDING_BLOCKS_OAK_PLANKS,
    };
    use steel_utils::Identifier;

    use crate::player::Player;
    use crate::test_support::{TestPlayerBuilder, TestWorld, fresh_test_world};

    /// How long the reward test waits before calling it a deadlock.
    const DEADLOCK_TIMEOUT: Duration = Duration::from_secs(10);

    fn player(name: &'static str) -> (TestWorld, Arc<Player>) {
        let fixture = fresh_test_world(name);
        let player = TestPlayerBuilder::new(Arc::clone(&fixture.world), "Listener", 1).build();
        (fixture, player)
    }

    fn oak_planks() -> &'static Identifier {
        RECIPES_BUILDING_BLOCKS_OAK_PLANKS.key()
    }

    fn listens(player: &Player, kind: TriggerKind, key: &Identifier, criterion: &str) -> bool {
        let advancements = player.advancements.lock();
        let Some(idx) = advancements.registry().get_idx_by_key(key) else {
            return false;
        };
        advancements
            .listeners(kind)
            .any(|(listener, name)| listener == idx && name == criterion)
    }

    #[test]
    fn unfinished_criteria_listen_and_granted_ones_stop() {
        let (_world, player) = player("listeners_unfinished");
        assert!(listens(
            &player,
            TriggerKind::InventoryChanged,
            oak_planks(),
            "has_logs"
        ));
        assert!(listens(
            &player,
            TriggerKind::RecipeUnlocked,
            oak_planks(),
            "has_the_recipe"
        ));

        assert!(player.award_advancement_criterion(oak_planks(), "has_logs"));

        assert!(!listens(
            &player,
            TriggerKind::InventoryChanged,
            oak_planks(),
            "has_logs"
        ));
        assert!(
            !listens(
                &player,
                TriggerKind::RecipeUnlocked,
                oak_planks(),
                "has_the_recipe"
            ),
            "a finished advancement stops listening entirely"
        );
    }

    #[test]
    fn revoking_a_criterion_listens_again() {
        let (_world, player) = player("listeners_revoke");
        assert!(player.award_advancement_criterion(oak_planks(), "has_logs"));

        assert!(player.advancements.lock().revoke(oak_planks(), "has_logs"));

        assert!(listens(
            &player,
            TriggerKind::InventoryChanged,
            oak_planks(),
            "has_logs"
        ));
    }

    #[test]
    fn unsupported_criteria_never_listen() {
        let (_world, player) = player("listeners_unsupported");
        let key = ADVENTURE_KILL_A_MOB.key();
        for kind in [
            TriggerKind::InventoryChanged,
            TriggerKind::RecipeUnlocked,
            TriggerKind::RecipeCrafted,
        ] {
            assert!(!listens(&player, kind, key, "minecraft:zombie"));
        }
    }

    #[test]
    fn registry_sync_rebuilds_listeners() {
        let (_world, player) = player("listeners_sync");
        let replacement = Arc::new(REGISTRY.advancements.prepare_tree());
        player.advancements.lock().sync(Arc::clone(&replacement));

        let advancements = player.advancements.lock();
        assert!(Arc::ptr_eq(advancements.registry(), &replacement));
        let Some(idx) = replacement.get_idx_by_key(oak_planks()) else {
            panic!("the replacement tree keeps oak planks");
        };
        assert!(
            advancements
                .listeners(TriggerKind::InventoryChanged)
                .any(|(listener, name)| listener == idx && name == "has_logs")
        );
    }

    #[test]
    fn awarding_a_recipe_advancement_grants_its_recipes_without_deadlock() {
        let (_world, player) = player("listeners_reward");
        let (sender, receiver) = mpsc::channel();
        let awarding = Arc::clone(&player);
        let worker = thread::spawn(move || {
            let awarded = awarding.award_advancement_criterion(oak_planks(), "has_logs");
            let _ = sender.send(awarded);
        });

        assert!(matches!(receiver.recv_timeout(DEADLOCK_TIMEOUT), Ok(true)));
        assert!(worker.join().is_ok());
        assert!(player.advancements.lock().take_pending_rewards().is_empty());
    }
}
