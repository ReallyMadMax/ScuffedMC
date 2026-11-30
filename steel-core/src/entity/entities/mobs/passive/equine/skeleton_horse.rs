//! Vanilla `SkeletonHorse`: the undead horse lightning traps bring.

use std::sync::{Arc, LazyLock, Weak};

use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_macros::entity_behavior;
use steel_registry::entity_type::{EntityAttachmentPoint, EntityDimensions, EntityTypeRef};
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_entity_data::SkeletonHorseEntityData;
use steel_registry::{sound_events, vanilla_attributes, vanilla_entities};
use steel_utils::locks::SyncMutex;
use steel_utils::nbt::NbtValueInput as _;
use steel_utils::random::legacy_random::LegacyRandom;
use steel_utils::types::InteractionHand;
use steel_utils::{DowncastType, DowncastTypeKey};

use super::skeleton_trap_goal::SkeletonTrapGoal;
use crate::behavior::InteractionResult;
use crate::entity::abstract_horse::{
    BABY_SCALE, JUMP_SOUND_VOLUME, PassengerAttachment, abstract_horse_entity, baby_dimensions,
    generate_jump_strength, jittered_pitch,
};
use crate::entity::ai::goal::GoalId;
use crate::entity::damage::DamageSource;
use crate::entity::{
    AbstractHorse, AbstractHorseBase, AgeableMob, AgeableMobBase, Animal, AnimalBase, ENTITIES,
    Entity, EntityBase, EntityBaseLoad, LivingEntity, LivingEntityBase, Mob, MobBase,
    RemovalReason, SharedEntity, SpawnRule,
};
use crate::inventory::equipment::EquipmentSlot;
use crate::physics::MoveResult;
use crate::player::Player;
use crate::world::World;

/// Vanilla `BABY_DIMENSIONS`: the passenger sits this far below the adult's height.
const BABY_PASSENGER_DROP: f32 = 0.25;
/// Vanilla `TRAP_MAX_LIFE`: ticks an unsprung trap lasts.
const TRAP_MAX_LIFE: i32 = 18_000;
/// Vanilla `getWaterSlowDown`: skeleton horses barely slow down in water.
const WATER_SLOW_DOWN: f32 = 0.96;
/// Vanilla `playSwimSound`: swimming on the ground plays at this volume...
const GROUNDED_SWIM_VOLUME: f32 = 0.3;
/// ...and while afloat at most this, from 25 times the movement volume.
const AFLOAT_SWIM_VOLUME_CAP: f32 = 0.1;
const AFLOAT_SWIM_VOLUME_SCALE: f32 = 25.0;
/// Vanilla `getSwimSound`: ridden steps gallop after this many, every this many.
const WATER_GALLOP_WARMUP_STEPS: i32 = 5;
const WATER_GALLOP_STEP_INTERVAL: i32 = 3;
/// Vanilla `Entity.playSwimSound`: the pitch varies by up to this much each way.
const SWIM_PITCH_SPREAD: f32 = 0.4;

static BABY_PASSENGER: PassengerAttachment = LazyLock::new(|| {
    [EntityAttachmentPoint::new(
        0.0,
        f64::from(vanilla_entities::SKELETON_HORSE.dimensions.height - BABY_PASSENGER_DROP),
        0.0,
    )]
});

/// Trap state outside the synced data.
struct TrapState {
    is_trap: bool,
    /// The registered trap goal, which outlives a spring until the next AI step.
    trap_goal: Option<GoalId>,
    trap_time: i32,
}

/// A skeleton horse.
#[entity_behavior(class = "SkeletonHorse", spawn_rule)]
pub struct SkeletonHorseEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    ageable_base: AgeableMobBase,
    animal_base: AnimalBase,
    horse_base: AbstractHorseBase,
    trap: SyncMutex<TrapState>,
    entity_data: SyncMutex<SkeletonHorseEntityData>,
}

// SAFETY: This key is owned by Steel and uniquely identifies `SkeletonHorseEntity`.
unsafe impl DowncastType for SkeletonHorseEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/skeleton_horse");
}

impl SkeletonHorseEntity {
    /// Vanilla `checkSkeletonHorseSpawnRules`: animal rules, except that spawners only
    /// need light unless their reason ignores it.
    pub(crate) const SPAWN_RULE: SpawnRule = |entity_type, level, spawn_reason, pos, random| {
        if !spawn_reason.is_spawner() {
            return <Self as Animal>::check_animal_spawn_rules(
                entity_type,
                level,
                spawn_reason,
                pos,
                random,
            );
        }
        spawn_reason.ignores_light_requirements()
            || <Self as Animal>::is_bright_enough_to_spawn(level, pos)
    };

