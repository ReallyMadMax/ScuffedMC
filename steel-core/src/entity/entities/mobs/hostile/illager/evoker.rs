//! Vanilla `Evoker`: a spellcasting illager that raises fangs from the ground, summons
//! vexes, and turns blue sheep red.

use std::f32::consts::{PI, TAU};
use std::sync::{Arc, Weak};

use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_macros::entity_behavior;
use steel_registry::DyeColor;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::entity_type::EntityTypeRef;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_entity_data::EvokerEntityData;
use steel_registry::vanilla_game_rules::MOB_GRIEFING;
use steel_registry::{sound_events, vanilla_entities, vanilla_game_events};
use steel_utils::axis::Axis;
use steel_utils::locks::SyncMutex;
use steel_utils::{BlockPos, Direction, Downcast as _, DowncastType, DowncastTypeKey};

use super::spellcaster::{
    CasterLookup, IllagerSpell, SpellKind, SpellTiming, SpellcasterCastingSpellGoal,
    SpellcasterIllager, SpellcasterState, UseSpellGoal, default_spell_can_use,
};
use super::{illager_can_attack, illager_considers_ally};
use crate::behavior::{BLOCK_BEHAVIORS, BlockCollisionContext};
use crate::entity::ai::goal::{
    AvoidEntityGoal, FloatGoal, HurtByTargetGoal, LookAtPlayerGoal, NearestAttackableTargetGoal,
    RandomStrollGoal,
};
use crate::entity::ai::targeting::TargetingConditions;
use crate::entity::entities::{EvokerFangsEntity, SheepEntity, VexEntity};
use crate::entity::raid::goals::register_raider_goals;
use crate::entity::raid::raider_entity;
use crate::entity::{
    ENTITIES, Entity, EntityBase, EntityBaseLoad, EntitySpawnReason, LivingEntity,
    LivingEntityBase, Mob as _, MobBase, Monster, OwnableEntity as _, PathfinderMob, RaiderBase,
    SharedEntity, SpawnRule, next_entity_id,
};
use crate::world::game_event::GameEventContext;
use crate::world::{LevelReader as _, World};

/// Vanilla `xpReward = 10`.
const XP_REWARD: i32 = 10;
const AVOID_DISTANCE: f32 = 8.0;
const AVOID_WALK_SPEED: f64 = 0.6;
const AVOID_SPRINT_SPEED: f64 = 1.0;
const STROLL_SPEED: f64 = 0.6;
const LOOK_AT_PLAYER_DISTANCE: f64 = 3.0;
const LOOK_AT_PLAYER_PROBABILITY: f32 = 1.0;
const LOOK_AT_MOB_DISTANCE: f64 = 8.0;
const LOOK_AT_MOB_PROBABILITY: f32 = 0.02;
/// Vanilla `setUnseenMemoryTicks(300)`.
const UNSEEN_MEMORY_TICKS: i32 = 300;

/// Vanilla `EvokerAttackSpellGoal`: fangs in rings when the target is within 3 blocks,
/// else a line of 16 toward it.
const FANGS_CASTING_TIME: i32 = 40;
const FANGS_CASTING_INTERVAL: i32 = 100;
const CLOSE_FANGS_DISTANCE_SQR: f64 = 9.0;
const INNER_RING_COUNT: i32 = 5;
const INNER_RING_RADIUS: f64 = 1.5;
const INNER_RING_STEP: f32 = PI * 0.4;
const OUTER_RING_COUNT: i32 = 8;
const OUTER_RING_RADIUS: f64 = 2.5;
const OUTER_RING_OFFSET: f32 = TAU / 5.0;
const OUTER_RING_DELAY: i32 = 3;
const LINE_COUNT: i32 = 16;
const LINE_SPACING: f64 = 1.25;

