//! Vanilla `Llama`: chested mounts whose chest grows with their strength, which wear
//! carpets, walk in caravans and spit at what hurts them.

use std::sync::{Arc, LazyLock, Weak};

use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_macros::entity_behavior;
use steel_registry::data_components::vanilla_components::LLAMA_VARIANT;
use steel_registry::entity_type::{EntityAttachmentPoint, EntityDimensions, EntityTypeRef};
use steel_registry::item_stack::ItemStack;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_entity_data::LlamaEntityData;
use steel_registry::vanilla_item_tags::ItemTag;
use steel_registry::{
    LlamaVariant, REGISTRY, TaggedRegistryExt, sound_events, vanilla_attributes, vanilla_entities,
};
use steel_utils::locks::SyncMutex;
use steel_utils::nbt::NbtValueInput as _;
use steel_utils::random::Random;
use steel_utils::random::legacy_random::LegacyRandom;
use steel_utils::types::InteractionHand;
use steel_utils::{BlockPos, BlockStateId, Downcast as _, DowncastType, DowncastTypeKey};

use crate::behavior::InteractionResult;
use crate::entity::abstract_horse::{
    HorseFood, PassengerAttachment, abstract_horse_entity, baby_dimensions, jittered_pitch,
    runtime_random,
};
use crate::entity::ai::goal::{
    BreedGoal, FloatGoal, FollowParentGoal, Goal, GoalControls, HurtByTargetGoal,
    LlamaFollowCaravanGoal, LookAtPlayerGoal, NearestAttackableTargetGoal, PanicGoal,
    RandomLookAroundGoal, RangedAttackGoal, RunAroundLikeCrazyGoal, TemptGoal,
    WaterAvoidingRandomStrollGoal,
};
use crate::entity::damage::DamageSource;
use crate::entity::entities::{LlamaSpitEntity, WolfEntity};
use crate::entity::{
    AbstractChestedHorse, AbstractHorseBase, AgeableMob, AgeableMobBase, AgeableMobGroupData,
    Animal, AnimalBase, ENTITIES, Entity, EntityBase, EntityBaseLoad, EntitySpawnReason,
    LivingEntity, LivingEntityBase, MobBase, PathfinderMob, Projectile, RangedAttackMob,
    SharedEntity, SpawnGroupData, SpawnRule, TamableAnimal as _, WeakEntity,
};
use crate::inventory::equipment::EquipmentSlot;
use crate::player::Player;
use crate::world::{DifficultyInstance, ServerLevelAccessor, World};

/// Vanilla `MAX_STRENGTH`.
const MAX_STRENGTH: i32 = 5;
/// Vanilla `setStrength`: the weakest a llama is.
const MIN_STRENGTH: i32 = 1;
/// Vanilla `setRandomStrength`: one llama in this many may roll up to full strength...
const STRONG_LLAMA_CHANCE: f32 = 0.04;
/// ...where the others roll up to this.
const COMMON_MAX_STRENGTH: i32 = 3;
/// Vanilla `getBreedOffspring`: a cria is one stronger than rolled with this chance.
const STRONGER_CRIA_CHANCE: f32 = 0.03;
/// Vanilla `getMaxTemper`.
pub(super) const MAX_TEMPER: i32 = 30;
/// Vanilla `BABY_DIMENSIONS`: crias are half size...
pub(super) const BABY_SCALE: f32 = 0.5;
/// ...their passenger sits this far below the adult's height...
const BABY_PASSENGER_DROP: f32 = 0.25;
/// ...and this far back.
const BABY_PASSENGER_BACK: f32 = -0.3;
/// Vanilla `causeFallDamage`: shorter falls never hurt a llama.
const MIN_HURTING_FALL: f64 = 6.0;
/// Vanilla `followLeashSpeed`.
pub(super) const FOLLOW_LEASH_SPEED: f64 = 2.0;
/// Vanilla `playStepSound`: the step sound's volume.
pub(super) const STEP_VOLUME: f32 = 0.15;
/// Vanilla eating and chest sounds: the pitch varies by up to this much each way.
const PITCH_SPREAD: f32 = 0.2;
/// Vanilla `Llama` constructor: `getNavigation().setRequiredPathLength(40.0F)`.
const REQUIRED_PATH_LENGTH: f32 = 40.0;
/// Vanilla `rangedAttackUncertainty`.
pub(super) const SPIT_UNCERTAINTY: f32 = 10.0;
/// Vanilla `spit`: the spit flies at this power...
const SPIT_POWER: f32 = 1.5;
/// ...aimed at a third of the target's height...
const SPIT_AIM_HEIGHT: f64 = 1.0 / 3.0;
/// ...plus this much arc per block of horizontal distance.
const SPIT_ARC: f32 = 0.2;

