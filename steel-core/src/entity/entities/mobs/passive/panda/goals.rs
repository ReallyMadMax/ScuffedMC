//! Vanilla `Panda`'s own goals: panicking, breeding by bamboo, fighting, avoiding,
//! sitting to eat, lying on its back, sneezing, looking at players and rolling.

use glam::DVec3;
use steel_math::{DEG_TO_RAD, trig};
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::item_stack::ItemStack;
use steel_registry::vanilla_damage_type_tags::DamageTypeTag;
use steel_registry::vanilla_item_tags::ItemTag;
use steel_registry::{REGISTRY, TaggedRegistryExt as _, vanilla_blocks};
use steel_utils::{BlockPos, Downcast as _, Identifier, TICKS_PER_SECOND};

use super::{PandaEntity, TOTAL_UNHAPPY_TIME};
use crate::entity::ai::control::{DEFAULT_LOOK_X_MAX_ROT_ANGLE, DEFAULT_LOOK_Y_MAX_ROT_SPEED};
use crate::entity::ai::goal::{
    AvoidEntityGoal, BreedGoal, FloatGoal, FollowParentGoal, Goal, GoalControls, HurtByTargetGoal,
    MeleeAttackGoal, PanicGoal, RandomLookAroundGoal, TemptGoal, WaterAvoidingRandomStrollGoal,
    reduced_tick_delay,
};
use crate::entity::ai::targeting::TargetingConditions;
use crate::entity::entities::ItemEntity;
use crate::entity::{AgeableMob, Entity as _, Mob, MobBase, PathfinderMob, SharedEntity};

/// Vanilla `Panda.registerGoals` priorities and speeds.
const FLOAT_PRIORITY: i32 = 0;
const PANIC_PRIORITY: i32 = 2;
const PANIC_SPEED: f64 = 2.0;
const BREED_PRIORITY: i32 = 2;
const ATTACK_PRIORITY: i32 = 3;
const ATTACK_SPEED: f64 = 1.2_f32 as f64;
const TEMPT_PRIORITY: i32 = 4;
const AVOID_PRIORITY: i32 = 6;
const AVOID_PLAYER_DISTANCE: f32 = 8.0;
const AVOID_MONSTER_DISTANCE: f32 = 4.0;
const AVOID_SPEED: f64 = 2.0;
const SIT_PRIORITY: i32 = 7;
const LIE_ON_BACK_PRIORITY: i32 = 8;
const SNEEZE_PRIORITY: i32 = 8;
const LOOK_AT_PLAYER_PRIORITY: i32 = 9;
const LOOK_AT_PLAYER_DISTANCE: f64 = 6.0;
const RANDOM_LOOK_AROUND_PRIORITY: i32 = 10;
const ROLL_PRIORITY: i32 = 12;
const FOLLOW_PARENT_PRIORITY: i32 = 13;
const FOLLOW_PARENT_SPEED: f64 = 1.25;
const STROLL_PRIORITY: i32 = 14;
const HURT_BY_PRIORITY: i32 = 1;
const DEFAULT_SPEED: f64 = 1.0;

/// Vanilla `PandaBreedGoal`: bamboo must grow this far around, at the panda's height or up
/// to two blocks above...
const BAMBOO_SEARCH_RADIUS: i32 = 8;
const BAMBOO_SEARCH_HEIGHT: i32 = 3;
/// ...or it sulks, at most once in this many ticks, at the closest player this near.
const UNHAPPY_COOLDOWN_TICKS: i32 = 600;
const BREED_TARGETING_RANGE: f64 = 8.0;

/// Vanilla `PandaSitGoal`: food this far around draws the panda over...
const SIT_FOOD_SEARCH_RANGE: f64 = 6.0;
const SIT_FOOD_WALK_RANGE: f64 = 8.0;
const SIT_WALK_SPEED: f64 = 1.2_f32 as f64;
/// ...and after dropping what it held it waits ten to sixty seconds, or up to 160 when
/// not lazy.
const LAZY_SIT_WAIT_SECONDS: i32 = 50;
const SIT_WAIT_SECONDS: i32 = 150;
const MIN_SIT_WAIT_SECONDS: i32 = 10;
/// Vanilla's sit and lie-on-back goals end one goal tick in these many.
const STOP_CHANCE: i32 = 600;
const LAZY_STOP_CHANCE: i32 = 2000;
const STOP_ROLL: i32 = 1;

