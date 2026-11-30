//! Vanilla `Panda`: a bamboo-eating animal whose two genes give it a personality.

mod gene;
mod goals;
#[cfg(test)]
mod tests;

use std::sync::{Arc, Weak};

use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_macros::entity_behavior;
use steel_math::{DEG_TO_RAD, trig};
use steel_protocol::packets::game::{CTakeItemEntity, SoundSource};
use steel_registry::entity_data::EntityPose;
use steel_registry::entity_type::{
    EntityAttachmentPoint, EntityAttachments, EntityDimensions, EntityTypeRef,
};
use steel_registry::item_stack::ItemStack;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_entity_data::PandaEntityData;
use steel_registry::vanilla_game_rules::MOB_DROPS;
use steel_registry::vanilla_item_tags::ItemTag;
use steel_registry::{
    REGISTRY, TaggedRegistryExt as _, sound_events, vanilla_attributes, vanilla_game_events,
    vanilla_items,
};
use steel_utils::locks::SyncMutex;
use steel_utils::random::Random;
use steel_utils::random::legacy_random::LegacyRandom;
use steel_utils::types::InteractionHand;
use steel_utils::{BlockPos, BlockStateId, ChunkPos, Downcast, DowncastType, DowncastTypeKey};

use crate::behavior::InteractionResult;
use crate::entity::damage::DamageSource;
use crate::entity::entities::ItemEntity;
use crate::entity::mob::do_hurt_target_default;
use crate::entity::{
    AgeableMob, AgeableMobBase, AgeableMobGroupData, Animal, AnimalBase, Entity, EntityBase,
    EntityBaseLoad, EntitySpawnReason, EntitySyncedData, LivingEntity, LivingEntityBase,
    LivingTravelInput, Mob, MobBase, PathfinderMob, RemovalReason, SharedEntity, SpawnGroupData,
    SpawnRule, sync_dirty_mob_effects,
};
use crate::inventory::equipment::EquipmentSlot;
use crate::loot::vanilla_loot_tables;
use crate::physics::MoveResult;
use crate::player::Player;
use crate::world::{DifficultyInstance, ServerLevelAccessor, World};
pub use gene::Gene;
use goals::register_goals;

/// Vanilla `Panda.BABY_DIMENSIONS`: half size, with its own eye height and passenger
/// point.
const BABY_SCALE: f32 = 0.5;
const TAG_MAIN_GENE: &str = "MainGene";
const TAG_HIDDEN_GENE: &str = "HiddenGene";
const BABY_EYE_HEIGHT: f32 = 0.281_25;
const BABY_PASSENGER_ATTACHMENT_Y: f64 = 0.5625;
static BABY_PASSENGER_ATTACHMENTS: [EntityAttachmentPoint; 1] = [EntityAttachmentPoint::new(
    0.0,
    BABY_PASSENGER_ATTACHMENT_Y,
    0.0,
)];

