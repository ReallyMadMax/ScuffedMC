use steel_registry::vanilla_game_rules::UNIVERSAL_ANGER;
use steel_utils::{DowncastTypeKey, WorldAabb};

use super::selector::{Goal, GoalControls};
use super::target_goal::{TargetGoalBase, follow_distance};
use crate::entity::ai::targeting::TargetingConditions;
use crate::entity::{Entity, Mob, PathfinderMob, SharedEntity, TamableAnimal};

const HURT_BY_UNSEEN_MEMORY_TICKS: i32 = 300;
const ALERT_RANGE_Y: f64 = 10.0;

/// Vanilla `alertOther`: how the hurt `mob` alerts a mob of its kind, `other`, of
/// `hurt_by_mob`.
pub(crate) type AlertOther =
    fn(mob: &dyn PathfinderMob, other: &dyn Mob, hurt_by_mob: &SharedEntity);

pub(crate) struct HurtByTargetGoal {
    target_goal: TargetGoalBase,
    targeting: TargetingConditions,
    timestamp: i32,
    ignore_damage_types: Vec<DowncastTypeKey>,
    /// Vanilla `HurtByTargetGoal(mob, Raider.class)`: hits from any raider are ignored.
    ignore_raiders: bool,
    alert_same_type: bool,
    ignore_alert_types: Vec<DowncastTypeKey>,
    alert_other: AlertOther,
}

impl HurtByTargetGoal {
    #[must_use]
    pub(crate) const fn new() -> Self {
        Self {
            target_goal: TargetGoalBase::new(true, false),
            targeting: TargetingConditions::for_combat()
                .ignore_line_of_sight()
                .ignore_invisibility_testing(),
            timestamp: 0,
            ignore_damage_types: Vec::new(),
            ignore_raiders: false,
            alert_same_type: false,
            ignore_alert_types: Vec::new(),
            alert_other: Self::default_alert_other,
        }
    }

    /// Vanilla's default `alertOther`: the other mob takes on the attacker.
    fn default_alert_other(_mob: &dyn PathfinderMob, other: &dyn Mob, hurt_by_mob: &SharedEntity) {
        let _ = other.set_target(Some(hurt_by_mob));
    }

    /// Replaces vanilla `alertOther`, as mobs overriding it do.
    #[must_use]
    pub(crate) const fn with_alert_other(mut self, alert_other: AlertOther) -> Self {
        self.alert_other = alert_other;
        self
    }

    #[must_use]
    pub(crate) fn with_ignored_damage_types(
        mut self,
        types: impl IntoIterator<Item = DowncastTypeKey>,
    ) -> Self {
        self.ignore_damage_types = types.into_iter().collect();
        self
    }

    /// Vanilla `new HurtByTargetGoal(mob, Raider.class)`: raiders' hits are ignored.
    #[must_use]
    pub(crate) const fn with_ignored_raiders(mut self) -> Self {
        self.ignore_raiders = true;
        self
    }

    #[must_use]
    pub(crate) fn set_alert_others(
        mut self,
        except_types: impl IntoIterator<Item = DowncastTypeKey>,
    ) -> Self {
        self.alert_same_type = true;
        self.ignore_alert_types = except_types.into_iter().collect();
        self
    }

    /// Vanilla `alertOthers`' owner check: a tamable animal only alerts animals with the
    /// same loaded owner, or like it none.
    fn shares_owner(mob: &dyn PathfinderMob, other: &dyn Entity) -> bool {
        let Some(tamable) = mob.as_tamable_animal() else {
            return true;
        };
        let owner_id = |tamable: &dyn TamableAnimal| tamable.owner().map(|owner| owner.id());
        other.as_tamable_animal().map(owner_id) == Some(owner_id(tamable))
    }

    /// Vanilla `alertOthers`: same-type mobs nearby without a target take on `hurt_by_mob`.
    pub(crate) fn alert_others(&self, mob: &dyn PathfinderMob, hurt_by_mob: &SharedEntity) {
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
        let mob_uuid = mob.uuid();

        for entity in world.get_entities_in_aabb_matching(&search_box, |entity| {
            if entity.uuid() == mob_uuid
                || entity.downcast_type_key() != mob_type_key
                || self
                    .ignore_alert_types
                    .contains(&entity.downcast_type_key())
            {
                return false;
            }

            let Some(other) = entity.as_mob() else {
                return false;
            };

            other.target().is_none()
                && Self::shares_owner(mob, entity)
                && !other.is_allied_to(hurt_by_mob.as_ref())
        }) {
            if let Some(other) = entity.as_mob() {
                (self.alert_other)(mob, other, hurt_by_mob);
            }
        }
    }
}

