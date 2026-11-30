//! Vanilla `Fox`'s variants of shared goals: each holds off while the fox defends, sleeps
//! or the like, and some clear its states when they start.

use std::sync::Arc;

use steel_utils::Downcast as _;
use steel_utils::entity_events::EntityStatus;

use super::fox;
use crate::entity::ai::goal::{
    AvoidEntityGoal, BreedGoal, FloatGoal, FollowParentGoal, Goal, GoalControls, LookAtPlayerGoal,
    PanicGoal, StrollThroughVillageGoal,
};
use crate::entity::animal::PARENT_AGE_AFTER_BREEDING;
use crate::entity::entities::{FoxEntity, PolarBearEntity, WolfEntity};
use crate::entity::{
    AgeableMob, Animal, Entity, LivingEntity, Mob, MobBase, PathfinderMob, SharedEntity,
    TamableAnimal as _, entity_selector,
};
use crate::world::World;

/// Vanilla `FoxFloatGoal`: floats only in water deeper than this.
const FLOAT_DEPTH: f64 = 0.25;
/// Vanilla's avoid goals: players within this many blocks, polar bears and wolves within
/// this many...
const AVOID_PLAYER_DISTANCE: f32 = 16.0;
const AVOID_POLAR_BEAR_DISTANCE: f32 = 8.0;
const AVOID_WOLF_DISTANCE: f32 = 8.0;
/// ...fled from at these speeds.
const AVOID_WALK_SPEED: f64 = 1.6;
const AVOID_SPRINT_SPEED: f64 = 1.4;
/// Vanilla `FoxLookAtPlayerGoal(this, Player.class, 24.0F)`.
const LOOK_AT_PLAYER_DISTANCE: f64 = 24.0;
/// Vanilla `FoxStrollThroughVillageGoal(32, 200)`, whose search radius vanilla ignores.
const STROLL_THROUGH_VILLAGE_INTERVAL: i32 = 200;

/// Vanilla `FoxFloatGoal`: floats only deeper than [`FLOAT_DEPTH`], and clears the fox's
/// states when it starts.
pub(in super::super) struct FoxFloatGoal {
    inner: FloatGoal,
}

impl FoxFloatGoal {
    pub(super) fn new(mob_base: &MobBase) -> Self {
        Self {
            inner: FloatGoal::new(mob_base),
        }
    }
}

impl Goal for FoxFloatGoal {
    fn controls(&self) -> GoalControls {
        self.inner.controls()
    }

    fn requires_update_every_tick(&self) -> bool {
        self.inner.requires_update_every_tick()
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        mob.fluid_contact().water_height() > FLOAT_DEPTH || mob.is_in_lava()
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        self.inner.start(mob);
        if let Some(fox) = fox(mob) {
            fox.clear_states();
        }
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, entity: &SharedEntity) {
        self.inner.tick(mob, entity);
    }
}

/// Vanilla `FoxPanicGoal`: a defending fox does not panic.
pub(in super::super) struct FoxPanicGoal {
    inner: PanicGoal,
}

impl FoxPanicGoal {
    pub(in super::super) const fn new(speed_modifier: f64) -> Self {
        Self {
            inner: PanicGoal::new(speed_modifier),
        }
    }
}

impl Goal for FoxPanicGoal {
    fn controls(&self) -> GoalControls {
        self.inner.controls()
    }

    fn is_panic_goal(&self) -> bool {
        self.inner.is_panic_goal()
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        fox(mob).is_some_and(|fox| !fox.is_defending()) && self.inner.can_use(mob)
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
}

/// Vanilla `FoxBreedGoal`: the kit trusts the players who fed its parents.
pub(in super::super) struct FoxBreedGoal {
    inner: BreedGoal,
}

impl FoxBreedGoal {
    pub(super) const fn new(speed_modifier: f64) -> Self {
        Self {
            inner: BreedGoal::with_breed(speed_modifier, Self::breed),
        }
    }