/// Vanilla `DATA_ID_FLAGS` bits.
const FLAG_SNEEZE: i8 = 2;
const FLAG_ROLL: i8 = 4;
const FLAG_SIT: i8 = 8;
const FLAG_ON_BACK: i8 = 16;
/// Vanilla `TOTAL_ROLL_STEPS`: a roll lasts this many ticks...
const TOTAL_ROLL_STEPS: i32 = 32;
/// ...pushing off this hard, half as hard for cubs...
const ROLL_PUSH: f32 = 0.2;
const BABY_ROLL_PUSH: f32 = 0.1;
/// ...hopping this high at the start and on these ticks.
const ROLL_HOP_SPEED: f64 = 0.27;
const ROLL_HOP_TICKS: [i32; 3] = [7, 15, 23];
/// Vanilla `TOTAL_UNHAPPY_TIME`: a panda that finds no bamboo to breed by sulks this long,
/// complaining on these ticks left.
pub(super) const TOTAL_UNHAPPY_TIME: i32 = 32;
const UNHAPPY_SOUND_TICKS: [i32; 2] = [29, 14];
/// Vanilla `tick`: an unhappy panda glares at its target at most this fast.
const UNHAPPY_LOOK_SPEED: f32 = 90.0;
/// Vanilla `tick`: a sneeze builds up for this many ticks.
const SNEEZE_TICKS: i32 = 20;
/// Vanilla `afterSneeze`: pandas this far around a sneeze jump.
const SNEEZE_STARTLE_RANGE: f64 = 10.0;
/// Vanilla `handleEating`: a sitting panda starts eating one tick in this many...
const START_EATING_CHANCE: i32 = 80;
const START_EATING_ROLL: i32 = 1;
/// ...may stop after this many eating ticks, one tick in this many...
const MIN_EATING_TICKS: i32 = 80;
const STOP_EATING_CHANCE: i32 = 20;
const STOP_EATING_ROLL: i32 = 1;
/// ...and finishes the food after this many.
const FINISH_EATING_TICKS: i32 = 100;
/// Vanilla `EAT_TICK_INTERVAL`: it munches every this many ticks...
const EAT_TICK_INTERVAL: i32 = 5;
/// ...at half or full volume, and a pitch spread around 1.
const EAT_SOUND_BASE_VOLUME: f32 = 0.5;
const EAT_SOUND_PITCH_SPREAD: f32 = 0.2;
const SOUND_VOLUME: f32 = 1.0;
const SOUND_PITCH: f32 = 1.0;
const STEP_SOUND_VOLUME: f32 = 0.15;
/// Vanilla `setAttributes`.
const WEAK_MAX_HEALTH: f64 = 10.0;
const LAZY_MOVEMENT_SPEED: f64 = 0.07_f32 as f64;
/// Vanilla `finalizeSpawn`: a fifth of spawned pandas are cubs.
const BABY_SPAWN_CHANCE: f32 = 0.2;
/// Vanilla `setGeneFromParents`: each gene mutates one time in this many.
const GENE_MUTATION_CHANCE: i32 = 32;

/// Panda state kept outside the synced data.
struct PandaState {
    got_bamboo: bool,
    did_bite: bool,
    roll_counter: i32,
    roll_delta: DVec3,
    /// Vanilla `PandaLookAtPlayerGoal.lookAt`, which the breed goal sets.
    look_at: Option<SharedEntity>,
}

/// A panda.
#[entity_behavior(class = "Panda", spawn_rule)]
pub struct PandaEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    ageable_base: AgeableMobBase,
    animal_base: AnimalBase,
    entity_data: SyncMutex<PandaEntityData>,
    state: SyncMutex<PandaState>,
}

// SAFETY: The owner-scoped type key uniquely identifies PandaEntity.
unsafe impl DowncastType for PandaEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/panda");
}

impl PandaEntity {
    /// Vanilla `SpawnPlacements` predicate: `Animal.checkAnimalSpawnRules`.
    pub(crate) const SPAWN_RULE: SpawnRule = |entity_type, level, spawn_reason, pos, random| {
        <Self as Animal>::check_animal_spawn_rules(entity_type, level, spawn_reason, pos, random)
    };