/// Vanilla `PandaLieOnBackGoal` lies down one goal tick in this many...
const LIE_ON_BACK_CHANCE: i32 = 400;
/// ...and waits this long after getting up.
const LIE_ON_BACK_COOLDOWN_TICKS: i32 = 200;

/// Vanilla `PandaSneezeGoal`: weak cubs sneeze one goal tick in this many, others in the
/// second.
const WEAK_SNEEZE_CHANCE: i32 = 500;
const SNEEZE_CHANCE: i32 = 6000;
const SNEEZE_ROLL: i32 = 1;

/// Vanilla `PandaRollGoal`: playful pandas roll one goal tick in this many, others in the
/// second, unless the ground just ahead is missing.
const PLAYFUL_ROLL_CHANCE: i32 = 60;
const ROLL_CHANCE: i32 = 500;
const ROLL_ROLL: i32 = 1;
/// A facing component past this steps one block that way.
const ROLL_STEP_THRESHOLD: f32 = 0.5;

/// Vanilla `LookAtPlayerGoal`'s default chance and look time.
const LOOK_AT_PLAYER_PROBABILITY: f32 = 0.02;
const LOOK_TIME_MIN: i32 = 40;
const LOOK_TIME_SPREAD: i32 = 40;
const UNBOUNDED_PLAYER_SEARCH_DISTANCE: f64 = -1.0;

static PANIC_ENVIRONMENTAL_CAUSES: Identifier = DamageTypeTag::PANIC_ENVIRONMENTAL_CAUSES;

fn panda(mob: &dyn PathfinderMob) -> Option<&PandaEntity> {
    mob.downcast_ref::<PandaEntity>()
}

fn panda_can_perform_action(mob: &dyn PathfinderMob) -> bool {
    panda(mob).is_some_and(PandaEntity::can_perform_action)
}

/// Vanilla `Goal.reducedTickDelay` chance: one goal tick in `ticks`, rolling `roll`.
fn one_in_reduced(ticks: i32, roll: i32) -> bool {
    rand::random_range(0..reduced_tick_delay(ticks)) == roll
}