    /// Vanilla `FoxBreedGoal.breed`: `Animal.spawnChildFromBreeding`, with the kit
    /// trusting each parent's love cause still online.
    fn breed(mob: &dyn PathfinderMob, world: &Arc<World>, partner: &dyn Animal) {
        let Some(fox) = fox(mob) else {
            return;
        };
        let Some(offspring) = fox.get_breed_offspring(world, partner) else {
            return;
        };
        let Some(kit) = offspring.downcast_ref::<FoxEntity>() else {
            return;
        };
        // Vanilla `getLoveCause` only finds love causes online in the level.
        let online = |uuid: Option<uuid::Uuid>| {
            uuid.filter(|uuid| world.players.get_by_uuid(uuid).is_some())
        };
        let animal_love_cause = online(fox.love_cause_uuid());
        let partner_love_cause = online(partner.love_cause_uuid());
        let mut love_cause = animal_love_cause;
        if let Some(cause) = animal_love_cause {
            kit.add_trusted(cause);
        } else {
            love_cause = partner_love_cause;
        }
        if let Some(cause) = partner_love_cause
            && animal_love_cause != Some(cause)
        {
            kit.add_trusted(cause);
        }
        if love_cause.is_some() {
            // TODO: Award the animals-bred stat and advancement once those foundations
            // exist.
        }
        fox.set_age(PARENT_AGE_AFTER_BREEDING);
        partner.set_age(PARENT_AGE_AFTER_BREEDING);
        fox.reset_love();
        partner.reset_love();
        kit.set_baby(true);
        if kit.try_set_position(fox.position()).is_err() {
            return;
        }
        kit.set_rotation((0.0, 0.0));
        kit.set_old_position_to_current();
        if let Err(error) = world.try_add_entity(Arc::clone(&offspring)) {
            log::error!("failed to add a fox kit to the world: {error}");
            return;
        }
        fox.broadcast_entity_event(EntityStatus::InLoveHearts);
        fox.drop_breeding_experience(world);
    }
}

impl Goal for FoxBreedGoal {
    fn controls(&self) -> GoalControls {
        self.inner.controls()
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.inner.can_use(mob)
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.inner.can_continue_to_use(mob)
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        if let Some(fox) = fox(mob) {
            fox.clear_states();
        }
        if let Some(partner) = self
            .inner
            .partner()
            .and_then(|partner| partner.downcast_ref::<FoxEntity>())
        {
            partner.clear_states();
        }
        self.inner.start(mob);
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        self.inner.stop(mob);
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, entity: &SharedEntity) {
        self.inner.tick(mob, entity);
    }
}

/// Vanilla `Fox`'s `AvoidEntityGoal`s, whose predicates read the fox.
pub(in super::super) struct FoxAvoidEntityGoal {
    inner: AvoidEntityGoal,
}

impl FoxAvoidEntityGoal {
    /// Vanilla's `AvoidEntityGoal<>(this, Player.class, 16.0F, 1.6, 1.4, ...)`: strangers
    /// who are not sneaking, unless the fox defends someone.
    pub(in super::super) fn players() -> Self {
        Self {
            inner: AvoidEntityGoal::with_targeter_selector(
                AVOID_PLAYER_DISTANCE,
                AVOID_WALK_SPEED,
                AVOID_SPRINT_SPEED,
                |target, _, fox| {
                    target.as_player().is_some()
                        && !target.is_discrete()
                        && entity_selector::no_creative_or_spectator(
                            target.as_entity_event_source(),
                        )
                        && fox
                            .and_then(|fox| fox.downcast_ref::<FoxEntity>())
                            .is_some_and(|fox| !fox.trusts(target) && !fox.is_defending())
                },
            ),
        }
    }

    /// Vanilla's `AvoidEntityGoal<>(this, Wolf.class, 8.0F, 1.6, 1.4, ...)`: untamed
    /// wolves, unless the fox defends someone.
    pub(in super::super) fn wolves() -> Self {
        Self {
            inner: AvoidEntityGoal::with_targeter_selector(
                AVOID_WOLF_DISTANCE,
                AVOID_WALK_SPEED,
                AVOID_SPRINT_SPEED,
                |target, _, fox| {
                    target
                        .downcast_ref::<WolfEntity>()
                        .is_some_and(|wolf| !wolf.is_tame())
                        && fox
                            .and_then(|fox| fox.downcast_ref::<FoxEntity>())
                            .is_some_and(|fox| !fox.is_defending())
                },
            ),
        }
    }