    /// Creates a new panda.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Loads a saved panda.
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
        AnimalBase::initialize_pathfinding_malus(&mob_base);
        register_goals(&mob_base);
        // Vanilla only lets adults pick up loot, and a fresh panda is always an adult.
        *mob_base.can_pick_up_loot().lock() = true;
        let mut entity_data = PandaEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);
        Self {
            base,
            entity_type,
            living_base,
            mob_base,
            ageable_base: AgeableMobBase::new(),
            animal_base: AnimalBase::new(),
            entity_data: SyncMutex::new(entity_data),
            state: SyncMutex::new(PandaState {
                got_bamboo: false,
                did_bite: false,
                roll_counter: 0,
                roll_delta: DVec3::ZERO,
                look_at: None,
            }),
        }
    }

    fn flag(&self, flag: i8) -> bool {
        *self.entity_data.lock().id_flags.get() & flag != 0
    }

    fn set_flag(&self, flag: i8, value: bool) {
        let mut entity_data = self.entity_data.lock();
        let flags = *entity_data.id_flags.get();
        entity_data
            .id_flags
            .set(if value { flags | flag } else { flags & !flag });
    }

    /// The gene the panda shows unless it is recessive.
    #[must_use]
    pub fn main_gene(&self) -> Gene {
        Gene::by_id(*self.entity_data.lock().main_gene.get())
    }

    /// Sets the main gene.
    pub fn set_main_gene(&self, gene: Gene) {
        self.entity_data.lock().main_gene.set(gene.id());
    }

    /// The gene the panda carries behind its main gene.
    #[must_use]
    pub fn hidden_gene(&self) -> Gene {
        Gene::by_id(*self.entity_data.lock().hidden_gene.get())
    }

    /// Sets the hidden gene.
    pub fn set_hidden_gene(&self, gene: Gene) {
        self.entity_data.lock().hidden_gene.set(gene.id());
    }

    /// Vanilla `getVariant`: the personality the genes show.
    #[must_use]
    pub fn variant(&self) -> Gene {
        Gene::variant_from_genes(self.main_gene(), self.hidden_gene())
    }

    /// Whether the panda shows the lazy gene.
    #[must_use]
    pub fn is_lazy(&self) -> bool {
        self.variant() == Gene::Lazy
    }

    /// Whether the panda shows the worried gene.
    #[must_use]
    pub fn is_worried(&self) -> bool {
        self.variant() == Gene::Worried
    }

    /// Whether the panda shows the playful gene.
    #[must_use]
    pub fn is_playful(&self) -> bool {
        self.variant() == Gene::Playful
    }

    /// Whether the panda shows the brown gene.
    #[must_use]
    pub fn is_brown(&self) -> bool {
        self.variant() == Gene::Brown
    }

    /// Whether the panda shows the weak gene.
    #[must_use]
    pub fn is_weak(&self) -> bool {
        self.variant() == Gene::Weak
    }

    /// Vanilla `getOneOfGenesRandomly`.
    fn one_of_genes_randomly(&self, random: &mut impl Random) -> Gene {
        if random.next_bool() {
            self.main_gene()
        } else {
            self.hidden_gene()
        }
    }

    /// Vanilla `setGeneFromParents`: one gene from each parent, the main one from either,
    /// each re-rolled one time in [`GENE_MUTATION_CHANCE`].
    pub fn set_gene_from_parents(
        &self,
        parent: &Self,
        partner: Option<&Self>,
        random: &mut impl Random,
    ) {
        match partner {
            None => {
                if random.next_bool() {
                    self.set_main_gene(parent.one_of_genes_randomly(random));
                    self.set_hidden_gene(Gene::random(random));
                } else {
                    self.set_main_gene(Gene::random(random));
                    self.set_hidden_gene(parent.one_of_genes_randomly(random));
                }
            }
            Some(partner) => {
                if random.next_bool() {
                    self.set_main_gene(parent.one_of_genes_randomly(random));
                    self.set_hidden_gene(partner.one_of_genes_randomly(random));
                } else {
                    self.set_main_gene(partner.one_of_genes_randomly(random));
                    self.set_hidden_gene(parent.one_of_genes_randomly(random));
                }
            }
        }
        if random.next_i32_bounded(GENE_MUTATION_CHANCE) == 0 {
            self.set_main_gene(Gene::random(random));
        }
        if random.next_i32_bounded(GENE_MUTATION_CHANCE) == 0 {
            self.set_hidden_gene(Gene::random(random));
        }
    }

    /// Vanilla `setAttributes`: weak pandas are frail and lazy ones slow.
    pub fn set_attributes(&self) {
        let mut attributes = self.attributes().lock();
        if self.is_weak() {
            attributes.set_base_value(vanilla_attributes::MAX_HEALTH, WEAK_MAX_HEALTH);
        }
        if self.is_lazy() {
            attributes.set_base_value(vanilla_attributes::MOVEMENT_SPEED, LAZY_MOVEMENT_SPEED);
        }
    }

    /// A runtime-seeded vanilla random, standing in for the panda's own random.
    fn runtime_random() -> LegacyRandom {
        LegacyRandom::from_seed(rand::random())
    }

    /// Ticks left of sulking at a failed breeding attempt.
    #[must_use]
    pub fn unhappy_counter(&self) -> i32 {
        *self.entity_data.lock().unhappy_counter.get()
    }

    pub(super) fn set_unhappy_counter(&self, counter: i32) {
        self.entity_data.lock().unhappy_counter.set(counter);
    }

    /// Whether the panda is sneezing.
    #[must_use]
    pub fn is_sneezing(&self) -> bool {
        self.flag(FLAG_SNEEZE)
    }

    /// Starts or ends a sneeze.
    pub fn sneeze(&self, sneezing: bool) {
        self.set_flag(FLAG_SNEEZE, sneezing);
        if !sneezing {
            self.set_sneeze_counter(0);
        }
    }

    /// How long the current sneeze has lasted.
    #[must_use]
    pub fn sneeze_counter(&self) -> i32 {
        *self.entity_data.lock().sneeze_counter.get()
    }

    fn set_sneeze_counter(&self, counter: i32) {
        self.entity_data.lock().sneeze_counter.set(counter);
    }

    /// Vanilla `afterSneeze`: the sneeze startles the pandas around into a jump and,
    /// rarely, blows out a slime ball.
    ///
    /// VANILLA CLIENT-LOCAL: the sneeze particle is `Level.addParticle`.
    pub fn after_sneeze(&self) {
        self.play_sound(
            &sound_events::ENTITY_PANDA_SNEEZE,
            SOUND_VOLUME,
            SOUND_PITCH,
        );
        let Some(world) = self.level() else {
            return;
        };
        let area = self.bounding_box().inflate(SNEEZE_STARTLE_RANGE);
        for entity in world.get_entities_in_aabb_matching(&area, Downcast::is::<Self>) {
            let Some(panda) = entity.downcast_ref::<Self>() else {
                continue;
            };
            if !AgeableMob::is_baby(panda)
                && panda.on_ground()
                && !panda.is_in_water()
                && panda.can_perform_action()
            {
                panda.jump_from_ground();
            }
        }
        if world.get_game_rule(&MOB_DROPS) {
            self.drop_from_gift_loot_table(
                &vanilla_loot_tables::GAMEPLAY_PANDA_SNEEZE,
                &mut |_world, item_stack| {
                    self.spawn_at_location(item_stack, 0.0);
                },
            );
        }
    }

    /// Whether the panda sits.
    #[must_use]
    pub fn is_sitting(&self) -> bool {
        self.flag(FLAG_SIT)
    }

    /// Sits down or stands up.
    pub fn sit(&self, sitting: bool) {
        self.set_flag(FLAG_SIT, sitting);
    }

    /// Whether the panda lies on its back.
    #[must_use]
    pub fn is_on_back(&self) -> bool {
        self.flag(FLAG_ON_BACK)
    }

    pub(super) fn set_on_back(&self, on_back: bool) {
        self.set_flag(FLAG_ON_BACK, on_back);
    }

    /// Whether the panda is rolling over.
    #[must_use]
    pub fn is_rolling(&self) -> bool {
        self.flag(FLAG_ROLL)
    }

    pub(super) fn roll(&self, rolling: bool) {
        self.set_flag(FLAG_ROLL, rolling);
    }

    /// Whether the panda is eating.
    #[must_use]
    pub fn is_eating(&self) -> bool {
        self.eat_counter() > 0
    }

    /// Starts or stops eating.
    pub fn eat(&self, eating: bool) {
        self.set_eat_counter(i32::from(eating));
    }

    fn eat_counter(&self) -> i32 {
        *self.entity_data.lock().eat_counter.get()
    }

    fn set_eat_counter(&self, counter: i32) {
        self.entity_data.lock().eat_counter.set(counter);
    }

    /// Vanilla `isScared`: worried pandas fear thunder.
    #[must_use]
    pub fn is_scared(&self) -> bool {
        self.is_worried() && self.level().is_some_and(|world| world.is_thundering())
    }

    /// Vanilla `canPerformAction`: not busy lying about, hiding, eating, rolling or sitting.
    #[must_use]
    pub fn can_perform_action(&self) -> bool {
        !self.is_on_back()
            && !self.is_scared()
            && !self.is_eating()
            && !self.is_rolling()
            && !self.is_sitting()
    }

    /// Vanilla `canPickUpAndEat`.
    pub(super) fn can_pick_up_and_eat(item: &ItemEntity) -> bool {
        item.get_item()
            .item()
            .has_tag(&ItemTag::PANDA_EATS_FROM_GROUND)
            && Entity::is_alive(item)
            && !item.has_pickup_delay()
    }

    pub(super) fn main_hand(&self) -> ItemStack {
        self.equipment_in_slot(EquipmentSlot::MainHand)
    }

    pub(super) fn set_main_hand(&self, item: ItemStack) {
        self.living_base
            .equipment()
            .lock()
            .set(EquipmentSlot::MainHand, item);
    }

    /// Vanilla `tryToSit`.
    pub(super) fn try_to_sit(&self) {
        if self.is_in_water() {
            return;
        }
        let input = self.travel_input();
        self.set_travel_input(LivingTravelInput::new(
            input.sideways(),
            input.vertical(),
            0.0,
        ));
        self.mob_base.navigation().lock().stop();
        self.sit(true);
    }

    pub(super) fn got_bamboo(&self) -> bool {
        self.state.lock().got_bamboo
    }

    pub(super) fn did_bite(&self) -> bool {
        self.state.lock().did_bite
    }

    pub(super) fn look_at(&self) -> Option<SharedEntity> {
        self.state.lock().look_at.clone()
    }

    pub(super) fn set_look_at(&self, look_at: Option<SharedEntity>) {
        self.state.lock().look_at = look_at;
    }

    /// The panda half of vanilla `Panda.tick`, after the living tick.
    fn tick_panda(&self) {
        let Some(world) = self.level() else {
            return;
        };
        if self.is_worried() {
            if world.is_thundering() && !self.is_in_water() {
                self.sit(true);
                self.eat(false);
            } else if !self.is_eating() {
                self.sit(false);
            }
        }

        let target = self.target();
        if target.is_none() {
            let mut state = self.state.lock();
            state.got_bamboo = false;
            state.did_bite = false;
        }

        let unhappy = self.unhappy_counter();
        if unhappy > 0 {
            if let Some(target) = &target {
                self.look_at_turning(target.as_ref(), UNHAPPY_LOOK_SPEED, UNHAPPY_LOOK_SPEED);
            }
            if UNHAPPY_SOUND_TICKS.contains(&unhappy) {
                self.play_sound(
                    &sound_events::ENTITY_PANDA_CANT_BREED,
                    SOUND_VOLUME,
                    SOUND_PITCH,
                );
            }
            self.set_unhappy_counter(unhappy - 1);
        }

        if self.is_sneezing() {
            let counter = self.sneeze_counter() + 1;
            self.set_sneeze_counter(counter);
            if counter > SNEEZE_TICKS {
                self.sneeze(false);
                self.after_sneeze();
            } else if counter == 1 {
                self.play_sound(
                    &sound_events::ENTITY_PANDA_PRE_SNEEZE,
                    SOUND_VOLUME,
                    SOUND_PITCH,
                );
            }
        }

        if self.is_rolling() {
            self.handle_roll();
        } else {
            self.state.lock().roll_counter = 0;
        }

        if self.is_sitting() {
            self.base().set_x_rot(0.0);
        }
        self.handle_eating();
    }

    /// Vanilla `handleEating`: a sitting panda holding food munches on it and, given
    /// long enough, finishes what it can eat off the ground.
    fn handle_eating(&self) {
        let holding_nothing = self.main_hand().is_empty();
        if !self.is_eating()
            && self.is_sitting()
            && !self.is_scared()
            && !holding_nothing
            && rand::random_range(0..START_EATING_CHANCE) == START_EATING_ROLL
        {
            self.eat(true);
        } else if holding_nothing || !self.is_sitting() {
            self.eat(false);
        }

        if !self.is_eating() {
            return;
        }
        self.play_eating_sound_every_few_ticks();
        let counter = self.eat_counter();
        if counter > MIN_EATING_TICKS
            && rand::random_range(0..STOP_EATING_CHANCE) == STOP_EATING_ROLL
        {
            if counter > FINISH_EATING_TICKS
                && self
                    .main_hand()
                    .item()
                    .has_tag(&ItemTag::PANDA_EATS_FROM_GROUND)
            {
                self.set_main_hand(ItemStack::empty());
                self.game_event(&vanilla_game_events::EAT);
                self.sit(false);
            }
            self.eat(false);
            return;
        }
        self.set_eat_counter(counter + 1);
    }

    /// Vanilla `addEatingParticles`; the particles are client-local.
    fn play_eating_sound_every_few_ticks(&self) {
        if self.eat_counter() % EAT_TICK_INTERVAL != 0 {
            return;
        }
        let volume =
            EAT_SOUND_BASE_VOLUME + EAT_SOUND_BASE_VOLUME * rand::random_range(0..2) as f32;
        let pitch = (rand::random::<f32>() - rand::random::<f32>()) * EAT_SOUND_PITCH_SPREAD + 1.0;
        self.play_sound(&sound_events::ENTITY_PANDA_EAT, volume, pitch);
    }

    /// Vanilla `handleRoll`: a push in the facing direction, with hops along the way.
    fn handle_roll(&self) {
        let roll_counter = {
            let mut state = self.state.lock();
            state.roll_counter += 1;
            state.roll_counter
        };
        if roll_counter > TOTAL_ROLL_STEPS {
            self.roll(false);
            return;
        }
        let movement = self.velocity();
        if roll_counter == 1 {
            let angle = self.rotation().0 * DEG_TO_RAD;
            let push = if AgeableMob::is_baby(self) {
                BABY_ROLL_PUSH
            } else {
                ROLL_PUSH
            };
            let roll_delta = DVec3::new(
                movement.x + f64::from(-trig::sin(angle) * push),
                0.0,
                movement.z + f64::from(trig::cos(angle) * push),
            );
            self.state.lock().roll_delta = roll_delta;
            self.set_velocity(roll_delta + DVec3::new(0.0, ROLL_HOP_SPEED, 0.0));
        } else if !ROLL_HOP_TICKS.contains(&roll_counter) {
            let roll_delta = self.state.lock().roll_delta;
            self.set_velocity(DVec3::new(roll_delta.x, movement.y, roll_delta.z));
        } else {
            let hop = if self.on_ground() {
                ROLL_HOP_SPEED
            } else {
                movement.y
            };
            self.set_velocity(DVec3::new(0.0, hop, 0.0));
        }
    }

    /// Vanilla `BABY_DIMENSIONS`: the adult scaled by [`BABY_SCALE`], with its own eye
    /// height and passenger point, which the scaling leaves alone.
    fn baby_dimensions(&self) -> EntityDimensions {
        let adult = self.entity_type.dimensions;
        EntityDimensions::new_with_attachments(
            adult.width * BABY_SCALE,
            adult.height * BABY_SCALE,
            BABY_EYE_HEIGHT,
            EntityAttachments::new(&BABY_PASSENGER_ATTACHMENTS, &[], &[], &[]),
        )
    }
}

