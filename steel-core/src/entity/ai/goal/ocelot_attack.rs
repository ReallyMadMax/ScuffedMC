//! Vanilla `OcelotAttackGoal`: stalks the target slowly, sprints the last few blocks and
//! bites once a second in reach.

use glam::DVec3;

use super::selector::{Goal, GoalControls};
use crate::entity::{PathfinderMob, SharedEntity};

/// The hunter gives up on a target farther than this, squared.
const MAX_CHASE_DISTANCE_SQR: f64 = 225.0;
/// It sprints at a target closer than this, squared, but out of reach.
const SPRINT_DISTANCE_SQR: f64 = 16.0;
/// Its reach is twice its width.
const MELEE_REACH_PER_WIDTH: f32 = 2.0;
/// Vanilla's speeds: walking beyond the chase distance, sprinting near, stalking otherwise.
const WALK_SPEED: f64 = 0.8;
const SPRINT_SPEED: f64 = 1.33;
const STALK_SPEED: f64 = 0.6;
/// Ticks between bites.
const ATTACK_INTERVAL: i32 = 20;
/// The hunter watches its target at this turn speed and angle.
const LOOK_Y_MAX_ROT_SPEED: f32 = 30.0;
const LOOK_X_MAX_ROT_ANGLE: f32 = 30.0;

pub(crate) struct OcelotAttackGoal {
    target: Option<SharedEntity>,
    attack_time: i32,
}

impl OcelotAttackGoal {
    #[must_use]
    pub(crate) const fn new() -> Self {
        Self {
            target: None,
            attack_time: 0,
        }
    }
}

