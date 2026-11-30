//! Vanilla `ResetUniversalAngerTargetGoal`: under `universal_anger`, a neutral mob hurt by
//! a player forgets its target and turns its anger on every player.

use steel_registry::vanilla_entities;
use steel_registry::vanilla_game_rules::UNIVERSAL_ANGER;
use steel_utils::WorldAabb;

use super::selector::{Goal, GoalControls};
use super::target_goal::follow_distance;
use crate::entity::PathfinderMob;

/// Vanilla `ALERT_RANGE_Y`: how far above and below the mob others of its type hear.
const ALERT_RANGE_Y: f64 = 10.0;

/// Vanilla `ResetUniversalAngerTargetGoal`; the mob must be a
/// [`NeutralMob`](crate::entity::NeutralMob).
pub(crate) struct ResetUniversalAngerTargetGoal {
    alert_others_of_same_type: bool,
    last_hurt_by_player_timestamp: i32,
}

impl ResetUniversalAngerTargetGoal {
    /// With `alert_others_of_same_type`, nearby mobs of the same type refresh their anger too.
    #[must_use]
    pub(crate) const fn new(alert_others_of_same_type: bool) -> Self {
        Self {
            alert_others_of_same_type,
            last_hurt_by_player_timestamp: 0,
        }
    }

    fn was_hurt_by_player(&self, mob: &dyn PathfinderMob) -> bool {
        mob.last_hurt_by_mob()
            .is_some_and(|hurt_by| hurt_by.entity_type() == &vanilla_entities::PLAYER)
            && mob.last_hurt_by_mob_timestamp() > self.last_hurt_by_player_timestamp
    }

    /// Vanilla `getNearbyMobsOfSameType`, without the mob itself.
    fn alert_others(mob: &dyn PathfinderMob) {
        let Some(world) = mob.level() else {
            return;
        };
        let within = follow_distance(mob);
        let position = mob.position();
        let search_box = WorldAabb::new(
            position.x,
            position.y,
            position.z,
            position.x + 1.0,
            position.y + 1.0,
            position.z + 1.0,
        )
        .inflate_xyz(within, ALERT_RANGE_Y, within);
        let mob_type_key = mob.downcast_type_key();
        let mob_id = mob.id();
        for other in world.get_entities_in_aabb_matching(&search_box, |entity| {
            entity.id() != mob_id
                && !entity.is_spectator()
                && entity.downcast_type_key() == mob_type_key
        }) {
            if let Some(neutral_mob) = other.as_neutral_mob() {
                neutral_mob.forget_current_target_and_refresh_universal_anger();
            }
        }
    }
}

impl Goal for ResetUniversalAngerTargetGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::EMPTY
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        mob.level()
            .is_some_and(|world| world.get_game_rule(&UNIVERSAL_ANGER))
            && self.was_hurt_by_player(mob)
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        self.last_hurt_by_player_timestamp = mob.last_hurt_by_mob_timestamp();
        if let Some(neutral_mob) = mob.as_neutral_mob() {
            neutral_mob.forget_current_target_and_refresh_universal_anger();
        }
        if self.alert_others_of_same_type {
            Self::alert_others(mob);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use glam::DVec3;
    use steel_registry::vanilla_game_rules::UNIVERSAL_ANGER;
    use steel_registry::{init_vanilla_registry, vanilla_damage_types, vanilla_entities};
    use steel_utils::ChunkPos;

    use super::ResetUniversalAngerTargetGoal;
    use crate::behavior::init_behaviors;
    use crate::entity::ai::goal::Goal;
    use crate::entity::damage::DamageSource;
    use crate::entity::entities::IronGolemEntity;
    use crate::entity::{
        Entity, EntityReference, LivingEntity, NeutralMob, SharedEntity, next_entity_id,
    };
    use crate::player::{Player, ResetReason};
    use crate::test_support::{
        TestPlayerBuilder, TestWorld, fresh_test_world, insert_ready_full_chunk,
    };
    use crate::world::World;

    const HIT_DAMAGE: f32 = 1.0;

    struct Scene {
        fixture: TestWorld,
        hit: Arc<IronGolemEntity>,
        other: Arc<IronGolemEntity>,
        player: SharedEntity,
    }

    fn player_hit(player: &SharedEntity) -> DamageSource {
        DamageSource::direct(&vanilla_damage_types::PLAYER_ATTACK, Arc::clone(player))
    }

    fn golem(world: &Arc<World>, x: f64) -> Arc<IronGolemEntity> {
        let golem = Arc::new(IronGolemEntity::new(
            &vanilla_entities::IRON_GOLEM,
            next_entity_id(),
            DVec3::new(x, 64.0, 8.5),
            Arc::downgrade(world),
        ));
        world
            .try_add_entity(Arc::<IronGolemEntity>::clone(&golem))
            .expect("the golem attaches to the loaded chunk");
        golem
    }

    fn player(world: &Arc<World>) -> Arc<Player> {
        let player = TestPlayerBuilder::new(Arc::clone(world), "Rascal", next_entity_id()).build();
        player.set_client_loaded(true);
        assert!(player.try_set_position(DVec3::new(8.5, 64.0, 12.5)).is_ok());
        assert!(world.add_player(Arc::clone(&player), ResetReason::InitialJoin));
        player
    }

    /// Golem `hit` was hit by the player; golem `other` holds a grudge against them.
    fn scene(key: &'static str) -> Scene {
        init_vanilla_registry();
        init_behaviors();
        let fixture = fresh_test_world(key);
        let world = &fixture.world;
        insert_ready_full_chunk(world, ChunkPos::new(0, 0));
        assert!(world.set_game_rule(&UNIVERSAL_ANGER, true));
        let hit = golem(world, 4.5);
        let other = golem(world, 10.5);
        let player: SharedEntity = player(world);
        other.set_persistent_anger_target(Some(EntityReference::from_entity(&player)));
        other.start_persistent_anger_timer();
        hit.advance_tick_count();
        assert!(hit.hurt_server(world, &player_hit(&player), HIT_DAMAGE));
        Scene {
            fixture,
            hit,
            other,
            player,
        }
    }

    #[test]
    fn a_hit_turns_the_anger_on_every_player_and_can_spread_to_the_same_kind() {
        let Scene {
            fixture,
            hit,
            other,
            player,
        } = scene("reset_universal_anger_alerts");
        let world = &fixture.world;
        let mut goal = ResetUniversalAngerTargetGoal::new(true);

        assert!(goal.can_use(hit.as_ref()));
        goal.start(hit.as_ref());

        assert!(hit.is_angry_at_all_players(world));
        assert!(
            other.is_angry_at_all_players(world),
            "the other golem forgets its grudge for anger at everyone"
        );
        assert!(!goal.can_use(hit.as_ref()), "the same hit counts once");

        assert!(hit.hurt_server(world, &player_hit(&player), HIT_DAMAGE * 2.0));
        assert!(
            !goal.can_use(hit.as_ref()),
            "a harder hit in the same tick is no newer"
        );
        hit.advance_tick_count();
        assert!(hit.hurt_server(world, &player_hit(&player), HIT_DAMAGE * 4.0));
        assert!(goal.can_use(hit.as_ref()), "a later hit counts again");
    }

    #[test]
    fn without_alerting_the_others_keep_their_grudges() {
        let Scene {
            fixture,
            hit,
            other,
            ..
        } = scene("reset_universal_anger_alone");
        let world = &fixture.world;
        let mut goal = ResetUniversalAngerTargetGoal::new(false);

        assert!(goal.can_use(hit.as_ref()));
        goal.start(hit.as_ref());

        assert!(hit.is_angry_at_all_players(world));
        assert!(other.persistent_anger_target().is_some());
    }

    #[test]
    fn needs_universal_anger() {
        let Scene { fixture, hit, .. } = scene("reset_universal_anger_off");
        assert!(fixture.world.set_game_rule(&UNIVERSAL_ANGER, false));
        let mut goal = ResetUniversalAngerTargetGoal::new(true);

        assert!(!goal.can_use(hit.as_ref()));
    }
}