impl Entity for PandaEntity {
    fn base(&self) -> &EntityBase {
        &self.base
    }

    fn entity_type(&self) -> EntityTypeRef {
        self.entity_type
    }

    fn tick(self: Arc<Self>) {
        let entity: SharedEntity = Arc::<Self>::clone(&self);
        self.tick_living_entity(&entity);
        self.tick_panda();
    }

    fn base_tick(&self) {
        Mob::base_tick_mob(self);
    }

    fn dimensions_for_pose(&self, _pose: EntityPose) -> EntityDimensions {
        let scale = LivingEntity::get_scale(self);
        if AgeableMob::is_baby(self) {
            self.baby_dimensions().scale(scale)
        } else {
            self.entity_type.dimensions.scale(scale)
        }
    }

    fn synced_data(&self) -> Option<&dyn EntitySyncedData> {
        Some(&self.entity_data)
    }

    fn update_data_before_sync(&self) {
        sync_dirty_mob_effects(&self.living_base, &self.entity_data);
    }

    fn sound_source(&self) -> SoundSource {
        SoundSource::Neutral
    }

    fn play_step_sound(&self, _pos: BlockPos, _block_state: BlockStateId) {
        self.play_sound(
            &sound_events::ENTITY_PANDA_STEP,
            STEP_SOUND_VOLUME,
            SOUND_PITCH,
        );
    }

