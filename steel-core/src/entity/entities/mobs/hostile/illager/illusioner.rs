//! Vanilla `Illusioner`: a bow illager that turns invisible behind mirror images and
//! blinds its target. Its images and particles are client-side.

use std::sync::{Arc, Weak};

use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_macros::entity_behavior;
use steel_registry::entity_type::EntityTypeRef;
use steel_registry::item_stack::ItemStack;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_entity_data::IllusionerEntityData;
use steel_registry::{sound_events, vanilla_entities, vanilla_items, vanilla_mob_effects};
use steel_utils::locks::SyncMutex;
use steel_utils::types::Difficulty;
use steel_utils::{Downcast as _, DowncastType, DowncastTypeKey};

use super::spellcaster::{
    CasterLookup, IllagerSpell, SpellKind, SpellTiming, SpellcasterCastingSpellGoal,
    SpellcasterIllager, SpellcasterState, UseSpellGoal, default_spell_can_use,
};
use super::{illager_can_attack, illager_considers_ally};
use crate::entity::ai::goal::{
    AvoidEntityGoal, FloatGoal, HurtByTargetGoal, LookAtPlayerGoal, NearestAttackableTargetGoal,
    RandomStrollGoal, RangedBowAttackGoal,
};
use crate::entity::raid::goals::register_raider_goals;
use crate::entity::raid::raider_entity;
use crate::entity::{
    Entity, EntityBase, EntityBaseLoad, EntitySpawnReason, LivingEntity, LivingEntityBase,
    Mob as _, MobBase, MobEffectInstance, Monster, PathfinderMob, RaiderBase, RangedAttackMob,
    SharedEntity, SpawnRule, apply_on_projectile_spawned, get_mob_arrow, get_weapon_holding_hand,
};
use crate::inventory::equipment::EquipmentSlot;
use crate::world::{DifficultyInstance, ServerLevelAccessor, World};

/// Vanilla `xpReward = 5`.
const XP_REWARD: i32 = 5;
const AVOID_CREAKING_DISTANCE: f32 = 8.0;
const AVOID_CREAKING_WALK_SPEED: f64 = 1.0;
const AVOID_CREAKING_SPRINT_SPEED: f64 = 1.2;
/// Vanilla `RangedBowAttackGoal(this, 0.5, 20, 15.0F)`.
const BOW_SPEED: f64 = 0.5;
const BOW_ATTACK_INTERVAL: i32 = 20;
const BOW_ATTACK_RADIUS: f32 = 15.0;
const STROLL_SPEED: f64 = 0.6;
const LOOK_AT_PLAYER_DISTANCE: f64 = 3.0;
const LOOK_AT_PLAYER_PROBABILITY: f32 = 1.0;
const LOOK_AT_MOB_DISTANCE: f64 = 8.0;
const LOOK_AT_MOB_PROBABILITY: f32 = 0.02;
const UNSEEN_MEMORY_TICKS: i32 = 300;
/// Vanilla `performRangedAttack`: aims a third up the target, with an arc.
const AIM_HEIGHT: f64 = 0.333_333_333_333_333_3;
const AIM_ARC: f64 = 0.2_f32 as f64;
const ARROW_POWER: f32 = 1.6;
const SHOOT_PITCH_MIN: f32 = 0.8;
const SHOOT_PITCH_SPREAD: f32 = 0.4;
/// Vanilla `IllusionerBlindnessSpellGoal`: 20 seconds of blindness, above normal only.
const BLINDNESS_CASTING_TIME: i32 = 20;
const BLINDNESS_CASTING_INTERVAL: i32 = 180;
const BLINDNESS_DURATION: i32 = 400;
/// Vanilla `IllusionerMirrorSpellGoal`: a minute of invisibility.
const MIRROR_CASTING_TIME: i32 = 20;
const MIRROR_CASTING_INTERVAL: i32 = 340;
const INVISIBILITY_DURATION: i32 = 1200;

/// Vanilla `Illusioner`.
#[entity_behavior(class = "Illusioner", spawn_rule)]
pub struct IllusionerEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    raider_base: RaiderBase,
    entity_data: SyncMutex<IllusionerEntityData>,
    spellcaster: SyncMutex<SpellcasterState>,
}