    /// Vanilla's `AvoidEntityGoal<>(this, PolarBear.class, 8.0F, 1.6, 1.4, ...)`.
    pub(in super::super) fn polar_bears() -> Self {
        Self {
            inner: AvoidEntityGoal::with_targeter_selector(
                AVOID_POLAR_BEAR_DISTANCE,
                AVOID_WALK_SPEED,
                AVOID_SPRINT_SPEED,
                |target, _, fox| {
                    target.downcast_ref::<PolarBearEntity>().is_some()
                        && fox
                            .and_then(|fox| fox.downcast_ref::<FoxEntity>())
                            .is_some_and(|fox| !fox.is_defending())
                },
            ),
        }
    }
}

impl Goal for FoxAvoidEntityGoal {
    fn controls(&self) -> GoalControls {
        self.inner.controls()
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.inner.can_use(mob)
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

/// Vanilla `FoxFollowParentGoal`: not while defending.
pub(in super::super) struct FoxFollowParentGoal {
    inner: FollowParentGoal,
}

impl FoxFollowParentGoal {
    pub(super) const fn new(speed_modifier: f64) -> Self {
        Self {
            inner: FollowParentGoal::new(speed_modifier),
        }
    }
}

fn is_defending(mob: &dyn PathfinderMob) -> bool {
    fox(mob).is_some_and(FoxEntity::is_defending)
}

impl Goal for FoxFollowParentGoal {
    fn controls(&self) -> GoalControls {
        self.inner.controls()
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        !is_defending(mob) && self.inner.can_use(mob)
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        !is_defending(mob) && self.inner.can_continue_to_use(mob)
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        if let Some(fox) = fox(mob) {
            fox.clear_states();
        }
        self.inner.start(mob);
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        self.inner.stop(mob);
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, entity: &SharedEntity) {
        self.inner.tick(mob, entity);
    }
}

/// Vanilla `FoxLookAtPlayerGoal`: not while face-planted or watching prey.
pub(in super::super) struct FoxLookAtPlayerGoal {
    inner: LookAtPlayerGoal,
}

impl FoxLookAtPlayerGoal {
    pub(super) fn new() -> Self {
        Self {
            inner: LookAtPlayerGoal::new(LOOK_AT_PLAYER_DISTANCE),
        }
    }
}

fn is_distracted(mob: &dyn PathfinderMob) -> bool {
    fox(mob).is_none_or(|fox| fox.is_faceplanted() || fox.is_interested())
}

impl Goal for FoxLookAtPlayerGoal {
    fn controls(&self) -> GoalControls {
        self.inner.controls()
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.inner.can_use(mob) && !is_distracted(mob)
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.inner.can_continue_to_use(mob) && !is_distracted(mob)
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

/// Vanilla `FoxStrollThroughVillageGoal`: only a fox free to move strolls.
pub(in super::super) struct FoxStrollThroughVillageGoal {
    inner: StrollThroughVillageGoal,
}

impl FoxStrollThroughVillageGoal {
    pub(super) const fn new() -> Self {
        Self {
            inner: StrollThroughVillageGoal::new(STROLL_THROUGH_VILLAGE_INTERVAL),
        }
    }

    /// Whether the fox is free to stroll.
    fn can_fox_move(mob: &dyn PathfinderMob) -> bool {
        fox(mob).is_some_and(|fox| !fox.is_sleeping() && !fox.is_sitting() && !fox.is_defending())
            && mob.target().is_none()
    }
}

impl Goal for FoxStrollThroughVillageGoal {
    fn controls(&self) -> GoalControls {
        self.inner.controls()
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.inner.can_use(mob) && Self::can_fox_move(mob)
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.inner.can_continue_to_use(mob) && Self::can_fox_move(mob)
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        if let Some(fox) = fox(mob) {
            fox.clear_states();
        }
        self.inner.start(mob);
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        self.inner.stop(mob);
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, entity: &SharedEntity) {
        self.inner.tick(mob, entity);
    }
}