    /// Creates a new skeleton horse.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Creates a skeleton horse from saved base data.
    #[must_use]
    pub fn from_saved(entity_type: EntityTypeRef, load: EntityBaseLoad) -> Self {
        Self::new_with_base(
            EntityBase::from_load(load, entity_type.dimensions),
            entity_type,
        )
    }

    fn new_with_base(base: EntityBase, entity_type: EntityTypeRef) -> Self {
        let horse_base = AbstractHorseBase::new();
        let living_base = horse_base.new_living_base(entity_type);
        let mob_base = MobBase::new();
        AnimalBase::initialize_pathfinding_malus(&mob_base);
        // Vanilla `SkeletonHorse.addBehaviourGoals` adds nothing.
        AbstractHorseBase::register_goals(&mob_base, true);
        let mut entity_data = SkeletonHorseEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);
        Self {
            base,
            entity_type,
            living_base,
            mob_base,
            ageable_base: AgeableMobBase::new(),
            animal_base: AnimalBase::new(),
            horse_base,
            trap: SyncMutex::new(TrapState {
                is_trap: false,
                trap_goal: None,
                trap_time: 0,
            }),
            entity_data: SyncMutex::new(entity_data),
        }
    }

    /// Whether this horse is an unsprung lightning trap.
    #[must_use]
    pub fn is_trap(&self) -> bool {
        self.trap.lock().is_trap
    }

    /// Vanilla `setTrap`: adds or removes the trap goal.
    pub fn set_trap(&self, trap: bool) {
        let mut state = self.trap.lock();
        if trap == state.is_trap {
            return;
        }
        state.is_trap = trap;
        if trap {
            if state.trap_goal.is_none() {
                state.trap_goal = Some(
                    self.mob_base
                        .goal_selector()
                        .lock()
                        .add_goal(1, SkeletonTrapGoal),
                );
            }
        } else if let Some(goal) = state.trap_goal.take() {
            drop(state);
            self.mob_base.goal_selector().lock().remove_goal(self, goal);
        }
    }

    /// Vanilla `setTrap(false)` from inside the trap goal's own tick: the goal goes inert
    /// at once, and since its selector is busy ticking it, the next AI step removes it.
    pub(crate) fn spring_trap(&self) {
        self.trap.lock().is_trap = false;
    }

    /// Removes the trap goal a spring left registered.
    fn remove_sprung_trap_goal(&self) {
        let goal = {
            let mut state = self.trap.lock();
            if state.is_trap {
                return;
            }
            state.trap_goal.take()
        };
        if let Some(goal) = goal {
            self.mob_base.goal_selector().lock().remove_goal(self, goal);
        }
    }

    fn trap_time(&self) -> i32 {
        self.trap.lock().trap_time
    }
}

impl AbstractHorse for SkeletonHorseEntity {
    fn abstract_horse_base(&self) -> &AbstractHorseBase {
        &self.horse_base
    }

    fn horse_flags(&self) -> i8 {
        *self.entity_data.lock().abstract_horse().id_flags.get()
    }

    fn set_horse_flags(&self, flags: i8) {
        self.entity_data
            .lock()
            .abstract_horse_mut()
            .id_flags
            .set(flags);
    }

    fn horse_baby_dimensions(&self) -> EntityDimensions {
        baby_dimensions(self.entity_type, &*BABY_PASSENGER, BABY_SCALE)
    }