// SAFETY: The owner-scoped type key uniquely identifies IllusionerEntity.
unsafe impl DowncastType for IllusionerEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/illusioner");
}

/// The casting goal watches the illusioner's target.
fn current_target(mob: &dyn PathfinderMob) -> Option<SharedEntity> {
    mob.target()
}

fn illusioner_of(mob: &dyn PathfinderMob) -> Option<&IllusionerEntity> {
    mob.downcast_ref::<IllusionerEntity>()
}

const CASTER: CasterLookup =
    |mob| illusioner_of(mob).map(|illusioner| illusioner as &dyn SpellcasterIllager);

impl IllusionerEntity {
    pub(crate) const SPAWN_RULE: SpawnRule = <Self as Monster>::check_monster_spawn_rules;

    /// Creates a new illusioner.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Loads a saved illusioner.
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
        let mut entity_data = IllusionerEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);
        register_raider_goals(&mob_base);
        {
            let mut goals = mob_base.goal_selector().lock();
            goals.add_goal(0, FloatGoal::new(&mob_base));
            goals.add_goal(1, SpellcasterCastingSpellGoal::new(CASTER, current_target));
            goals.add_goal(
                3,
                AvoidEntityGoal::with_selector(
                    AVOID_CREAKING_DISTANCE,
                    AVOID_CREAKING_WALK_SPEED,
                    AVOID_CREAKING_SPRINT_SPEED,
                    |target, _| target.entity_type() == &vanilla_entities::CREAKING,
                ),
            );
            goals.add_goal(4, UseSpellGoal::new(MirrorSpell, CASTER));
            goals.add_goal(
                5,
                UseSpellGoal::new(BlindnessSpell { last_target_id: 0 }, CASTER),
            );
            goals.add_goal(
                6,
                RangedBowAttackGoal::new(BOW_SPEED, BOW_ATTACK_INTERVAL, BOW_ATTACK_RADIUS),
            );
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
                })
                .with_unseen_memory_ticks(UNSEEN_MEMORY_TICKS),
            );
        }
        let illusioner = Self {
            base,
            entity_type,
            living_base,
            mob_base,
            raider_base: RaiderBase::new(),
            entity_data: SyncMutex::new(entity_data),
            spellcaster: SyncMutex::new(SpellcasterState::new()),
        };
        illusioner.set_xp_reward(XP_REWARD);
        illusioner
    }
}

/// Vanilla `IllusionerMirrorSpellGoal`: it turns invisible.
struct MirrorSpell;

impl SpellKind for MirrorSpell {
    fn spell(&self) -> IllagerSpell {
        IllagerSpell::Disappear
    }

    fn casting_time(&self) -> i32 {
        MIRROR_CASTING_TIME
    }

    fn casting_interval(&self) -> i32 {
        MIRROR_CASTING_INTERVAL
    }

    fn prepare_sound(&self) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_ILLUSIONER_PREPARE_MIRROR)
    }

    fn can_use(
        &mut self,
        mob: &dyn PathfinderMob,
        caster: &dyn SpellcasterIllager,
        timing: &SpellTiming,
    ) -> bool {
        default_spell_can_use(mob, caster, timing)
            && mob.mob_effect(vanilla_mob_effects::INVISIBILITY).is_none()
    }

    fn perform(&mut self, mob: &dyn PathfinderMob, _entity: &SharedEntity) {
        let _ = mob.add_mob_effect(MobEffectInstance::with_duration(
            vanilla_mob_effects::INVISIBILITY,
            INVISIBILITY_DURATION,
            0,
        ));
    }
}

/// Vanilla `IllusionerBlindnessSpellGoal`: above normal difficulty, each new target is
/// blinded once.
struct BlindnessSpell {
    last_target_id: i32,
}

impl SpellKind for BlindnessSpell {
    fn spell(&self) -> IllagerSpell {
        IllagerSpell::Blindness
    }

    fn casting_time(&self) -> i32 {
        BLINDNESS_CASTING_TIME
    }