    fn save_additional(&self, nbt: &mut NbtCompound) {
        self.save_mob(nbt);
        self.save_ageable_mob(nbt);
        self.save_animal(nbt);
        nbt.insert(TAG_MAIN_GENE, self.main_gene().name());
        nbt.insert(TAG_HIDDEN_GENE, self.hidden_gene().name());
    }

    fn load_additional(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.load_mob(nbt);
        self.load_ageable_mob(nbt);
        self.load_animal(nbt);
        let gene = |key| {
            nbt.string(key)
                .and_then(|name| Gene::by_name(&name.to_str()))
                .unwrap_or(Gene::Normal)
        };
        self.set_main_gene(gene(TAG_MAIN_GENE));
        self.set_hidden_gene(gene(TAG_HIDDEN_GENE));
    }
}

impl LivingEntity for PandaEntity {
    fn living_base(&self) -> &LivingEntityBase {
        &self.living_base
    }

    fn get_health(&self) -> f32 {
        *self.entity_data.lock().living_entity().health.get()
    }

    fn set_health(&self, health: f32) {
        let max_health = self.get_max_health();
        self.entity_data
            .lock()
            .living_entity_mut()
            .health
            .set(health.clamp(0.0, max_health));
    }

    fn hurt_sound(&self, _source: &DamageSource) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_PANDA_HURT)
    }

    fn death_sound(&self) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_PANDA_DEATH)
    }

    /// Vanilla `hurtServer`: getting hurt gets the panda up.
    fn hurt_server(&self, world: &World, source: &DamageSource, amount: f32) -> bool {
        self.sit(false);
        self.default_hurt_server(world, source, amount)
    }

    /// Vanilla `canDispenserEquipIntoSlot`: dispensers only fill its paws.
    fn can_dispenser_equip_into_slot(&self, slot: EquipmentSlot) -> bool {
        slot == EquipmentSlot::MainHand && Mob::can_pick_up_loot(self)
    }

    fn server_ai_step(&self, entity: &SharedEntity) {
        Mob::mob_server_ai_step(self, entity);
    }

    fn ai_step(&self, entity: &SharedEntity) -> Option<MoveResult> {
        let result = Mob::mob_ai_step(self, entity);
        AgeableMob::tick_ageable_mob(self);
        Animal::tick_animal_love(self);
        result
    }
}