    fn horse_hurt_sound(&self, _source: &DamageSource) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_SKELETON_HORSE_HURT)
    }

    fn horse_death_sound(&self) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_SKELETON_HORSE_DEATH)
    }

    fn horse_ambient_sound(&self) -> Option<SoundEventRef> {
        Some(if self.is_eye_in_water() {
            &sound_events::ENTITY_SKELETON_HORSE_AMBIENT_WATER
        } else {
            &sound_events::ENTITY_SKELETON_HORSE_AMBIENT
        })
    }

    fn play_jump_sound(&self) {
        let sound = if self.is_in_water() {
            &sound_events::ENTITY_SKELETON_HORSE_JUMP_WATER
        } else {
            &sound_events::ENTITY_HORSE_JUMP
        };
        self.play_sound(sound, JUMP_SOUND_VOLUME, 1.0);
    }

    /// Vanilla `SkeletonHorse.randomizeAttributes`: only the jump strength is rolled.
    fn randomize_attributes(&self, random: &mut LegacyRandom) {
        self.attributes().lock().set_base_value(
            vanilla_attributes::JUMP_STRENGTH,
            generate_jump_strength(random),
        );
    }

    /// Vanilla `SkeletonHorse.canUseSlot`: every slot.
    fn horse_can_use_slot(&self, _slot: EquipmentSlot) -> bool {
        true
    }

    /// Vanilla `SkeletonHorse.canAgeUp`: skeleton foals stay foals.
    fn horse_can_age_up(&self) -> bool {
        false
    }

    /// Vanilla `SkeletonHorse.mobInteract`: only tamed ones answer.
    fn horse_mob_interact(&self, player: &Player, hand: InteractionHand) -> InteractionResult {
        if !self.is_tamed() {
            return InteractionResult::Pass;
        }
        self.abstract_horse_mob_interact(player, hand)
    }

    fn horse_breed_offspring(
        &self,
        world: &Arc<World>,
        _partner: &dyn AgeableMob,
    ) -> Option<SharedEntity> {
        ENTITIES.create(
            &vanilla_entities::SKELETON_HORSE,
            self.position(),
            Arc::downgrade(world),
        )
    }

    /// Vanilla `SkeletonHorse.aiStep`: an unsprung trap that nothing keeps vanishes.
    fn ai_step_horse(&self, entity: &SharedEntity) -> Option<MoveResult> {
        self.remove_sprung_trap_goal();
        let result = Mob::mob_ai_step(self, entity);
        AgeableMob::tick_ageable_mob(self);
        Animal::tick_animal_love(self);
        self.ai_step_abstract_horse();
        if !self.is_persistence_required() && self.is_trap() {
            let expired = {
                let mut state = self.trap.lock();
                let expired = state.trap_time >= TRAP_MAX_LIFE;
                state.trap_time += 1;
                expired
            };
            if expired {
                self.set_removed(RemovalReason::Discarded);
            }
        }
        result
    }

    fn save_horse(&self, nbt: &mut NbtCompound) {
        self.save_abstract_horse(nbt);
        nbt.insert("SkeletonTrap", i8::from(self.is_trap()));
        nbt.insert("SkeletonTrapTime", self.trap_time());
    }

    fn load_horse(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.load_abstract_horse(nbt);
        self.set_trap(
            nbt.byte_value("SkeletonTrap")
                .is_some_and(|value| value != 0),
        );
        self.trap.lock().trap_time = nbt.int_value("SkeletonTrapTime").unwrap_or(0);
    }
}

abstract_horse_entity! {
    SkeletonHorseEntity;
    entity {
        /// Vanilla `SkeletonHorse.getSwimSound`: hooves splash on the river bed, ridden
        /// ones gallop.
        fn swim_sound(&self) -> SoundEventRef {
            if self.on_ground() {
                if !self.is_vehicle() {
                    return &sound_events::ENTITY_SKELETON_HORSE_STEP_WATER;
                }
                let counter = self.next_gallop_sound_step();
                if counter > WATER_GALLOP_WARMUP_STEPS && counter % WATER_GALLOP_STEP_INTERVAL == 0 {
                    return &sound_events::ENTITY_SKELETON_HORSE_GALLOP_WATER;
                }
                if counter <= WATER_GALLOP_WARMUP_STEPS {
                    return &sound_events::ENTITY_SKELETON_HORSE_STEP_WATER;
                }
            }
            &sound_events::ENTITY_SKELETON_HORSE_SWIM
        }

        /// Vanilla `SkeletonHorse.playSwimSound`.
        fn play_swim_sound(&self, volume: f32) {
            let volume = if self.on_ground() {
                GROUNDED_SWIM_VOLUME
            } else {
                AFLOAT_SWIM_VOLUME_CAP.min(volume * AFLOAT_SWIM_VOLUME_SCALE)
            };
            self.play_sound(self.swim_sound(), volume, jittered_pitch(SWIM_PITCH_SPREAD));
        }
    }
    living {
        fn get_water_slow_down(&self) -> f32 {
            WATER_SLOW_DOWN
        }
    }
    ageable {}
    animal {}
    mob {}
    pathfinder {}
}