    fn casting_interval(&self) -> i32 {
        BLINDNESS_CASTING_INTERVAL
    }

    fn prepare_sound(&self) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_ILLUSIONER_PREPARE_BLINDNESS)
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
        let (Some(target), Some(world)) = (mob.target(), mob.level()) else {
            return false;
        };
        if target.id() == self.last_target_id {
            return false;
        }
        world
            .get_current_difficulty_at(mob.block_position())
            .is_harder_than(Difficulty::Normal as i32 as f32)
    }

    fn on_start(&mut self, mob: &dyn PathfinderMob) {
        if let Some(target) = mob.target() {
            self.last_target_id = target.id();
        }
    }

    fn perform(&mut self, mob: &dyn PathfinderMob, _entity: &SharedEntity) {
        let Some(target) = mob.target() else {
            return;
        };
        if let Some(living) = target.as_living_entity() {
            let _ = living.add_mob_effect_with_source(
                MobEffectInstance::with_duration(
                    vanilla_mob_effects::BLINDNESS,
                    BLINDNESS_DURATION,
                    0,
                ),
                Some(mob),
            );
        }
    }
}

impl SpellcasterIllager for IllusionerEntity {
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
        &sound_events::ENTITY_ILLUSIONER_CAST_SPELL
    }
}

impl RangedAttackMob for IllusionerEntity {
    /// Vanilla `Illusioner.performRangedAttack`: an arrow from its bow.
    fn perform_ranged_attack(&self, entity: &SharedEntity, target: &SharedEntity, power: f32) {
        let Some(world) = self.level() else {
            return;
        };
        let hand = get_weapon_holding_hand(self, &vanilla_items::BOW);
        let bow = self.equipment_in_slot(hand.into());
        let projectile = self.get_projectile(&bow);
        let arrow = get_mob_arrow(&world, entity, &projectile, power, Some(&bow));
        let position = self.position();
        let target_position = target.position();
        let target_height = f64::from(target.base().dimensions().height);
        let xd = target_position.x - position.x;
        let yd = target_position.y + target_height * AIM_HEIGHT - arrow.position().y;
        let zd = target_position.z - position.z;
        let distance = (xd * xd + zd * zd).sqrt();
        if let Some(projectile_entity) = arrow.as_projectile() {
            projectile_entity.shoot(
                DVec3::new(xd, yd + distance * AIM_ARC, zd),
                ARROW_POWER,
                self.ranged_attack_uncertainty(&world),
            );
        }
        match world.try_add_entity(Arc::clone(&arrow)) {
            Ok(()) => apply_on_projectile_spawned(&world, &arrow, &projectile, Some(entity)),
            Err(error) => log::debug!("failed to add an illusioner's arrow: {error}"),
        }
        let pitch = 1.0 / (rand::random::<f32>() * SHOOT_PITCH_SPREAD + SHOOT_PITCH_MIN);
        self.play_sound(&sound_events::ENTITY_SKELETON_SHOOT, 1.0, pitch);
    }
}

raider_entity! {
    IllusionerEntity;
    sounds {
        ambient: &sound_events::ENTITY_ILLUSIONER_AMBIENT,
        hurt: &sound_events::ENTITY_ILLUSIONER_HURT,
        death: &sound_events::ENTITY_ILLUSIONER_DEATH,
    }
    raider {
        fn apply_raid_buffs(&self, _world: &Arc<World>, _wave: i32, _is_captain: bool) {}

        /// Vanilla `getCelebrateSound`: its ambient sound.
        fn celebrate_sound(&self) -> SoundEventRef {
            &sound_events::ENTITY_ILLUSIONER_AMBIENT
        }

        /// Vanilla `Illusioner.finalizeSpawn`: a bow.
        fn raider_finalize_spawn_extra(
            &self,
            _level: &dyn ServerLevelAccessor,
            _difficulty: DifficultyInstance,
            _spawn_reason: EntitySpawnReason,
        ) {
            self.living_base
                .equipment()
                .lock()
                .set(EquipmentSlot::MainHand, ItemStack::new(&vanilla_items::BOW));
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
            illager_considers_ally(other)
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