pub(super) static BABY_PASSENGER: PassengerAttachment = LazyLock::new(|| {
    [EntityAttachmentPoint::new(
        0.0,
        f64::from(vanilla_entities::LLAMA.dimensions.height - BABY_PASSENGER_DROP),
        f64::from(BABY_PASSENGER_BACK),
    )]
});

/// Vanilla `Llama.LlamaGroupData`: a spawn group shares one coat.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LlamaGroupData {
    ageable: AgeableMobGroupData,
    variant: LlamaVariant,
}

impl LlamaGroupData {
    const fn new(variant: LlamaVariant) -> Self {
        Self {
            ageable: AgeableMobGroupData::with_should_spawn_baby(true),
            variant,
        }
    }

    /// The group's shared coat.
    #[must_use]
    pub const fn variant(&self) -> LlamaVariant {
        self.variant
    }

    /// The group's ageable part.
    pub(crate) const fn ageable_mut(&mut self) -> &mut AgeableMobGroupData {
        &mut self.ageable
    }
}

/// Caravan links: the llama followed and the one following.
#[derive(Default)]
struct Caravan {
    head: Option<WeakEntity>,
    tail: Option<WeakEntity>,
}

/// Runtime state every [`Llama`] owns.
#[derive(Default)]
pub struct LlamaBase {
    caravan: SyncMutex<Caravan>,
    did_spit: SyncMutex<bool>,
}

/// Vanilla `Llama`, which trader llamas extend.
pub trait Llama: AbstractChestedHorse + RangedAttackMob {
    /// Returns the shared llama state.
    fn llama_base(&self) -> &LlamaBase;

    /// Reads the synced `DATA_STRENGTH_ID`.
    fn strength(&self) -> i32;

    /// Writes the synced `DATA_STRENGTH_ID` unchecked.
    fn set_synced_strength(&self, strength: i32);

    /// Reads the synced `DATA_VARIANT_ID` as a coat.
    fn variant(&self) -> LlamaVariant;

    /// Writes the synced `DATA_VARIANT_ID`.
    fn set_variant(&self, variant: LlamaVariant);

    /// Vanilla `isTraderLlama`.
    fn is_trader_llama(&self) -> bool {
        false
    }

    /// Vanilla `setStrength`: kept within one and five.
    fn set_strength(&self, strength: i32) {
        self.set_synced_strength(strength.clamp(MIN_STRENGTH, MAX_STRENGTH));
    }

    /// Vanilla `setRandomStrength`.
    fn set_random_strength(&self, random: &mut impl Random)
    where
        Self: Sized,
    {
        let max_strength = if random.next_f32() < STRONG_LLAMA_CHANCE {
            MAX_STRENGTH
        } else {
            COMMON_MAX_STRENGTH
        };
        self.set_strength(MIN_STRENGTH + random.next_i32_bounded(max_strength));
    }

    /// Vanilla `makeNewLlama`.
    fn make_new_llama(&self, world: &Arc<World>) -> Option<SharedEntity> {
        ENTITIES.create(
            &vanilla_entities::LLAMA,
            self.position(),
            Arc::downgrade(world),
        )
    }

    /// Vanilla `Llama.getBreedOffspring` with an explicit random source.
    fn breed_offspring_with(
        &self,
        world: &Arc<World>,
        partner: &dyn AgeableMob,
        random: &mut impl Random,
    ) -> Option<SharedEntity>
    where
        Self: Sized,
    {
        let baby = self.make_new_llama(world)?;
        let baby_llama = baby.as_llama()?;
        self.set_offspring_attributes(partner, baby.as_living_entity()?, random);
        let partner_llama = partner.as_llama()?;
        let mut strength =
            random.next_i32_bounded(self.strength().max(partner_llama.strength())) + 1;
        if random.next_f32() < STRONGER_CRIA_CHANCE {
            strength += 1;
        }
        baby_llama.set_strength(strength);
        baby_llama.set_variant(if random.next_bool() {
            self.variant()
        } else {
            partner_llama.variant()
        });
        Some(baby)
    }