/// Vanilla `Panda.registerGoals`.
pub(super) fn register_goals(mob_base: &MobBase) {
    {
        let mut goal_selector = mob_base.goal_selector().lock();
        goal_selector.add_goal(FLOAT_PRIORITY, FloatGoal::new(mob_base));
        goal_selector.add_goal(
            PANIC_PRIORITY,
            PandaPanicGoal {
                inner: PanicGoal::with_panic_causes(PANIC_SPEED, |_| &PANIC_ENVIRONMENTAL_CAUSES),
            },
        );
        goal_selector.add_goal(
            BREED_PRIORITY,
            PandaBreedGoal {
                inner: BreedGoal::new(DEFAULT_SPEED),
                unhappy_cooldown: 0,
            },
        );
        goal_selector.add_goal(
            ATTACK_PRIORITY,
            PandaAttackGoal {
                inner: MeleeAttackGoal::new(ATTACK_SPEED, true),
            },
        );
        goal_selector.add_goal(
            TEMPT_PRIORITY,
            TemptGoal::new(
                DEFAULT_SPEED,
                |item_stack| {
                    REGISTRY
                        .items
                        .is_in_tag(item_stack.item(), &ItemTag::PANDA_FOOD)
                },
                false,
            ),
        );
        goal_selector.add_goal(
            AVOID_PRIORITY,
            PandaAvoidGoal {
                inner: AvoidEntityGoal::with_selector(
                    AVOID_PLAYER_DISTANCE,
                    AVOID_SPEED,
                    AVOID_SPEED,
                    |target, _| target.as_player().is_some() && !target.is_spectator(),
                ),
            },
        );
        goal_selector.add_goal(
            AVOID_PRIORITY,
            PandaAvoidGoal {
                inner: AvoidEntityGoal::with_selector(
                    AVOID_MONSTER_DISTANCE,
                    AVOID_SPEED,
                    AVOID_SPEED,
                    |target, _| target.as_monster().is_some() && !target.is_spectator(),
                ),
            },
        );
        goal_selector.add_goal(SIT_PRIORITY, PandaSitGoal { cooldown: 0 });
        goal_selector.add_goal(LIE_ON_BACK_PRIORITY, PandaLieOnBackGoal { cooldown: 0 });
        goal_selector.add_goal(SNEEZE_PRIORITY, PandaSneezeGoal);
        goal_selector.add_goal(LOOK_AT_PLAYER_PRIORITY, PandaLookAtPlayerGoal::new());
        goal_selector.add_goal(RANDOM_LOOK_AROUND_PRIORITY, RandomLookAroundGoal::new());
        goal_selector.add_goal(ROLL_PRIORITY, PandaRollGoal);
        goal_selector.add_goal(
            FOLLOW_PARENT_PRIORITY,
            FollowParentGoal::new(FOLLOW_PARENT_SPEED),
        );
        goal_selector.add_goal(
            STROLL_PRIORITY,
            WaterAvoidingRandomStrollGoal::new(DEFAULT_SPEED),
        );
    }
    mob_base.target_selector().lock().add_goal(
        HURT_BY_PRIORITY,
        PandaHurtByTargetGoal {
            inner: HurtByTargetGoal::new()
                .set_alert_others([])
                .with_alert_other(PandaHurtByTargetGoal::alert_other),
        },
    );
}

/// Vanilla `PandaPanicGoal`: a panda that sat down stops running.
struct PandaPanicGoal {
    inner: PanicGoal,
}

impl Goal for PandaPanicGoal {
    fn controls(&self) -> GoalControls {
        self.inner.controls()
    }

    fn is_panic_goal(&self) -> bool {
        true
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.inner.can_use(mob)
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        if panda(mob).is_some_and(PandaEntity::is_sitting) {
            mob.mob_base().navigation().lock().stop();
            return false;
        }
        self.inner.can_continue_to_use(mob)
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        self.inner.start(mob);
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        self.inner.stop(mob);
    }
}

/// Vanilla `PandaBreedGoal`: pandas only breed with bamboo growing nearby, and sulk at
/// the closest player otherwise.
struct PandaBreedGoal {
    inner: BreedGoal,
    unhappy_cooldown: i32,
}

impl PandaBreedGoal {
    /// Vanilla `canFindBamboo`: bamboo on the square rings around the panda, nearest
    /// first, at its height and up to two blocks above.
    fn can_find_bamboo(panda: &PandaEntity) -> bool {
        let Some(world) = panda.level() else {
            return false;
        };
        let panda_pos = panda.block_position();
        for y_offset in 0..BAMBOO_SEARCH_HEIGHT {
            for radius in 0..BAMBOO_SEARCH_RADIUS {
                let mut x = 0;
                while x <= radius {
                    let mut z = if x < radius && x > -radius { radius } else { 0 };
                    while z <= radius {
                        let pos = panda_pos.offset(x, y_offset, z);
                        if world.get_block_state(pos).get_block() == &vanilla_blocks::BAMBOO {
                            return true;
                        }
                        z = if z > 0 { -z } else { 1 - z };
                    }
                    x = if x > 0 { -x } else { 1 - x };
                }
            }
        }
        false
    }
}