/// Vanilla `EvokerSummonSpellGoal`: three vexes, while fewer than 1 to 8 are near.
const SUMMON_CASTING_TIME: i32 = 100;
const SUMMON_CASTING_INTERVAL: i32 = 340;
const VEX_COUNT_RANGE: f64 = 16.0;
const VEX_ROLL: i32 = 8;
const VEXES_PER_CAST: i32 = 3;
const VEX_SPREAD: i32 = 5;
const VEX_OFFSET: i32 = 2;
/// Vanilla `setLimitedLife(20 * (30 + random.nextInt(90)))`.
const VEX_MIN_LIFE_SECONDS: i32 = 30;
const VEX_LIFE_SPREAD_SECONDS: i32 = 90;
const TICKS_PER_SECOND: i32 = 20;

/// Vanilla `EvokerWololoSpellGoal`: blue sheep within 16 blocks (4 up or down).
const WOLOLO_WARMUP_TIME: i32 = 40;
const WOLOLO_CASTING_TIME: i32 = 60;
const WOLOLO_CASTING_INTERVAL: i32 = 140;
const WOLOLO_RANGE: f64 = 16.0;
const WOLOLO_HEIGHT: f64 = 4.0;

/// Vanilla `Evoker`.
#[entity_behavior(class = "Evoker", spawn_rule)]
pub struct EvokerEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    raider_base: RaiderBase,
    entity_data: SyncMutex<EvokerEntityData>,
    spellcaster: SyncMutex<SpellcasterState>,
    /// Vanilla `wololoTarget`.
    wololo_target: SyncMutex<Option<SharedEntity>>,
}

// SAFETY: The owner-scoped type key uniquely identifies EvokerEntity.
unsafe impl DowncastType for EvokerEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/evoker");
}

fn evoker_of(mob: &dyn PathfinderMob) -> Option<&EvokerEntity> {
    mob.downcast_ref::<EvokerEntity>()
}

const CASTER: CasterLookup = |mob| evoker_of(mob).map(|evoker| evoker as &dyn SpellcasterIllager);

impl EvokerEntity {
    pub(crate) const SPAWN_RULE: SpawnRule = <Self as Monster>::check_monster_spawn_rules;

    /// Creates a new evoker.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Loads a saved evoker.
    #[must_use]
    pub fn from_saved(entity_type: EntityTypeRef, load: EntityBaseLoad) -> Self {
        Self::new_with_base(
            EntityBase::from_load(load, entity_type.dimensions),
            entity_type,
        )
    }