    /// Vanilla `getCaravanHead`.
    fn caravan_head(&self) -> Option<SharedEntity> {
        self.llama_base()
            .caravan
            .lock()
            .head
            .as_ref()
            .and_then(Weak::upgrade)
    }

    /// Vanilla `inCaravan`.
    fn in_caravan(&self) -> bool {
        self.llama_base().caravan.lock().head.is_some()
    }

    /// Vanilla `hasCaravanTail`.
    fn has_caravan_tail(&self) -> bool {
        self.llama_base().caravan.lock().tail.is_some()
    }

    /// Vanilla `joinCaravan`: follows `head`, which `this` (this llama) now trails.
    fn join_caravan(&self, this: &SharedEntity, head: &SharedEntity) {
        self.llama_base().caravan.lock().head = Some(Arc::downgrade(head));
        if let Some(head_llama) = head.as_llama() {
            head_llama.llama_base().caravan.lock().tail = Some(Arc::downgrade(this));
        }
    }

    /// Vanilla `leaveCaravan`.
    fn leave_caravan(&self) {
        let head = self.llama_base().caravan.lock().head.take();
        if let Some(head) = head.as_ref().and_then(Weak::upgrade)
            && let Some(head_llama) = head.as_llama()
        {
            head_llama.llama_base().caravan.lock().tail = None;
        }
    }

    /// Whether the last ranged attack spat (vanilla `didSpit`).
    fn did_spit(&self) -> bool {
        *self.llama_base().did_spit.lock()
    }

    /// Vanilla `setDidSpit`.
    fn set_did_spit(&self, did_spit: bool) {
        *self.llama_base().did_spit.lock() = did_spit;
    }

    /// Vanilla `spit`: launches a spit at `target`.
    fn spit(&self, this: &SharedEntity, target: &SharedEntity) {
        let Some(world) = self.level() else {
            return;
        };
        let Some(llama) = this.as_living_entity() else {
            return;
        };
        let spit = LlamaSpitEntity::from_llama(&world, llama, this);
        let position = self.position();
        let target_position = target.position();
        let xd = target_position.x - position.x;
        let yd = target_position.y + f64::from(target.base().dimensions().height) * SPIT_AIM_HEIGHT
            - spit.position().y;
        let zd = target_position.z - position.z;
        let yo = (xd * xd + zd * zd).sqrt() * f64::from(SPIT_ARC);
        spit.shoot(
            DVec3::new(xd, yd + yo, zd),
            SPIT_POWER,
            self.ranged_attack_uncertainty(&world),
        );
        if let Err(error) = world.try_add_entity(Arc::new(spit)) {
            log::debug!("failed to add a llama's spit: {error}");
        }
        if !self.is_silent() {
            world.play_sound_at(
                &sound_events::ENTITY_LLAMA_SPIT,
                self.sound_source(),
                position,
                1.0,
                jittered_pitch(PITCH_SPREAD),
                None,
            );
        }
        self.set_did_spit(true);
    }

    /// Vanilla `Llama.handleEating`: wheat and hay heal, grow and temper; hay also
    /// breeds tamed adults.
    fn handle_llama_eating(&self, player: &Player, item_stack: &ItemStack) -> bool {
        let food = HorseFood::of_llama(item_stack);
        let mut item_used = false;
        if food.breeds && self.is_tamed() && self.get_age() == 0 && self.can_fall_in_love() {
            item_used = true;
            self.set_in_love(Some(player));
        }
        if self.get_health() < self.get_max_health() && food.heal > 0.0 {
            self.heal(food.heal);
            item_used = true;
        }
        if AgeableMob::is_baby(self) && food.age_up > 0 && !self.is_age_locked() {
            // VANILLA CLIENT-LOCAL: the happy villager particle.
            self.age_up(food.age_up, false);
            item_used = true;
        }
        if food.temper > 0 && (item_used || !self.is_tamed()) && self.temper() < self.max_temper() {
            self.modify_temper(food.temper);
            item_used = true;
        }
        if item_used {
            self.play_eating_sound_jittered();
        }
        item_used
    }