impl Goal for PandaBreedGoal {
    fn controls(&self) -> GoalControls {
        self.inner.controls()
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        let Some(panda) = panda(mob) else {
            return false;
        };
        if !self.inner.can_use(mob) || panda.unhappy_counter() != 0 {
            return false;
        }
        if Self::can_find_bamboo(panda) {
            return true;
        }
        if self.unhappy_cooldown <= panda.tick_count() {
            panda.set_unhappy_counter(TOTAL_UNHAPPY_TIME);
            self.unhappy_cooldown = panda.tick_count() + UNHAPPY_COOLDOWN_TICKS;
            if panda.is_effective_ai()
                && let Some(world) = panda.level()
            {
                let targeting = TargetingConditions::for_non_combat().range(BREED_TARGETING_RANGE);
                let position = panda.position();
                let player = world
                    .nearest_player(
                        DVec3::new(position.x, panda.get_eye_y(), position.z),
                        UNBOUNDED_PLAYER_SEARCH_DISTANCE,
                        |player| targeting.test(world.as_ref(), Some(mob), player),
                    )
                    .map(|player| -> SharedEntity { player });
                panda.set_look_at(player);
            }
        }
        false
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.inner.can_continue_to_use(mob)
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        self.inner.start(mob);
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        self.inner.stop(mob);
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, entity: &SharedEntity) {
        self.inner.tick(mob, entity);
    }
}

/// Vanilla `PandaAttackGoal`: only a panda free to act goes for its target.
struct PandaAttackGoal {
    inner: MeleeAttackGoal,
}

impl Goal for PandaAttackGoal {
    fn controls(&self) -> GoalControls {
        self.inner.controls()
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        panda_can_perform_action(mob) && self.inner.can_use(mob)
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.inner.can_continue_to_use(mob)
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        self.inner.start(mob);
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        self.inner.stop(mob);
    }

    fn requires_update_every_tick(&self) -> bool {
        self.inner.requires_update_every_tick()
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, entity: &SharedEntity) {
        self.inner.tick(mob, entity);
    }
}

/// Vanilla `PandaAvoidGoal`: worried pandas free to act keep away.
struct PandaAvoidGoal {
    inner: AvoidEntityGoal,
}

impl Goal for PandaAvoidGoal {
    fn controls(&self) -> GoalControls {
        self.inner.controls()
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        panda(mob).is_some_and(|panda| panda.is_worried() && panda.can_perform_action())
            && self.inner.can_use(mob)
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.inner.can_continue_to_use(mob)
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        self.inner.start(mob);
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        self.inner.stop(mob);
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, entity: &SharedEntity) {
        self.inner.tick(mob, entity);
    }
}

/// Vanilla `PandaHurtByTargetGoal`: aggressive pandas join a hurt panda's fight; a panda
/// given bamboo, or one that is not aggressive once it bit, lets the fight go.
struct PandaHurtByTargetGoal {
    inner: HurtByTargetGoal,
}

impl PandaHurtByTargetGoal {
    fn alert_other(_mob: &dyn PathfinderMob, other: &dyn Mob, hurt_by_mob: &SharedEntity) {
        if other.is::<PandaEntity>() && other.is_aggressive() {
            let _ = other.set_target(Some(hurt_by_mob));
        }
    }
}

impl Goal for PandaHurtByTargetGoal {
    fn controls(&self) -> GoalControls {
        self.inner.controls()
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.inner.can_use(mob)
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        if panda(mob).is_some_and(|panda| panda.got_bamboo() || panda.did_bite()) {
            let _ = mob.set_target(None);
            return false;
        }
        self.inner.can_continue_to_use(mob)
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        self.inner.start(mob);
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        self.inner.stop(mob);
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, entity: &SharedEntity) {
        self.inner.tick(mob, entity);
    }
}

/// Vanilla `PandaSitGoal`: a panda with food, or food it can reach on the ground, sits
/// down to eat it, dropping the leftovers when it gets up.
struct PandaSitGoal {
    cooldown: i32,
}

impl PandaSitGoal {
    fn food_around(panda: &PandaEntity, range: f64) -> Vec<SharedEntity> {
        let Some(world) = panda.level() else {
            return Vec::new();
        };
        let area = panda.bounding_box().inflate_xyz(range, range, range);
        world.get_entities_in_aabb_matching(&area, |entity| {
            entity
                .downcast_ref::<ItemEntity>()
                .is_some_and(PandaEntity::can_pick_up_and_eat)
        })
    }