    fn new_with_base(base: EntityBase, entity_type: EntityTypeRef) -> Self {
        let living_base = LivingEntityBase::new(entity_type);
        let mob_base = MobBase::new();
        let mut entity_data = EvokerEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);
        register_raider_goals(&mob_base);
        {
            let mut goals = mob_base.goal_selector().lock();
            goals.add_goal(0, FloatGoal::new(&mob_base));
            goals.add_goal(
                1,
                SpellcasterCastingSpellGoal::new(CASTER, |mob| {
                    mob.target().or_else(|| {
                        evoker_of(mob).and_then(|evoker| evoker.wololo_target.lock().clone())
                    })
                }),
            );
            goals.add_goal(
                2,
                AvoidEntityGoal::with_selector(
                    AVOID_DISTANCE,
                    AVOID_WALK_SPEED,
                    AVOID_SPRINT_SPEED,
                    |target, _| target.as_player().is_some(),
                ),
            );
            goals.add_goal(
                3,
                AvoidEntityGoal::with_selector(
                    AVOID_DISTANCE,
                    AVOID_WALK_SPEED,
                    AVOID_SPRINT_SPEED,
                    |target, _| target.entity_type() == &vanilla_entities::CREAKING,
                ),
            );
            goals.add_goal(4, UseSpellGoal::new(SummonSpell, CASTER));
            goals.add_goal(5, UseSpellGoal::new(FangsSpell, CASTER));
            goals.add_goal(6, UseSpellGoal::new(WololoSpell, CASTER));
            goals.add_goal(8, RandomStrollGoal::new(STROLL_SPEED));
            goals.add_goal(
                9,
                LookAtPlayerGoal::new_with_probability(
                    LOOK_AT_PLAYER_DISTANCE,
                    LOOK_AT_PLAYER_PROBABILITY,
                ),
            );
            goals.add_goal(
                10,
                LookAtPlayerGoal::new_for_living_entities(
                    LOOK_AT_MOB_DISTANCE,
                    LOOK_AT_MOB_PROBABILITY,
                    |living, _| living.as_mob().is_some(),
                ),
            );
        }
        {
            let mut targets = mob_base.target_selector().lock();
            targets.add_goal(
                1,
                HurtByTargetGoal::new()
                    .with_ignored_raiders()
                    .set_alert_others([]),
            );
            targets.add_goal(
                2,
                NearestAttackableTargetGoal::new_for_players(true, |_, _| true)
                    .with_unseen_memory_ticks(UNSEEN_MEMORY_TICKS),
            );
            // Vanilla `AbstractVillager`; every Steel merchant is one.
            targets.add_goal(
                3,
                NearestAttackableTargetGoal::new(false, |target, _| target.as_merchant().is_some())
                    .with_unseen_memory_ticks(UNSEEN_MEMORY_TICKS),
            );
            targets.add_goal(
                3,
                NearestAttackableTargetGoal::new(false, |target, _| {
                    target.entity_type() == &vanilla_entities::IRON_GOLEM
                }),
            );
        }
        let evoker = Self {
            base,
            entity_type,
            living_base,
            mob_base,
            raider_base: RaiderBase::new(),
            entity_data: SyncMutex::new(entity_data),
            spellcaster: SyncMutex::new(SpellcasterState::new()),
            wololo_target: SyncMutex::new(None),
        };
        evoker.set_xp_reward(XP_REWARD);
        evoker
    }

    /// Vanilla `Evoker.considersEntityAsAlly`: itself, illager friends, and the vexes it
    /// or a friend summoned.
    fn evoker_considers_ally(&self, other: &dyn Entity) -> bool {
        if other.id() == self.id() || illager_considers_ally(other) {
            return true;
        }
        let Some(vex) = other.downcast_ref::<VexEntity>() else {
            return false;
        };
        vex.root_owner()
            .is_some_and(|root| root.id() == self.id() || illager_considers_ally(root.as_ref()))
    }

    /// Vanilla `createSpellEntity`: fangs on the first sturdy ground from `max_y` down to
    /// below `min_y`.
    #[expect(
        clippy::too_many_arguments,
        reason = "mirrors vanilla's createSpellEntity parameters"
    )]
    fn create_spell_entity(
        &self,
        world: &Arc<World>,
        entity: &SharedEntity,
        x: f64,
        z: f64,
        (min_y, max_y): (f64, f64),
        angle: f32,
        delay_ticks: i32,
    ) {
        let mut pos = BlockPos::containing(x, max_y, z);
        let mut top_offset = 0.0;
        let mut success = false;
        loop {
            let below = pos.below();
            let below_state = world.get_block_state(below);
            if world.is_face_sturdy(below_state, below, Direction::Up) {
                let state = world.get_block_state(pos);
                if !state.is_air() {
                    let shape = BLOCK_BEHAVIORS
                        .get_behavior(state.get_block())
                        .get_collision_shape(
                            state,
                            world.as_ref(),
                            pos,
                            BlockCollisionContext::empty(),
                        );
                    if !shape.is_empty() {
                        top_offset = shape.max(Axis::Y);
                    }
                }
                success = true;
                break;
            }
            pos = pos.below();
            if pos.y() < min_y.floor() as i32 - 1 {
                break;
            }
        }
        if !success {
            return;
        }
        let position = DVec3::new(x, f64::from(pos.y()) + top_offset, z);
        let fangs = EvokerFangsEntity::new(
            &vanilla_entities::EVOKER_FANGS,
            next_entity_id(),
            position,
            Arc::downgrade(world),
        );
        fangs.cast(angle, delay_ticks, entity);
        if let Err(error) = world.try_add_entity(Arc::new(fangs)) {
            log::debug!("failed to add evoker fangs: {error}");
            return;
        }
        world.game_event_at(
            &vanilla_game_events::ENTITY_PLACE,
            position,
            &GameEventContext::new(Some(self), None),
        );
    }

    /// Vanilla `EvokerAttackSpellGoal.performSpellCasting`.
    pub(crate) fn cast_fangs(&self, entity: &SharedEntity) {
        let (Some(world), Some(target)) = (self.level(), self.target()) else {
            return;
        };
        let position = self.position();
        let target_position = target.position();
        let y_range = (
            target_position.y.min(position.y),
            target_position.y.max(position.y) + 1.0,
        );
        let toward =
            ((target_position.z - position.z).atan2(target_position.x - position.x)) as f32;
        if position.distance_squared(target_position) < CLOSE_FANGS_DISTANCE_SQR {
            for i in 0..INNER_RING_COUNT {
                let angle = toward + i as f32 * INNER_RING_STEP;
                self.create_spell_entity(
                    &world,
                    entity,
                    position.x + f64::from(angle.cos()) * INNER_RING_RADIUS,
                    position.z + f64::from(angle.sin()) * INNER_RING_RADIUS,
                    y_range,
                    angle,
                    0,
                );
            }
            for i in 0..OUTER_RING_COUNT {
                let angle = toward + i as f32 * TAU / OUTER_RING_COUNT as f32 + OUTER_RING_OFFSET;
                self.create_spell_entity(
                    &world,
                    entity,
                    position.x + f64::from(angle.cos()) * OUTER_RING_RADIUS,
                    position.z + f64::from(angle.sin()) * OUTER_RING_RADIUS,
                    y_range,
                    angle,
                    OUTER_RING_DELAY,
                );
            }
        } else {
            for i in 0..LINE_COUNT {
                let reach = LINE_SPACING * f64::from(i + 1);
                self.create_spell_entity(
                    &world,
                    entity,
                    position.x + f64::from(toward.cos()) * reach,
                    position.z + f64::from(toward.sin()) * reach,
                    y_range,
                    toward,
                    i,
                );
            }
        }
    }

    /// Vanilla `EvokerSummonSpellGoal.performSpellCasting`: three vexes around it.
    // TODO(teams): vanilla also puts the vexes on the evoker's team.
    pub(crate) fn summon_vexes(&self, entity: &SharedEntity) {
        let Some(world) = self.level() else {
            return;
        };
        for _ in 0..VEXES_PER_CAST {
            let pos = self.block_position().offset(
                -VEX_OFFSET + rand::random_range(0..VEX_SPREAD),
                1,
                -VEX_OFFSET + rand::random_range(0..VEX_SPREAD),
            );
            let Some(vex_entity) = ENTITIES.create(
                &vanilla_entities::VEX,
                pos.get_bottom_center(),
                Arc::downgrade(&world),
            ) else {
                continue;
            };
            let Some(vex) = vex_entity.downcast_ref::<VexEntity>() else {
                continue;
            };
            vex.snap_to(pos.get_bottom_center(), 0.0, 0.0);
            let _ = vex.finalize_spawn(
                &world,
                world.get_current_difficulty_at(pos),
                EntitySpawnReason::MobSummoned,
                None,
            );
            vex.set_owner(entity);
            vex.set_bound_origin(Some(pos));
            vex.set_limited_life(
                TICKS_PER_SECOND
                    * (VEX_MIN_LIFE_SECONDS + rand::random_range(0..VEX_LIFE_SPREAD_SECONDS)),
            );
            if world
                .try_add_fresh_entity_with_passengers(Arc::clone(&vex_entity))
                .is_ok()
            {
                world.game_event(
                    &vanilla_game_events::ENTITY_PLACE,
                    pos,
                    &GameEventContext::new(Some(self), None),
                );
            }
        }
    }

    /// Vanilla `setWololoTarget`.
    pub(crate) fn set_wololo_target(&self, target: Option<SharedEntity>) {
        *self.wololo_target.lock() = target;
    }

    /// Vanilla `EvokerWololoSpellGoal.performSpellCasting`: the chosen sheep turns red.
    pub(crate) fn perform_wololo(&self) {
        let target = self.wololo_target.lock().clone();
        if let Some(target) = target
            && target
                .as_living_entity()
                .is_some_and(LivingEntity::is_alive)
            && let Some(sheep) = target.downcast_ref::<SheepEntity>()
        {
            sheep.set_color(DyeColor::Red);
        }
    }

    /// Vanilla `getNearbyEntities(Vex.class, vexCountTargeting, evoker, box.inflate(16))`.
    fn nearby_vex_count(&self, world: &World) -> usize {
        let targeting = TargetingConditions::for_non_combat()
            .range(VEX_COUNT_RANGE)
            .ignore_line_of_sight()
            .ignore_invisibility_testing();
        world
            .get_entities_in_aabb_matching(
                &self.bounding_box().inflate(VEX_COUNT_RANGE),
                |entity| {
                    entity.downcast_type_key() == VexEntity::TYPE_KEY
                        && entity
                            .as_living_entity()
                            .is_some_and(|vex| targeting.test(world, Some(self), vex))
                },
            )
            .len()
    }
}