impl Default for HurtByTargetGoal {
    fn default() -> Self {
        Self::new()
    }
}

impl Goal for HurtByTargetGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::TARGET
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        let timestamp = mob.last_hurt_by_mob_timestamp();
        if timestamp == self.timestamp {
            return false;
        }

        let Some(hurt_by_mob) = mob.last_hurt_by_mob() else {
            return false;
        };
        if self
            .ignore_damage_types
            .contains(&hurt_by_mob.downcast_type_key())
            || (self.ignore_raiders && hurt_by_mob.as_raider().is_some())
        {
            return false;
        }

        if hurt_by_mob.as_player().is_some()
            && mob
                .level()
                .is_some_and(|world| world.get_game_rule(&UNIVERSAL_ANGER))
        {
            return false;
        }

        self.target_goal
            .can_attack(mob, hurt_by_mob.as_living_entity(), &self.targeting)
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.target_goal.can_continue_to_use(mob)
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        let Some(hurt_by_mob) = mob.last_hurt_by_mob() else {
            return;
        };

        let _ = mob.set_target(Some(&hurt_by_mob));
        self.target_goal.set_target_mob(mob.target());
        self.timestamp = mob.last_hurt_by_mob_timestamp();
        self.target_goal
            .set_unseen_memory_ticks(HURT_BY_UNSEEN_MEMORY_TICKS);

        if self.alert_same_type {
            self.alert_others(mob, &hurt_by_mob);
        }

        self.target_goal.start();
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        self.target_goal.stop(mob);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use glam::DVec3;
    use steel_registry::{init_vanilla_registry, vanilla_entities};

    use super::*;
    use crate::behavior::init_behaviors;
    use crate::entity::entities::{CowEntity, PigEntity};
    use crate::entity::{Entity, LivingEntity, Mob};
    use crate::test_support::{fresh_test_world, insert_ready_full_chunk};
    use steel_utils::ChunkPos;

    #[test]
    fn targets_attacker_and_alerts_unassigned_same_type_mobs() {
        init_vanilla_registry();
        init_behaviors();
        let world_fixture = fresh_test_world("hurt_by_target_goal");
        let world = &world_fixture.world;
        insert_ready_full_chunk(world, ChunkPos::new(0, 0));

        let hunter = Arc::new(PigEntity::new(
            &vanilla_entities::PIG,
            1,
            DVec3::new(8.0, 65.0, 8.0),
            Arc::downgrade(world),
        ));
        let ally = Arc::new(PigEntity::new(
            &vanilla_entities::PIG,
            2,
            DVec3::new(9.0, 65.0, 8.0),
            Arc::downgrade(world),
        ));
        let attacker = Arc::new(CowEntity::new(
            &vanilla_entities::COW,
            3,
            DVec3::new(10.0, 65.0, 8.0),
            Arc::downgrade(world),
        ));

        let hunter_entity: SharedEntity = Arc::<PigEntity>::clone(&hunter);
        let ally_entity: SharedEntity = Arc::<PigEntity>::clone(&ally);
        let attacker_entity: SharedEntity = Arc::<CowEntity>::clone(&attacker);
        for entity in [hunter_entity, ally_entity, Arc::clone(&attacker_entity)] {
            world
                .try_add_entity(entity)
                .expect("test entity should attach to the loaded chunk");
        }

        hunter.advance_tick_count();
        hunter.set_last_hurt_by_mob(Some(&attacker_entity));
        let mut goal = HurtByTargetGoal::new().set_alert_others([]);

        assert!(goal.can_use(hunter.as_ref()));
        goal.start(hunter.as_ref());

        let Some(hunter_target) = hunter.target() else {
            panic!("hurt-by-target goal should assign the attacker");
        };
        let Some(ally_target) = ally.target() else {
            panic!("alerted same-type mob should receive the attacker");
        };
        assert_eq!(hunter_target.uuid(), attacker.uuid());
        assert_eq!(ally_target.uuid(), attacker.uuid());
    }
}