    /// Vanilla's `canContinueToUse` of the sit and lie-on-back goals.
    fn keeps_going(panda: &PandaEntity) -> bool {
        !panda.is_in_water()
            && (panda.is_lazy() || !one_in_reduced(STOP_CHANCE, STOP_ROLL))
            && !one_in_reduced(LAZY_STOP_CHANCE, STOP_ROLL)
    }
}

impl Goal for PandaSitGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::MOVE
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        let Some(panda) = panda(mob) else {
            return false;
        };
        if self.cooldown > panda.tick_count()
            || AgeableMob::is_baby(panda)
            || panda.is_in_water()
            || !panda.can_perform_action()
            || panda.unhappy_counter() > 0
        {
            return false;
        }
        !panda.main_hand().is_empty() || !Self::food_around(panda, SIT_FOOD_SEARCH_RANGE).is_empty()
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        panda(mob).is_some_and(Self::keeps_going)
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, _entity: &SharedEntity) {
        if let Some(panda) = panda(mob)
            && !panda.is_sitting()
            && !panda.main_hand().is_empty()
        {
            panda.try_to_sit();
        }
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        let Some(panda) = panda(mob) else {
            return;
        };
        if panda.main_hand().is_empty() {
            if let Some(food) = Self::food_around(panda, SIT_FOOD_WALK_RANGE).first() {
                // Vanilla `moveTo(Entity, speed)` paths to within a block of it.
                let path = panda.create_path_to(food.block_position(), 1);
                panda.move_to_path(path, SIT_WALK_SPEED);
            }
        } else {
            panda.try_to_sit();
        }
        self.cooldown = 0;
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        let Some(panda) = panda(mob) else {
            return;
        };
        let held = panda.main_hand();
        if !held.is_empty() {
            panda.spawn_at_location(held, 0.0);
            panda.set_main_hand(ItemStack::empty());
            let wait_seconds = if panda.is_lazy() {
                rand::random_range(0..LAZY_SIT_WAIT_SECONDS) + MIN_SIT_WAIT_SECONDS
            } else {
                rand::random_range(0..SIT_WAIT_SECONDS) + MIN_SIT_WAIT_SECONDS
            };
            self.cooldown = panda.tick_count() + wait_seconds * TICKS_PER_SECOND;
        }
        panda.sit(false);
    }
}

/// Vanilla `PandaLieOnBackGoal`: lazy pandas lie on their backs now and then.
struct PandaLieOnBackGoal {
    cooldown: i32,
}

impl Goal for PandaLieOnBackGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::EMPTY
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        panda(mob).is_some_and(|panda| {
            self.cooldown < panda.tick_count()
                && panda.is_lazy()
                && panda.can_perform_action()
                && one_in_reduced(LIE_ON_BACK_CHANCE, STOP_ROLL)
        })
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        panda(mob).is_some_and(PandaSitGoal::keeps_going)
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        if let Some(panda) = panda(mob) {
            panda.set_on_back(true);
        }
        self.cooldown = 0;
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        if let Some(panda) = panda(mob) {
            panda.set_on_back(false);
            self.cooldown = panda.tick_count() + LIE_ON_BACK_COOLDOWN_TICKS;
        }
    }
}

/// Vanilla `PandaSneezeGoal`: cubs sneeze now and then, weak ones often.
struct PandaSneezeGoal;

impl Goal for PandaSneezeGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::EMPTY
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        let Some(panda) = panda(mob) else {
            return false;
        };
        if !AgeableMob::is_baby(panda) || !panda.can_perform_action() {
            return false;
        }
        (panda.is_weak() && one_in_reduced(WEAK_SNEEZE_CHANCE, SNEEZE_ROLL))
            || one_in_reduced(SNEEZE_CHANCE, SNEEZE_ROLL)
    }

    fn can_continue_to_use(&mut self, _mob: &dyn PathfinderMob) -> bool {
        false
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        if let Some(panda) = panda(mob) {
            panda.sneeze(true);
        }
    }
}

/// Vanilla `PandaLookAtPlayerGoal`: `LookAtPlayerGoal`, keeping a player the breed goal
/// singled out, and only while the panda is free to act.
struct PandaLookAtPlayerGoal {
    look_time: i32,
    look_at_context: TargetingConditions,
}