impl Goal for OcelotAttackGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::MOVE | GoalControls::LOOK
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        let Some(target) = mob.target() else {
            return false;
        };
        self.target = Some(target);
        true
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        let Some(target) = &self.target else {
            return false;
        };
        if !target.is_alive()
            || mob.position().distance_squared(target.position()) > MAX_CHASE_DISTANCE_SQR
        {
            return false;
        }
        !mob.mob_base().navigation().lock().is_done() || self.can_use(mob)
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        self.target = None;
        mob.mob_base().navigation().lock().stop();
    }

    fn requires_update_every_tick(&self) -> bool {
        true
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, entity: &SharedEntity) {
        let Some(target) = self.target.clone() else {
            return;
        };
        let target_position = target.position();
        mob.mob_base().controls().lock().look_control.set_look_at(
            DVec3::new(target_position.x, target.get_eye_y(), target_position.z),
            LOOK_Y_MAX_ROT_SPEED,
            LOOK_X_MAX_ROT_ANGLE,
        );
        let reach = mob.base().dimensions().width * MELEE_REACH_PER_WIDTH;
        let melee_radius_sqr = f64::from(reach * reach);
        let distance_sqr = mob.position().distance_squared(target_position);
        let speed_modifier =
            if distance_sqr > melee_radius_sqr && distance_sqr < SPRINT_DISTANCE_SQR {
                SPRINT_SPEED
            } else if distance_sqr < MAX_CHASE_DISTANCE_SQR {
                STALK_SPEED
            } else {
                WALK_SPEED
            };
        mob.move_to_pos(target_position, speed_modifier);
        self.attack_time = (self.attack_time - 1).max(0);
        if distance_sqr <= melee_radius_sqr && self.attack_time <= 0 {
            self.attack_time = ATTACK_INTERVAL;
            if let Some(world) = mob.level() {
                let _ = mob.do_hurt_target(entity, &world, &target);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use glam::DVec3;
    use steel_registry::{init_vanilla_registry, vanilla_blocks, vanilla_entities};
    use steel_utils::types::UpdateFlags;
    use steel_utils::{BlockPos, ChunkPos};

    use super::*;
    use crate::behavior::init_behaviors;
    use crate::entity::entities::{OcelotEntity, PigEntity};
    use crate::entity::{Entity, LivingEntity, Mob, next_entity_id};
    use crate::test_support::{TestWorld, fresh_test_world, insert_ready_full_chunk};

    /// Vanilla `OcelotAttackGoal.tick`'s speeds.
    const STALK_SPEED: f64 = 0.6;
    const SPRINT_SPEED: f64 = 1.33;
    /// Vanilla's attack interval.
    const ATTACK_INTERVAL: usize = 20;

    fn floor(key: &'static str) -> TestWorld {
        init_vanilla_registry();
        init_behaviors();
        let fixture = fresh_test_world(key);
        insert_ready_full_chunk(&fixture.world, ChunkPos::new(0, 0));
        for x in 0..16 {
            for z in 0..16 {
                assert!(fixture.world.set_block(
                    BlockPos::new(x, 63, z),
                    vanilla_blocks::STONE.default_state(),
                    UpdateFlags::UPDATE_ALL
                ));
            }
        }
        fixture
    }

    fn pig(fixture: &TestWorld, x: f64) -> Arc<PigEntity> {
        let pig = Arc::new(PigEntity::new(
            &vanilla_entities::PIG,
            next_entity_id(),
            DVec3::new(x, 64.0, 8.5),
            Arc::downgrade(&fixture.world),
        ));
        fixture
            .world
            .try_add_entity(Arc::<PigEntity>::clone(&pig))
            .expect("the pig attaches to the loaded chunk");
        pig.set_on_ground(true);
        pig
    }

    /// A hunter at x 1.5 targeting a pig at `target_x`.
    fn hunt(fixture: &TestWorld, target_x: f64) -> (Arc<PigEntity>, Arc<PigEntity>) {
        let hunter = pig(fixture, 1.5);
        let prey = pig(fixture, target_x);
        let prey_entity: SharedEntity = Arc::<PigEntity>::clone(&prey);
        assert!(hunter.set_target(Some(&prey_entity)));
        (hunter, prey)
    }

    fn chase_speed(fixture: &TestWorld, target_x: f64) -> f64 {
        let (hunter, _prey) = hunt(fixture, target_x);
        let entity: SharedEntity = Arc::<PigEntity>::clone(&hunter);
        let mut goal = OcelotAttackGoal::new();
        assert!(goal.can_use(hunter.as_ref()));
        goal.start(hunter.as_ref());
        goal.tick(hunter.as_ref(), &entity);
        hunter.mob_base().navigation().lock().speed_modifier()
    }

    #[test]
    fn the_hunter_stalks_far_off_and_sprints_the_last_blocks() {
        let fixture = floor("ocelot_attack_speeds");

        assert_eq!(chase_speed(&fixture, 12.5).to_bits(), STALK_SPEED.to_bits());
        assert_eq!(chase_speed(&fixture, 4.5).to_bits(), SPRINT_SPEED.to_bits());
    }

    #[test]
    fn the_hunter_slows_to_a_stalk_again_within_reach() {
        let fixture = floor("ocelot_attack_reach");
        // A pig reaches twice its 0.9 width, 1.8 blocks.
        let (hunter, _prey) = hunt(&fixture, 3.2);
        let entity: SharedEntity = Arc::<PigEntity>::clone(&hunter);
        let mut goal = OcelotAttackGoal::new();
        assert!(goal.can_use(hunter.as_ref()));
        goal.start(hunter.as_ref());
        // Between bites, which a pig could not make.
        goal.attack_time = super::ATTACK_INTERVAL;

        goal.tick(hunter.as_ref(), &entity);

        assert_eq!(
            hunter
                .mob_base()
                .navigation()
                .lock()
                .speed_modifier()
                .to_bits(),
            STALK_SPEED.to_bits()
        );
    }

    #[test]
    fn the_hunter_bites_once_a_second_in_reach() {
        let fixture = floor("ocelot_attack_bites");
        let hunter = Arc::new(OcelotEntity::new(
            &vanilla_entities::OCELOT,
            next_entity_id(),
            DVec3::new(1.5, 64.0, 8.5),
            Arc::downgrade(&fixture.world),
        ));
        fixture
            .world
            .try_add_entity(Arc::<OcelotEntity>::clone(&hunter))
            .expect("the ocelot attaches to the loaded chunk");
        let prey = pig(&fixture, 2.5);
        let prey_entity: SharedEntity = Arc::<PigEntity>::clone(&prey);
        assert!(hunter.set_target(Some(&prey_entity)));
        let entity: SharedEntity = Arc::<OcelotEntity>::clone(&hunter);
        let mut goal = OcelotAttackGoal::new();
        assert!(goal.can_use(hunter.as_ref()));
        goal.start(hunter.as_ref());
        let mut bites = 0;
        let mut health = prey.get_health();

        for _ in 0..=ATTACK_INTERVAL * 2 {
            prey.set_invulnerable_time(0);
            goal.tick(hunter.as_ref(), &entity);
            if prey.get_health() < health {
                bites += 1;
                health = prey.get_health();
            }
        }

        assert_eq!(
            bites, 3,
            "a bite at once, then every {ATTACK_INTERVAL} ticks"
        );
    }

    #[test]
    fn the_hunter_gives_up_on_prey_beyond_fifteen_blocks() {
        let fixture = floor("ocelot_attack_gives_up");
        let (hunter, prey) = hunt(&fixture, 10.5);
        let mut goal = OcelotAttackGoal::new();
        assert!(goal.can_use(hunter.as_ref()));
        assert!(goal.can_continue_to_use(hunter.as_ref()));

        assert!(prey.try_set_position(DVec3::new(15.0, 64.0, 15.0)).is_ok());
        assert!(hunter.try_set_position(DVec3::new(0.5, 64.0, 0.5)).is_ok());

        assert!(!goal.can_continue_to_use(hunter.as_ref()));
    }
}