    /// Vanilla `Llama.causeFallDamage`: falls under six blocks do not hurt.
    fn cause_llama_fall_damage(
        &self,
        fall_distance: f64,
        damage_modifier: f32,
        source: &DamageSource,
    ) -> bool {
        let damage = self.calculate_fall_damage(fall_distance, damage_modifier);
        if damage <= 0 {
            return false;
        }
        if fall_distance >= MIN_HURTING_FALL {
            if let Some(world) = self.level() {
                self.hurt(&world, source, damage as f32);
            }
            self.propagate_fall_to_passengers(fall_distance, damage_modifier, source);
        }
        self.play_block_fall_sound();
        true
    }

    /// Vanilla `Llama.readAdditionalSaveData`: the strength loads first, so the chest
    /// inventory is rebuilt at its size.
    fn load_llama(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.set_strength(nbt.int_value("Strength").unwrap_or(0));
        self.load_chested_horse(nbt);
        self.set_variant(LlamaVariant::by_id(nbt.int_value("Variant").unwrap_or(0)));
    }

    /// Vanilla `Llama.addAdditionalSaveData`.
    fn save_llama(&self, nbt: &mut NbtCompound) {
        self.save_chested_horse(nbt);
        nbt.insert("Variant", self.variant().id());
        nbt.insert("Strength", self.strength());
    }

    /// Vanilla `Llama.finalizeSpawn`: a random strength, and the group's shared coat.
    fn finalize_llama_spawn(
        &self,
        level: &dyn ServerLevelAccessor,
        difficulty: DifficultyInstance,
        spawn_reason: EntitySpawnReason,
        group_data: Option<SpawnGroupData>,
    ) -> Option<SpawnGroupData>
    where
        Self: Sized,
    {
        let mut random = runtime_random();
        self.set_random_strength(&mut random);
        let group_data = match group_data {
            Some(SpawnGroupData::Llama(group)) => group,
            _ => LlamaGroupData::new(
                LlamaVariant::VALUES
                    [random.next_i32_bounded(LlamaVariant::VALUES.len() as i32) as usize],
            ),
        };
        self.set_variant(group_data.variant());
        self.finalize_spawn_abstract_horse(
            level,
            difficulty,
            spawn_reason,
            Some(SpawnGroupData::Llama(group_data)),
        )
    }
}

/// Vanilla `Llama.registerGoals`, the target goals included.
pub(crate) fn register_llama_goals(mob_base: &MobBase) {
    {
        let mut goal_selector = mob_base.goal_selector().lock();
        goal_selector.add_goal(0, FloatGoal::new(mob_base));
        goal_selector.add_goal(1, RunAroundLikeCrazyGoal::new(1.2));
        goal_selector.add_goal(2, LlamaFollowCaravanGoal::new(2.1));
        goal_selector.add_goal(3, RangedAttackGoal::new(1.25, 40, 20.0));
        goal_selector.add_goal(3, PanicGoal::new(1.2));
        goal_selector.add_goal(4, BreedGoal::new(1.0));
        goal_selector.add_goal(
            5,
            TemptGoal::new(
                1.25,
                |item_stack| {
                    REGISTRY
                        .items
                        .is_in_tag(item_stack.item(), &ItemTag::LLAMA_TEMPT_ITEMS)
                },
                false,
            ),
        );
        goal_selector.add_goal(6, FollowParentGoal::new(1.0));
        goal_selector.add_goal(7, WaterAvoidingRandomStrollGoal::new(0.7));
        goal_selector.add_goal(8, LookAtPlayerGoal::new(6.0));
        goal_selector.add_goal(9, RandomLookAroundGoal::new());
    }
    let mut target_selector = mob_base.target_selector().lock();
    target_selector.add_goal(1, LlamaHurtByTargetGoal::new());
    target_selector.add_goal(2, llama_attack_wolf_goal());
}