impl PandaLookAtPlayerGoal {
    const fn new() -> Self {
        Self {
            look_time: 0,
            look_at_context: TargetingConditions::for_non_combat().range(LOOK_AT_PLAYER_DISTANCE),
        }
    }
}

impl Goal for PandaLookAtPlayerGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::LOOK
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        let Some(panda) = panda(mob) else {
            return false;
        };
        if rand::random::<f32>() >= LOOK_AT_PLAYER_PROBABILITY {
            return false;
        }
        if panda.look_at().is_none()
            && let Some(world) = panda.level()
        {
            let position = panda.position();
            let player = world
                .nearest_player(
                    DVec3::new(position.x, panda.get_eye_y(), position.z),
                    UNBOUNDED_PLAYER_SEARCH_DISTANCE,
                    |player| {
                        !mob.has_indirect_passenger(player)
                            && self.look_at_context.test(world.as_ref(), Some(mob), player)
                    },
                )
                .map(|player| -> SharedEntity { player });
            panda.set_look_at(player);
        }
        panda.can_perform_action() && panda.look_at().is_some()
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        let Some(look_at) = panda(mob).and_then(PandaEntity::look_at) else {
            return false;
        };
        look_at.is_alive()
            && mob.position().distance_squared(look_at.position())
                <= LOOK_AT_PLAYER_DISTANCE * LOOK_AT_PLAYER_DISTANCE
            && self.look_time > 0
    }

    fn start(&mut self, _mob: &dyn PathfinderMob) {
        self.look_time =
            reduced_tick_delay(LOOK_TIME_MIN + rand::random_range(0..LOOK_TIME_SPREAD));
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        if let Some(panda) = panda(mob) {
            panda.set_look_at(None);
        }
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, _entity: &SharedEntity) {
        let Some(look_at) = panda(mob).and_then(PandaEntity::look_at) else {
            return;
        };
        if !look_at.is_alive() {
            return;
        }
        let position = look_at.position();
        mob.mob_base().controls().lock().look_control.set_look_at(
            DVec3::new(position.x, look_at.get_eye_y(), position.z),
            DEFAULT_LOOK_Y_MAX_ROT_SPEED,
            DEFAULT_LOOK_X_MAX_ROT_ANGLE,
        );
        self.look_time -= 1;
    }
}

/// Vanilla `PandaRollGoal`: cubs and playful pandas roll over, always off a ledge
/// ahead, otherwise now and then.
struct PandaRollGoal;

impl PandaRollGoal {
    /// Vanilla `Mth.sign` of a facing component past [`ROLL_STEP_THRESHOLD`].
    fn step(direction: f32) -> i32 {
        if direction.abs() <= ROLL_STEP_THRESHOLD {
            0
        } else if direction > 0.0 {
            1
        } else {
            -1
        }
    }
}

impl Goal for PandaRollGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::MOVE | GoalControls::LOOK | GoalControls::JUMP
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        let Some(panda) = panda(mob) else {
            return false;
        };
        if !(AgeableMob::is_baby(panda) || panda.is_playful()) || !panda.on_ground() {
            return false;
        }
        if !panda.can_perform_action() {
            return false;
        }
        let angle = panda.rotation().0 * DEG_TO_RAD;
        let x_step = Self::step(-trig::sin(angle));
        let z_step = Self::step(trig::cos(angle));
        let ahead: BlockPos = panda.block_position().offset(x_step, -1, z_step);
        if panda
            .level()
            .is_some_and(|world| world.get_block_state(ahead).is_air())
        {
            return true;
        }
        (panda.is_playful() && one_in_reduced(PLAYFUL_ROLL_CHANCE, ROLL_ROLL))
            || one_in_reduced(ROLL_CHANCE, ROLL_ROLL)
    }

    fn can_continue_to_use(&mut self, _mob: &dyn PathfinderMob) -> bool {
        false
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        if let Some(panda) = panda(mob) {
            panda.roll(true);
        }
    }

    fn is_interruptable(&self) -> bool {
        false
    }
}