impl AgeableMob for PandaEntity {
    fn ageable_base(&self) -> &AgeableMobBase {
        &self.ageable_base
    }

    fn is_age_locked(&self) -> bool {
        *self.entity_data.lock().ageable_mob().age_locked.get()
    }

    fn set_age_locked(&self, age_locked: bool) {
        self.entity_data
            .lock()
            .ageable_mob_mut()
            .age_locked
            .set(age_locked);
    }

    fn set_synced_baby(&self, baby: bool) {
        self.entity_data.lock().ageable_mob_mut().baby.set(baby);
    }

    fn age_boundary_changed(&self, _baby: bool) {
        self.refresh_dimensions();
    }

    /// Vanilla `getBreedOffspring`: the cub inherits from both parents.
    fn initialize_breed_offspring(&self, partner: &dyn AgeableMob, offspring: &dyn AgeableMob) {
        let Some(cub) = offspring.downcast_ref::<Self>() else {
            return;
        };
        if let Some(partner) = partner.downcast_ref::<Self>() {
            cub.set_gene_from_parents(self, Some(partner), &mut Self::runtime_random());
        }
        cub.set_attributes();
    }
}

impl Animal for PandaEntity {
    fn animal_base(&self) -> &AnimalBase {
        &self.animal_base
    }