/// Vanilla `LlamaAttackWolfGoal`: how rarely, on average, it looks for a wolf.
const ATTACK_WOLF_RANDOM_INTERVAL: i32 = 16;
/// Vanilla `LlamaAttackWolfGoal.getFollowDistance`: the share of the follow range it
/// hunts and keeps wolves within.
const ATTACK_WOLF_FOLLOW_DISTANCE_SCALE: f64 = 0.25;

/// Vanilla `Llama.LlamaAttackWolfGoal`: `NearestAttackableTargetGoal(Wolf, 16, false,
/// true)` for untamed wolves, within a quarter of the follow range.
fn llama_attack_wolf_goal() -> NearestAttackableTargetGoal {
    NearestAttackableTargetGoal::new_with_interval(
        ATTACK_WOLF_RANDOM_INTERVAL,
        false,
        true,
        |target, _| {
            target
                .downcast_ref::<WolfEntity>()
                .is_some_and(|wolf| !wolf.is_tame())
        },
    )
    .with_follow_distance_scale(ATTACK_WOLF_FOLLOW_DISTANCE_SCALE)
}

/// Vanilla `Llama.LlamaHurtByTargetGoal`: drops the grudge once it spat.
pub(crate) struct LlamaHurtByTargetGoal {
    hurt_by: HurtByTargetGoal,
}

impl LlamaHurtByTargetGoal {
    const fn new() -> Self {
        Self {
            hurt_by: HurtByTargetGoal::new(),
        }
    }
}

impl Goal for LlamaHurtByTargetGoal {
    fn controls(&self) -> GoalControls {
        self.hurt_by.controls()
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.hurt_by.can_use(mob)
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        if let Some(llama) = mob.as_llama()
            && llama.did_spit()
        {
            llama.set_did_spit(false);
            return false;
        }
        self.hurt_by.can_continue_to_use(mob)
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        self.hurt_by.start(mob);
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        self.hurt_by.stop(mob);
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, entity: &SharedEntity) {
        self.hurt_by.tick(mob, entity);
    }

    fn requires_update_every_tick(&self) -> bool {
        self.hurt_by.requires_update_every_tick()
    }
}