/// Vanilla `EvokerAttackSpellGoal`.
struct FangsSpell;

impl SpellKind for FangsSpell {
    fn spell(&self) -> IllagerSpell {
        IllagerSpell::Fangs
    }

    fn casting_time(&self) -> i32 {
        FANGS_CASTING_TIME
    }

    fn casting_interval(&self) -> i32 {
        FANGS_CASTING_INTERVAL
    }

    fn prepare_sound(&self) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_EVOKER_PREPARE_ATTACK)
    }

    fn perform(&mut self, mob: &dyn PathfinderMob, entity: &SharedEntity) {
        if let Some(evoker) = evoker_of(mob) {
            evoker.cast_fangs(entity);
        }
    }
}

/// Vanilla `EvokerSummonSpellGoal`.
struct SummonSpell;

impl SpellKind for SummonSpell {
    fn spell(&self) -> IllagerSpell {
        IllagerSpell::SummonVex
    }

    fn casting_time(&self) -> i32 {
        SUMMON_CASTING_TIME
    }

    fn casting_interval(&self) -> i32 {
        SUMMON_CASTING_INTERVAL
    }

    fn prepare_sound(&self) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_EVOKER_PREPARE_SUMMON)
    }

    fn can_use(
        &mut self,
        mob: &dyn PathfinderMob,
        caster: &dyn SpellcasterIllager,
        timing: &SpellTiming,
    ) -> bool {
        if !default_spell_can_use(mob, caster, timing) {
            return false;
        }
        let (Some(evoker), Some(world)) = (evoker_of(mob), mob.level()) else {
            return false;
        };
        let vexes = evoker.nearby_vex_count(&world);
        usize::try_from(rand::random_range(0..VEX_ROLL) + 1).is_ok_and(|roll| roll > vexes)
    }

    fn perform(&mut self, mob: &dyn PathfinderMob, entity: &SharedEntity) {
        if let Some(evoker) = evoker_of(mob) {
            evoker.summon_vexes(entity);
        }
    }
}