    fn is_food(&self, item_stack: &ItemStack) -> bool {
        REGISTRY
            .items
            .is_in_tag(item_stack.item(), &ItemTag::PANDA_FOOD)
    }
}

impl Mob for PandaEntity {
    fn mob_base(&self) -> &MobBase {
        &self.mob_base
    }

    fn mob_flags(&self) -> i8 {
        *self.entity_data.lock().mob().mob_flags.get()
    }

    fn set_mob_flags(&self, flags: i8) {
        self.entity_data.lock().mob_mut().mob_flags.set(flags);
    }

    fn tick_goal_selectors(&self, entity: &SharedEntity) {
        PathfinderMob::tick_pathfinder_goal_selectors(self, entity);
    }

    fn tick_path_navigation(&self) {
        PathfinderMob::tick_pathfinder_path_navigation(self);
    }

    /// Vanilla `PandaMoveControl`: a busy panda stays put.
    fn tick_move_control(&self) {
        if self.can_perform_action() {
            self.mob_tick_move_control();
        }
    }

    fn custom_server_ai_step(&self, _entity: &SharedEntity) {
        Animal::custom_server_ai_step_animal(self);
    }

    /// Vanilla `isAggressive`: the aggressive gene, whatever the attack goal says.
    fn is_aggressive(&self) -> bool {
        self.variant() == Gene::Aggressive
    }

    fn mob_can_be_leashed(&self) -> bool {
        false
    }

    /// Vanilla `doHurtTarget`: a panda that is not aggressive bites once.
    fn do_hurt_target(&self, entity: &SharedEntity, world: &World, target: &SharedEntity) -> bool {
        if !self.is_aggressive() {
            self.state.lock().did_bite = true;
        }
        do_hurt_target_default(self, entity, world, target)
    }