/// Implements `AbstractHorse`, `AbstractChestedHorse` and `RangedAttackMob` for a
/// [`Llama`] struct, routing them through its `Llama` methods; extra `AbstractHorse`
/// overrides go in the braces.
macro_rules! llama_horse {
    ($ty:ty { $($horse:tt)* }) => {
        impl $crate::entity::AbstractChestedHorse for $ty {
            fn has_chest(&self) -> bool {
                *self.entity_data.lock().abstract_chested_horse().id_chest.get()
            }

            fn set_chest(&self, chest: bool) {
                self.entity_data
                    .lock()
                    .abstract_chested_horse_mut()
                    .id_chest
                    .set(chest);
            }

            fn chest_equip_sound(&self) -> steel_registry::sound_event::SoundEventRef {
                &steel_registry::sound_events::ENTITY_LLAMA_CHEST
            }

            /// Vanilla `Llama.getInventoryColumns`: as many as its strength.
            fn chested_inventory_columns(&self) -> usize {
                if self.has_chest() {
                    usize::try_from($crate::entity::entities::Llama::strength(self)).unwrap_or(0)
                } else {
                    0
                }
            }
        }

        impl $crate::entity::RangedAttackMob for $ty {
            fn perform_ranged_attack(
                &self,
                entity: &$crate::entity::SharedEntity,
                target: &$crate::entity::SharedEntity,
                _power: f32,
            ) {
                $crate::entity::entities::Llama::spit(self, entity, target);
            }

            fn ranged_attack_uncertainty(&self, _world: &$crate::world::World) -> f32 {
                SPIT_UNCERTAINTY
            }
        }

        impl $crate::entity::AbstractHorse for $ty {
            fn abstract_horse_base(&self) -> &$crate::entity::AbstractHorseBase {
                &self.horse_base
            }

            fn horse_flags(&self) -> i8 {
                *self.entity_data.lock().abstract_horse().id_flags.get()
            }

            fn set_horse_flags(&self, flags: i8) {
                self.entity_data.lock().abstract_horse_mut().id_flags.set(flags);
            }

            fn horse_baby_dimensions(&self) -> EntityDimensions {
                baby_dimensions(self.entity_type, &*BABY_PASSENGER, BABY_SCALE)
            }

            fn can_gallop(&self) -> bool {
                false
            }

            /// Vanilla `Llama.canPerformRearing`: llamas never rear.
            fn can_perform_rearing(&self) -> bool {
                false
            }

            /// Vanilla `Llama.canEatGrass`.
            fn can_eat_grass(&self) -> bool {
                false
            }

            fn max_temper(&self) -> i32 {
                MAX_TEMPER
            }

            fn inventory_columns(&self) -> usize {
                $crate::entity::AbstractChestedHorse::chested_inventory_columns(self)
            }

            fn horse_hurt_sound(&self, _source: &DamageSource) -> Option<SoundEventRef> {
                Some(&sound_events::ENTITY_LLAMA_HURT)
            }

            fn horse_death_sound(&self) -> Option<SoundEventRef> {
                Some(&sound_events::ENTITY_LLAMA_DEATH)
            }

            fn horse_ambient_sound(&self) -> Option<SoundEventRef> {
                Some(&sound_events::ENTITY_LLAMA_AMBIENT)
            }

            fn eating_sound(&self) -> Option<SoundEventRef> {
                Some(&sound_events::ENTITY_LLAMA_EAT)
            }

            fn angry_sound(&self) -> Option<SoundEventRef> {
                Some(&sound_events::ENTITY_LLAMA_ANGRY)
            }

            /// Vanilla `Llama.playStepSound`.
            fn horse_step_sound(&self, _pos: BlockPos, _block_state: BlockStateId) {
                self.play_sound(&sound_events::ENTITY_LLAMA_STEP, STEP_VOLUME, 1.0);
            }

            fn randomize_attributes(&self, random: &mut LegacyRandom) {
                self.randomize_chested_attributes(random);
            }

            /// Vanilla `Llama.canUseSlot`: every slot.
            fn horse_can_use_slot(&self, _slot: EquipmentSlot) -> bool {
                true
            }

            fn horse_is_food(&self, item_stack: &ItemStack) -> bool {
                REGISTRY.items.is_in_tag(item_stack.item(), &ItemTag::LLAMA_FOOD)
            }

            fn handle_eating(&self, player: &Player, item_stack: &ItemStack) -> bool {
                $crate::entity::entities::Llama::handle_llama_eating(self, player, item_stack)
            }

            fn try_equip_chest(
                &self,
                player: &Player,
                hand: InteractionHand,
                item_stack: &ItemStack,
            ) -> bool {
                self.try_equip_chest_chested(player, hand, item_stack)
            }

            fn horse_mob_interact(&self, player: &Player, hand: InteractionHand) -> InteractionResult {
                self.tameable_horse_mob_interact(player, hand, true)
            }

            /// Vanilla `Llama.isImmobile`: llamas only stop while dying or eating.
            fn horse_is_immobile(&self) -> bool {
                self.is_dead_or_dying() || self.is_eating()
            }

            /// Vanilla `Llama.canMate`: with any other llama, both ready to parent.
            fn horse_can_mate(&self, partner: &dyn Animal) -> bool {
                partner.id() != self.id()
                    && partner
                        .as_llama()
                        .is_some_and(|partner| self.can_parent() && partner.can_parent())
            }

            fn horse_breed_offspring(
                &self,
                world: &Arc<World>,
                partner: &dyn AgeableMob,
            ) -> Option<SharedEntity> {
                $crate::entity::entities::Llama::breed_offspring_with(
                    self,
                    world,
                    partner,
                    &mut runtime_random(),
                )
            }

            fn apply_horse_item_components(&self, item_stack: &ItemStack) {
                if let Some(variant) = item_stack.get(LLAMA_VARIANT) {
                    $crate::entity::entities::Llama::set_variant(self, *variant);
                }
            }

            fn drop_horse_equipment(&self) {
                self.drop_chested_equipment();
            }

            /// Vanilla `Llama.getPassengerAttachmentPoint`: no rearing to follow.
            fn horse_passenger_attachment_point(&self, passenger: &dyn Entity) -> DVec3 {
                self.default_passenger_attachment_point(passenger)
            }

            /// Vanilla `Llama.supportQuadLeash`.
            fn horse_support_quad_leash(&self) -> bool {
                false
            }

            fn horse_follow_leash_speed(&self) -> f64 {
                FOLLOW_LEASH_SPEED
            }

            fn cause_horse_fall_damage(
                &self,
                fall_distance: f64,
                damage_modifier: f32,
                source: &DamageSource,
            ) -> bool {
                $crate::entity::entities::Llama::cause_llama_fall_damage(
                    self,
                    fall_distance,
                    damage_modifier,
                    source,
                )
            }

            $($horse)*
        }
    };
}