/// Vanilla `EvokerWololoSpellGoal`: with no foe about, a blue sheep nearby turns red.
struct WololoSpell;

impl SpellKind for WololoSpell {
    fn spell(&self) -> IllagerSpell {
        IllagerSpell::Wololo
    }

    fn cast_warmup_time(&self) -> i32 {
        WOLOLO_WARMUP_TIME
    }

    fn casting_time(&self) -> i32 {
        WOLOLO_CASTING_TIME
    }

    fn casting_interval(&self) -> i32 {
        WOLOLO_CASTING_INTERVAL
    }

    fn prepare_sound(&self) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_EVOKER_PREPARE_WOLOLO)
    }

    fn can_use(
        &mut self,
        mob: &dyn PathfinderMob,
        caster: &dyn SpellcasterIllager,
        timing: &SpellTiming,
    ) -> bool {
        let (Some(evoker), Some(world)) = (evoker_of(mob), mob.level()) else {
            return false;
        };
        if mob.target().is_some()
            || caster.is_casting_spell()
            || mob.tick_count() < timing.next_attack_tick_count
            || !world.get_game_rule(&MOB_GRIEFING)
        {
            return false;
        }
        let targeting = TargetingConditions::for_non_combat().range(WOLOLO_RANGE);
        let sheep = world.get_entities_in_aabb_matching(
            &mob.bounding_box()
                .inflate_xyz(WOLOLO_RANGE, WOLOLO_HEIGHT, WOLOLO_RANGE),
            |entity| {
                entity
                    .downcast_ref::<SheepEntity>()
                    .is_some_and(|sheep| sheep.color() == DyeColor::Blue)
                    && entity
                        .as_living_entity()
                        .is_some_and(|sheep| targeting.test(&world, Some(mob), sheep))
            },
        );
        if sheep.is_empty() {
            return false;
        }
        let chosen = Arc::clone(&sheep[rand::random_range(0..sheep.len())]);
        evoker.set_wololo_target(Some(chosen));
        true
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob, timing: &SpellTiming) -> bool {
        evoker_of(mob).is_some_and(|evoker| evoker.wololo_target.lock().is_some())
            && timing.attack_warmup_delay > 0
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        if let Some(evoker) = evoker_of(mob) {
            evoker.set_wololo_target(None);
        }
    }

    fn perform(&mut self, mob: &dyn PathfinderMob, _entity: &SharedEntity) {
        if let Some(evoker) = evoker_of(mob) {
            evoker.perform_wololo();
        }
    }
}