    fn play_attack_sound(&self) {
        self.play_sound(&sound_events::ENTITY_PANDA_BITE, SOUND_VOLUME, SOUND_PITCH);
    }

    fn ambient_sound(&self) -> Option<SoundEventRef> {
        Some(if self.is_aggressive() {
            &sound_events::ENTITY_PANDA_AGGRESSIVE_AMBIENT
        } else if self.is_worried() {
            &sound_events::ENTITY_PANDA_WORRIED_AMBIENT
        } else {
            &sound_events::ENTITY_PANDA_AMBIENT
        })
    }

    /// Vanilla `mobInteract`: bamboo grows cubs, makes adults fall in love, and makes
    /// pandas already in love sit down for a snack.
    fn mob_interact(&self, player: &Player, hand: InteractionHand) -> InteractionResult {
        if self.is_scared() {
            return InteractionResult::Pass;
        }
        if self.is_on_back() {
            self.set_on_back(false);
            return InteractionResult::Success;
        }
        let held = player.inventory.lock().get_item_in_hand(hand).clone();
        if !self.is_food(&held) {
            let holds_golden_dandelion = [InteractionHand::MainHand, InteractionHand::OffHand]
                .into_iter()
                .any(|hand| {
                    player
                        .inventory
                        .lock()
                        .get_item_in_hand(hand)
                        .is(&vanilla_items::GOLDEN_DANDELION)
                });
            return if AgeableMob::is_baby(self) && holds_golden_dandelion {
                Animal::mob_interact_animal(self, player, hand)
            } else {
                InteractionResult::Pass
            };
        }

        if self.target().is_some() {
            self.state.lock().got_bamboo = true;
        }
        if self.can_age_up() {
            self.use_player_item(player, hand);
            self.age_up(
                AgeableMobBase::get_speed_up_seconds_when_feeding(-self.get_age()),
                true,
            );
        } else if AgeableMob::is_baby(self) {
            return InteractionResult::Pass;
        } else if self.get_age() == 0 && self.can_fall_in_love() {
            self.use_player_item(player, hand);
            self.set_in_love(Some(player));
        } else {
            if self.level().is_none() || self.is_sitting() || self.is_in_water() {
                return InteractionResult::Pass;
            }
            self.try_to_sit();
            self.eat(true);
            let current = self.main_hand();
            if !current.is_empty() && !player.has_infinite_materials() {
                self.spawn_at_location(current, 0.0);
            }
            self.set_main_hand(ItemStack::new(held.item()));
            self.use_player_item(player, hand);
        }
        InteractionResult::SuccessServer
    }

    /// Vanilla `finalizeSpawn`: random genes, and a fifth of spawns are cubs.
    fn finalize_spawn(
        &self,
        level: &dyn ServerLevelAccessor,
        difficulty: DifficultyInstance,
        spawn_reason: EntitySpawnReason,
        group_data: Option<SpawnGroupData>,
    ) -> Option<SpawnGroupData> {
        let mut random = Self::runtime_random();
        self.set_main_gene(Gene::random(&mut random));
        self.set_hidden_gene(Gene::random(&mut random));
        self.set_attributes();
        let group_data = group_data.unwrap_or(SpawnGroupData::AgeableMob(
            AgeableMobGroupData::with_baby_spawn_chance(BABY_SPAWN_CHANCE),
        ));
        self.finalize_spawn_ageable_mob(level, difficulty, spawn_reason, Some(group_data))
    }

    /// Vanilla `pickUpItem`: empty paws take food it can eat off the ground.
    fn pick_up_item(&self, world: &Arc<World>, item_entity: &ItemEntity) {
        if !self.main_hand().is_empty() || !Self::can_pick_up_and_eat(item_entity) {
            return;
        }
        // TODO(advancements): vanilla `onItemPickup` fires the
        // THROWN_ITEM_PICKED_UP_BY_ENTITY criterion here.
        let item = item_entity.get_item();
        let count = item.count();
        self.set_main_hand(item);
        self.set_guaranteed_drop(EquipmentSlot::MainHand);
        world.broadcast_to_nearby(
            ChunkPos::from_entity_pos(item_entity.position()),
            CTakeItemEntity::new(item_entity.id(), self.id(), count),
            None,
        );
        item_entity.set_removed(RemovalReason::Discarded);
    }
}

impl PathfinderMob for PandaEntity {}
