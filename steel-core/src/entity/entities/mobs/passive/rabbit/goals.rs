//! Vanilla `Rabbit`'s own goals: panicking at a run, fleeing what it fears unless it is the
//! killer bunny, and raiding ripe carrots.

use std::sync::Arc;

use glam::DVec3;
use steel_registry::RabbitVariant;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::vanilla_block_tags::BlockTag;
use steel_registry::vanilla_game_rules::MOB_GRIEFING;
use steel_registry::{level_events, vanilla_blocks, vanilla_game_events};
use steel_utils::types::UpdateFlags;
use steel_utils::{BlockPos, Downcast as _};

use super::RabbitEntity;
use crate::behavior::blocks::{CarrotBlock, CropLike as _};
use crate::entity::ai::goal::{AvoidEntityGoal, Goal, GoalControls, MoveToBlockGoal, PanicGoal};
use crate::entity::entities::WolfEntity;
use crate::entity::{Entity, LivingEntity, PathfinderMob, SharedEntity, entity_selector};
use crate::world::World;
use crate::world::game_event::GameEventContext;

/// Vanilla `RabbitAvoidEntityGoal`s: players within this many blocks...
const AVOID_PLAYER_DISTANCE: f32 = 8.0;
/// ...monsters within this many...
const AVOID_MONSTER_DISTANCE: f32 = 4.0;
/// ...and wolves within this many.
const AVOID_WOLF_DISTANCE: f32 = 10.0;
/// Rabbits flee both at a run.
const AVOID_SPEED: f64 = super::FLEE_SPEED;

/// Vanilla `RaidGardenGoal`'s `super(rabbit, 0.7F, 16)`.
const RAID_SPEED: f64 = 0.7_f32 as f64;
const RAID_SEARCH_RANGE: i32 = 16;
/// The goal waits this many checks after reaching the carrots...
const RAID_COOLDOWN: i32 = 10;
/// ...and the rabbit this many ticks before wanting to eat again.
pub(super) const MORE_CARROTS_DELAY: i32 = 40;
/// The raiding rabbit looks at the carrots at this turn speed.
const RAID_LOOK_Y_MAX_ROT_SPEED: f32 = 10.0;

/// The carrots vanilla's `instanceof CarrotBlock` raids.
const CARROTS: CarrotBlock = CarrotBlock::new(&vanilla_blocks::CARROTS);

fn rabbit(mob: &dyn PathfinderMob) -> Option<&RabbitEntity> {
    mob.downcast_ref::<RabbitEntity>()
}

/// Vanilla `Rabbit.RabbitPanicGoal`: panics, and keeps the rabbit hopping at the panic
/// speed.
pub(super) struct RabbitPanicGoal {
    inner: PanicGoal,
    speed_modifier: f64,
}

impl RabbitPanicGoal {
    pub(super) const fn new(speed_modifier: f64) -> Self {
        Self {
            inner: PanicGoal::new(speed_modifier),
            speed_modifier,
        }
    }
}

impl Goal for RabbitPanicGoal {
    fn controls(&self) -> GoalControls {
        self.inner.controls()
    }

    fn is_panic_goal(&self) -> bool {
        self.inner.is_panic_goal()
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
        if let Some(rabbit) = rabbit(mob) {
            rabbit.set_speed_modifier(self.speed_modifier);
        }
    }
}

/// Vanilla `Rabbit.RabbitAvoidEntityGoal`: flees like any animal, except the killer bunny.
pub(super) struct RabbitAvoidEntityGoal {
    inner: AvoidEntityGoal,
}

impl RabbitAvoidEntityGoal {
    /// Vanilla `RabbitAvoidEntityGoal<>(this, Player.class, 8.0F, 2.2, 2.2)`.
    pub(super) fn players() -> Self {
        Self::fleeing(AVOID_PLAYER_DISTANCE, |target| target.as_player().is_some())
    }

    /// Vanilla `RabbitAvoidEntityGoal<>(this, Wolf.class, 10.0F, 2.2, 2.2)`.
    pub(super) fn wolves() -> Self {
        Self::fleeing(AVOID_WOLF_DISTANCE, |target| {
            target.downcast_ref::<WolfEntity>().is_some()
        })
    }

    /// Vanilla `RabbitAvoidEntityGoal<>(this, Monster.class, 4.0F, 2.2, 2.2)`.
    pub(super) fn monsters() -> Self {
        Self::fleeing(AVOID_MONSTER_DISTANCE, Entity::is_monster)
    }

    fn fleeing(max_dist: f32, avoids: fn(&dyn LivingEntity) -> bool) -> Self {
        Self {
            inner: AvoidEntityGoal::with_selector(
                max_dist,
                AVOID_SPEED,
                AVOID_SPEED,
                move |target, _| {
                    avoids(target)
                        && entity_selector::no_creative_or_spectator(
                            target.as_entity_event_source(),
                        )
                },
            ),
        }
    }
}