impl SpellcasterIllager for EvokerEntity {
    fn spellcaster_state(&self) -> &SyncMutex<SpellcasterState> {
        &self.spellcaster
    }

    fn set_synced_spell(&self, spell: i8) {
        self.entity_data
            .lock()
            .spellcaster_illager_mut()
            .spell_casting
            .set(spell);
    }

    fn casting_sound(&self) -> SoundEventRef {
        &sound_events::ENTITY_EVOKER_CAST_SPELL
    }
}

raider_entity! {
    EvokerEntity;
    sounds {
        ambient: &sound_events::ENTITY_EVOKER_AMBIENT,
        hurt: &sound_events::ENTITY_EVOKER_HURT,
        death: &sound_events::ENTITY_EVOKER_DEATH,
    }
    raider {
        fn apply_raid_buffs(&self, _world: &Arc<World>, _wave: i32, _is_captain: bool) {}

        fn celebrate_sound(&self) -> SoundEventRef {
            &sound_events::ENTITY_EVOKER_CELEBRATE
        }

        fn save_raider_extra(&self, nbt: &mut NbtCompound) {
            self.save_spellcaster(nbt);
        }

        fn load_raider_extra(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
            self.load_spellcaster(nbt);
        }
    }
    entity {
        fn considers_entity_as_ally(&self, other: &dyn Entity) -> bool {
            self.evoker_considers_ally(other)
        }
    }
    living {}
    mob {
        fn can_attack(&self, target: &dyn LivingEntity) -> bool {
            illager_can_attack(self, target)
        }

        fn custom_server_ai_step(&self, _entity: &SharedEntity) {
            self.tick_spell_casting();
        }
    }
}