pub(crate) use llama_horse;

/// A llama.
#[entity_behavior(class = "Llama", spawn_rule)]
pub struct LlamaEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    ageable_base: AgeableMobBase,
    animal_base: AnimalBase,
    horse_base: AbstractHorseBase,
    llama_base: LlamaBase,
    entity_data: SyncMutex<LlamaEntityData>,
}

// SAFETY: This key is owned by Steel and uniquely identifies `LlamaEntity`.
unsafe impl DowncastType for LlamaEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/llama");
}

impl LlamaEntity {
    /// Vanilla `SpawnPlacements` predicate: `Animal.checkAnimalSpawnRules`.
    pub(crate) const SPAWN_RULE: SpawnRule = |entity_type, level, spawn_reason, pos, random| {
        <Self as Animal>::check_animal_spawn_rules(entity_type, level, spawn_reason, pos, random)
    };

    /// Creates a new llama.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Creates a llama from saved base data.
    #[must_use]
    pub fn from_saved(entity_type: EntityTypeRef, load: EntityBaseLoad) -> Self {
        Self::new_with_base(
            EntityBase::from_load(load, entity_type.dimensions),
            entity_type,
        )
    }

    fn new_with_base(base: EntityBase, entity_type: EntityTypeRef) -> Self {
        let (horse_base, living_base, mob_base) = new_llama_bases(entity_type);
        let mut entity_data = LlamaEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);
        Self {
            base,
            entity_type,
            living_base,
            mob_base,
            ageable_base: AgeableMobBase::new(),
            animal_base: AnimalBase::new(),
            horse_base,
            llama_base: LlamaBase::default(),
            entity_data: SyncMutex::new(entity_data),
        }
    }
}

/// The horse, living and mob state of a new llama, its goals registered.
pub(crate) fn new_llama_bases(
    entity_type: EntityTypeRef,
) -> (AbstractHorseBase, LivingEntityBase, MobBase) {
    let horse_base = AbstractHorseBase::new();
    let living_base = horse_base.new_living_base(entity_type);
    let mob_base = MobBase::new();
    AnimalBase::initialize_pathfinding_malus(&mob_base);
    let follow_range = living_base
        .attributes()
        .lock()
        .required_value(vanilla_attributes::FOLLOW_RANGE);
    mob_base
        .navigation()
        .lock()
        .set_required_path_length(REQUIRED_PATH_LENGTH, follow_range);
    register_llama_goals(&mob_base);
    (horse_base, living_base, mob_base)
}

impl Llama for LlamaEntity {
    fn llama_base(&self) -> &LlamaBase {
        &self.llama_base
    }

    fn strength(&self) -> i32 {
        *self.entity_data.lock().strength.get()
    }

    fn set_synced_strength(&self, strength: i32) {
        self.entity_data.lock().strength.set(strength);
    }

    fn variant(&self) -> LlamaVariant {
        LlamaVariant::by_id(*self.entity_data.lock().variant.get())
    }

    fn set_variant(&self, variant: LlamaVariant) {
        self.entity_data.lock().variant.set(variant.id());
    }
}

llama_horse!(LlamaEntity {
    fn finalize_horse_spawn(
        &self,
        level: &dyn ServerLevelAccessor,
        difficulty: DifficultyInstance,
        spawn_reason: EntitySpawnReason,
        group_data: Option<SpawnGroupData>,
    ) -> Option<SpawnGroupData> {
        self.finalize_llama_spawn(level, difficulty, spawn_reason, group_data)
    }

    fn save_horse(&self, nbt: &mut NbtCompound) {
        self.save_llama(nbt);
    }

    fn load_horse(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.load_llama(nbt);
    }
});

abstract_horse_entity! {
    LlamaEntity;
    entity {}
    living {}
    ageable {}
    animal {}
    mob {}
    pathfinder {}
}