impl Goal for RabbitAvoidEntityGoal {
    fn controls(&self) -> GoalControls {
        self.inner.controls()
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        rabbit(mob).is_some_and(|rabbit| rabbit.variant() != RabbitVariant::Evil)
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

/// Vanilla `Rabbit.RaidGardenGoal`: a hungry rabbit picks ripe carrots on farmland, then
/// nibbles an age off them once it stands in them.
///
/// Vanilla's `isValidTarget` only accepts a field while `canRaid` is unset and sets it on
/// the first match, so the raid never continues past the ticks it starts in: the rabbit only
/// eats when it already stands in the carrots it finds, and otherwise keeps walking there
/// on the path the raid started.
pub(super) struct RaidGardenGoal {
    inner: MoveToBlockGoal,
    wants_to_raid: bool,
    can_raid: bool,
}

impl RaidGardenGoal {
    pub(super) fn new() -> Self {
        Self {
            inner: MoveToBlockGoal::new(RAID_SPEED, RAID_SEARCH_RANGE, Self::is_ripe_carrot_field),
            wants_to_raid: false,
            can_raid: false,
        }
    }

    /// Farmland under fully grown carrots.
    fn is_ripe_carrot_field(level: &World, pos: BlockPos) -> bool {
        if !level
            .get_block_state(pos)
            .get_block()
            .has_tag(&BlockTag::SUPPORTS_CROPS)
        {
            return false;
        }
        let crops = level.get_block_state(pos.above());
        crops.get_block() == CARROTS.block() && CARROTS.is_max_age(crops)
    }

    /// Eats from the carrots at `pos`: the last bite clears them without drops.
    fn eat_carrots(rabbit: &RabbitEntity, world: &Arc<World>, pos: BlockPos) {
        let state = world.get_block_state(pos);
        let age = CARROTS.get_age(state);
        if age == 0 {
            world.set_block(
                pos,
                vanilla_blocks::AIR.default_state(),
                UpdateFlags::UPDATE_CLIENTS,
            );
            world.destroy_block_by_entity(pos, true, rabbit);
        } else {
            world.set_block(
                pos,
                state.set_value(CARROTS.age_property(), age - 1),
                UpdateFlags::UPDATE_CLIENTS,
            );
            world.game_event(
                &vanilla_game_events::BLOCK_CHANGE,
                pos,
                &GameEventContext::new(Some(rabbit), None),
            );
            world.level_event(
                level_events::PARTICLES_DESTROY_BLOCK,
                pos,
                level_events::encode_block_state_data(u32::from(state.0)),
                None,
            );
        }
        rabbit.set_more_carrot_ticks(MORE_CARROTS_DELAY);
    }
}

impl Goal for RaidGardenGoal {
    fn controls(&self) -> GoalControls {
        self.inner.controls()
    }

    fn requires_update_every_tick(&self) -> bool {
        self.inner.requires_update_every_tick()
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        let Some(rabbit) = rabbit(mob) else {
            return false;
        };
        if self.inner.start_cooldown() <= 0 {
            let Some(world) = mob.level() else {
                return false;
            };
            if !world.get_game_rule(&MOB_GRIEFING) {
                return false;
            }
            self.can_raid = false;
            self.wants_to_raid = rabbit.wants_more_food();
        }

        let wants_to_raid = self.wants_to_raid;
        let can_raid = &mut self.can_raid;
        self.inner.can_use_with(mob, |level, pos| {
            if !wants_to_raid || *can_raid || !Self::is_ripe_carrot_field(level, pos) {
                return false;
            }
            *can_raid = true;
            true
        })
    }

    fn can_continue_to_use(&mut self, _mob: &dyn PathfinderMob) -> bool {
        false
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        self.inner.start(mob);
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, entity: &SharedEntity) {
        self.inner.tick(mob, entity);
        let field = self.inner.block_pos();
        mob.mob_base().controls().lock().look_control.set_look_at(
            DVec3::new(
                f64::from(field.x()) + 0.5,
                f64::from(field.y() + 1),
                f64::from(field.z()) + 0.5,
            ),
            RAID_LOOK_Y_MAX_ROT_SPEED,
            mob.max_head_x_rot(),
        );
        if !self.inner.is_reached_target() {
            return;
        }
        let crops_pos = field.above();
        if let (Some(rabbit), Some(world)) = (rabbit(mob), mob.level())
            && self.can_raid
            && world.get_block_state(crops_pos).get_block() == CARROTS.block()
        {
            Self::eat_carrots(rabbit, &world, crops_pos);
        }
        self.can_raid = false;
        self.inner.set_start_cooldown(RAID_COOLDOWN);
    }
}
