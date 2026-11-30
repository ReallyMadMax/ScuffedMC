//! Vanilla `Zombie`: the shared body of zombies, husks and later drowned and zombie
//! villagers. It breaks doors on hard difficulty, calls reinforcements, rides
//! chickens as a baby and converts when its eyes stay under water.

mod glue;
mod reinforcement;

pub(crate) use glue::zombie_entity;

use std::sync::Arc;

use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_registry::blocks::BlockRef;
use steel_registry::entity_type::{EntityAttachmentPoint, EntityTypeRef};
use steel_registry::item_stack::ItemStack;
use steel_registry::level_events;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_entity_data::ZombieEntityData;
use steel_registry::vanilla_item_tags::ItemTag;
use steel_registry::{
    REGISTRY, TaggedRegistryExt as _, vanilla_attributes, vanilla_blocks, vanilla_entities,
    vanilla_items,
};
use steel_utils::Identifier;
use steel_utils::locks::SyncMutex;
use steel_utils::types::Difficulty;
use steel_utils::{Downcast as _, DowncastType};

use crate::entity::ai::goal::{
    BreakDoorGoal, GoalId, HurtByTargetGoal, LookAtPlayerGoal, MoveThroughVillageGoal,
    NearestAttackableTargetGoal, RandomLookAroundGoal, RemoveBlockGoal, RemoveBlockSounds,
    SpearUseGoal, WaterAvoidingRandomStrollGoal, ZombieAttackGoal,
};
use crate::entity::attribute::{AttributeModifier, AttributeModifierOperation};
use crate::entity::conversion_tracker::{ConversionSubject, ConversionTracker};
use crate::entity::damage::DamageSource;
use crate::entity::entities::{
    ChickenEntity, TurtleEntity, VillagerEntity, ZombieVillagerEntity, ZombifiedPiglinEntity,
};
use crate::entity::mob::{
    RANDOM_SPAWN_BONUS_ID, do_hurt_target_default, populate_default_equipment_slots_default,
};
use crate::entity::{
    ENTITIES, EntitySpawnReason, LivingEntity, Mob, MobBase, Monster, SharedEntity, SpawnGroupData,
    ZombieGroupData, mob_item_use,
};
use crate::inventory::equipment::EquipmentSlot;
use crate::physics::MoveResult;
use crate::player::Player;
use crate::special_dates;
use crate::world::{DifficultyInstance, ServerLevelAccessor, World};

/// Step height when the attribute is missing.
pub(crate) const DEFAULT_STEP_HEIGHT: f32 = 0.6;
/// Zombie babies are this big; husks share the size with a higher eye.
pub(crate) const BABY_WIDTH: f32 = 0.49;
pub(crate) const BABY_HEIGHT: f32 = 0.98;
pub(crate) const BABY_VEHICLE_ATTACHMENTS: [EntityAttachmentPoint; 1] =
    [EntityAttachmentPoint::new(0.0, 0.1875, 0.0)];

const SPEED_MODIFIER_BABY_ID: Identifier = Identifier::vanilla_static("baby");
const LEADER_ZOMBIE_BONUS_ID: Identifier = Identifier::vanilla_static("leader_zombie_bonus");
const ZOMBIE_RANDOM_SPAWN_BONUS_ID: Identifier =
    Identifier::vanilla_static("zombie_random_spawn_bonus");
/// Babies walk this much faster (added to the multiplier of the base speed).
const BABY_SPEED_BONUS: f64 = 0.5;
/// Babies are worth this many times the experience.
const BABY_XP_MULTIPLIER: f64 = 2.5;

/// Vanilla `ZOMBIE_LEADER_CHANCE`, scaled by the special multiplier.
const ZOMBIE_LEADER_CHANCE: f32 = 0.05;
/// Vanilla `BREAK_DOOR_CHANCE`, scaled by the special multiplier.
const BREAK_DOOR_CHANCE: f32 = 0.1;
pub(crate) const PICK_UP_LOOT_CHANCE: f32 = 0.55;
const BABY_CHANCE: f32 = 0.05;
const JOCKEY_CHANCE: f64 = 0.05;
const JOCKEY_SEARCH_HORIZONTAL: f64 = 5.0;
const JOCKEY_SEARCH_VERTICAL: f64 = 3.0;
const HALLOWEEN_HEAD_CHANCE: f32 = 0.25;
const HALLOWEEN_JACK_O_LANTERN_CHANCE: f32 = 0.1;
const HARD_WEAPON_CHANCE: f32 = 0.05;
const WEAPON_CHANCE: f32 = 0.01;
/// The spawn weapon is a sword or spear one time in this many each, else a shovel.
const WEAPON_ROLL_BOUND: i32 = 6;
const MAX_REINFORCEMENT_CHANCE_BASE: f64 = 0.1_f32 as f64;
const KNOCKBACK_RESISTANCE_BONUS: f64 = 0.05_f32 as f64;
const FOLLOW_RANGE_BONUS_SCALE: f64 = 1.5;
const LEADER_REINFORCEMENT_MIN: f64 = 0.5;
const LEADER_REINFORCEMENT_SPAN: f64 = 0.25;
const LEADER_HEALTH_MIN: f64 = 1.0;
const LEADER_HEALTH_SPAN: f64 = 3.0;
/// A burning, empty-handed zombie sets its target alight with this chance per effective
/// difficulty level.
const FIRE_ATTACK_CHANCE_PER_DIFFICULTY: f32 = 0.3;
const FIRE_SECONDS_PER_DIFFICULTY: i32 = 2;
const TICKS_PER_SECOND: i32 = 20;

/// Eyes under water for this many ticks start the drowning conversion...
pub(crate) const IN_WATER_TIME: i32 = 600;
/// ...which then takes this many ticks.
const DROWNED_CONVERSION_TIME: i32 = 300;
const IN_WATER_TIME_TAG: &str = "InWaterTime";
const DROWNED_CONVERSION_TIME_TAG: &str = "DrownedConversionTime";
const IS_BABY_TAG: &str = "IsBaby";
const CAN_BREAK_DOORS_TAG: &str = "CanBreakDoors";

const BREAK_DOOR_PRIORITY: i32 = 1;
const SPEAR_USE_PRIORITY: i32 = 2;
const ATTACK_PRIORITY: i32 = 3;
const ATTACK_TURTLE_EGG_PRIORITY: i32 = 4;
const MOVE_THROUGH_VILLAGE_PRIORITY: i32 = 6;
const STROLL_PRIORITY: i32 = 7;
const LOOK_PRIORITY: i32 = 8;
const LOOK_AT_PLAYER_DISTANCE: f64 = 8.0;
const SPEAR_APPROACH_DISTANCE: f32 = 10.0;
const SPEAR_TARGET_IN_RANGE_RADIUS: f32 = 2.0;
const MOVE_THROUGH_VILLAGE_DISTANCE_TO_POI: i32 = 4;
const TURTLE_EGG_VERTICAL_SEARCH_RANGE: i32 = 3;
const TURTLE_EGG_ACCEPTED_DISTANCE: f64 = 1.14;
const TURTLE_TARGET_INTERVAL: i32 = 10;
/// The turtle egg block, which zombies trample.
const TURTLE_EGG: BlockRef = &vanilla_blocks::TURTLE_EGG;

/// Vanilla `DOOR_BREAKING_PREDICATE`: zombies only break doors on hard.
fn door_breaking_difficulty(difficulty: Difficulty) -> bool {
    difficulty == Difficulty::Hard
}

/// State every zombie keeps outside its synced data.
pub struct ZombieBase {
    can_break_doors: SyncMutex<bool>,
    /// The running [`BreakDoorGoal`], present while the zombie can break doors.
    break_door_goal: SyncMutex<Option<GoalId>>,
    drowning_tracker: ConversionTracker,
}

impl ZombieBase {
    #[must_use]
    pub(crate) fn new() -> Self {
        Self {
            can_break_doors: SyncMutex::new(false),
            break_door_goal: SyncMutex::new(None),
            drowning_tracker: ConversionTracker::new(
                IN_WATER_TIME_TAG,
                IN_WATER_TIME,
                DROWNED_CONVERSION_TIME_TAG,
                DROWNED_CONVERSION_TIME,
            ),
        }
    }

    #[cfg(test)]
    pub(crate) const fn drowning_tracker(&self) -> &ConversionTracker {
        &self.drowning_tracker
    }

    /// Vanilla `registerGoals` before `addBehaviourGoals`.
    pub(crate) fn register_goals(mob_base: &MobBase, turtle_egg_sounds: RemoveBlockSounds) {
        let mut goals = mob_base.goal_selector().lock();
        goals.add_goal(
            ATTACK_TURTLE_EGG_PRIORITY,
            RemoveBlockGoal::new(
                TURTLE_EGG,
                1.0,
                TURTLE_EGG_VERTICAL_SEARCH_RANGE,
                TURTLE_EGG_ACCEPTED_DISTANCE,
                turtle_egg_sounds,
            ),
        );
        goals.add_goal(
            LOOK_PRIORITY,
            LookAtPlayerGoal::new(LOOK_AT_PLAYER_DISTANCE),
        );
        goals.add_goal(LOOK_PRIORITY, RandomLookAroundGoal::new());
    }

    /// Vanilla `addBehaviourGoals`, which drowned replace.
    pub(crate) fn add_behaviour_goals(mob_base: &MobBase) {
        {
            let mut goals = mob_base.goal_selector().lock();
            goals.add_goal(
                SPEAR_USE_PRIORITY,
                SpearUseGoal::new(
                    1.0,
                    1.0,
                    SPEAR_APPROACH_DISTANCE,
                    SPEAR_TARGET_IN_RANGE_RADIUS,
                ),
            );
            goals.add_goal(ATTACK_PRIORITY, ZombieAttackGoal::new(1.0, false));
            goals.add_goal(
                MOVE_THROUGH_VILLAGE_PRIORITY,
                MoveThroughVillageGoal::new(
                    1.0,
                    true,
                    MOVE_THROUGH_VILLAGE_DISTANCE_TO_POI,
                    |mob| mob.as_zombie().is_some_and(Zombie::can_break_doors),
                ),
            );
            goals.add_goal(STROLL_PRIORITY, WaterAvoidingRandomStrollGoal::new(1.0));
        }

        let mut targets = mob_base.target_selector().lock();
        targets.add_goal(
            1,
            HurtByTargetGoal::new()
                .set_alert_others([<ZombifiedPiglinEntity as DowncastType>::TYPE_KEY]),
        );
        targets.add_goal(
            2,
            NearestAttackableTargetGoal::new_for_players(true, |_, _| true),
        );
        // Vanilla `AbstractVillager`; every Steel merchant is one.
        targets.add_goal(
            3,
            NearestAttackableTargetGoal::new(false, |target, _| target.as_merchant().is_some()),
        );
        targets.add_goal(
            3,
            NearestAttackableTargetGoal::new(true, |target, _| {
                target.entity_type() == &vanilla_entities::IRON_GOLEM
            }),
        );
        targets.add_goal(
            5,
            NearestAttackableTargetGoal::new_with_interval(
                TURTLE_TARGET_INTERVAL,
                true,
                false,
                |target, _| TurtleEntity::is_baby_on_land(target),
            ),
        );
    }
}

/// Vanilla `Zombie`. Concrete zombies keep a [`ZombieBase`] and the generated zombie
/// data layer, then delegate their entity hooks to the `zombie_` methods here.
pub trait Zombie: Monster {
    /// The shared zombie state.
    fn zombie_base(&self) -> &ZombieBase;

    /// Runs `f` on this zombie's synced zombie data layer.
    fn with_zombie_data(&self, f: &mut dyn FnMut(&mut ZombieEntityData));

    /// Vanilla `convertsInWater`.
    fn converts_in_water(&self) -> bool {
        true
    }

    /// Vanilla `convertsToWhenDrowning`.
    fn converts_to_when_drowning(&self) -> EntityTypeRef {
        &vanilla_entities::DROWNED
    }

    /// Vanilla `getConversionSound`, a level event.
    fn zombie_conversion_sound(&self) -> i32 {
        level_events::SOUND_ZOMBIE_TO_DROWNED
    }

    /// Whether reinforcements may appear in liquid.
    fn can_spawn_in_liquids(&self) -> bool {
        false
    }

    /// The swim sound; drowned have their own.
    fn zombie_swim_sound(&self) -> SoundEventRef {
        self.swim_sound_monster()
    }

    /// Runs at the start of `tick`, before the living tick (subclass code that vanilla
    /// runs ahead of `super.tick()`).
    fn zombie_pre_tick(&self) {}

    /// Vanilla `randomizeReinforcementsChance`: the base chance to call reinforcements.
    fn reinforcements_chance(&self) -> f64 {
        rand::random::<f64>() * MAX_REINFORCEMENT_CHANCE_BASE
    }

    /// Vanilla `Monster.isPreventingPlayerRest`, which neutral zombies narrow.
    fn zombie_prevents_player_rest(&self, _level: &World, _player: &Player) -> bool {
        true
    }

    /// Saves what a zombie kind adds after [`Self::save_zombie`].
    fn save_zombie_extra(&self, _nbt: &mut NbtCompound) {}

    /// Loads what [`Self::save_zombie_extra`] saves.
    fn load_zombie_extra(&self, _nbt: BorrowedNbtCompoundView<'_, '_>) {}

    /// Whether this zombie breaks wooden doors in its way.
    fn can_break_doors(&self) -> bool {
        *self.zombie_base().can_break_doors.lock()
    }

    /// Vanilla `setCanBreakDoors`: only ground navigators break doors, and only while
    /// the [`BreakDoorGoal`] runs.
    fn set_can_break_doors(&self, can_break_doors: bool) {
        let base = self.zombie_base();
        let navigates_ground = self
            .mob_base()
            .navigation()
            .lock()
            .navigation_type()
            .can_navigate_ground();
        let mut current = base.can_break_doors.lock();
        if !navigates_ground {
            if *current {
                *current = false;
                drop(current);
                self.remove_break_door_goal();
            }
            return;
        }
        if *current == can_break_doors {
            return;
        }
        *current = can_break_doors;
        drop(current);
        self.mob_base()
            .navigation()
            .lock()
            .set_can_open_doors(can_break_doors);
        if can_break_doors {
            let id = self.mob_base().goal_selector().lock().add_goal(
                BREAK_DOOR_PRIORITY,
                BreakDoorGoal::new(door_breaking_difficulty),
            );
            *base.break_door_goal.lock() = Some(id);
        } else {
            self.remove_break_door_goal();
        }
    }

    #[doc(hidden)]
    fn remove_break_door_goal(&self) {
        let id = self.zombie_base().break_door_goal.lock().take();
        let (Some(id), Some(mob)) = (id, self.as_pathfinder_mob()) else {
            return;
        };
        self.mob_base().goal_selector().lock().remove_goal(mob, id);
    }

    /// Whether this zombie is a baby (synced).
    fn is_zombie_baby(&self) -> bool {
        let mut baby = false;
        self.with_zombie_data(&mut |data| baby = *data.baby.get());
        baby
    }

    /// Vanilla `setBaby`: babies are small and get a speed bonus.
    fn set_zombie_baby(&self, baby: bool) {
        self.with_zombie_data(&mut |data| data.baby.set(baby));
        if self.level().is_some() {
            let mut attributes = self.attributes().lock();
            attributes.remove_modifier(vanilla_attributes::MOVEMENT_SPEED, &SPEED_MODIFIER_BABY_ID);
            if baby {
                attributes.add_modifier(
                    vanilla_attributes::MOVEMENT_SPEED,
                    AttributeModifier {
                        id: SPEED_MODIFIER_BABY_ID,
                        amount: BABY_SPEED_BONUS,
                        operation: AttributeModifierOperation::AddMultipliedBase,
                    },
                    false,
                );
            }
        }
        self.refresh_dimensions();
    }

    /// Vanilla `isUnderWaterConverting`.
    fn is_under_water_converting(&self) -> bool {
        let mut converting = false;
        self.with_zombie_data(&mut |data| converting = *data.drowned_conversion.get());
        converting
    }

    /// Vanilla `handleAttributes`: rolls the reinforcement chance, the spawn bonuses
    /// and, rarely, the leader bonus.
    fn handle_attributes(&self, difficulty_modifier: f32, spawn_reason: EntitySpawnReason) {
        let difficulty_modifier = f64::from(difficulty_modifier);
        {
            let mut attributes = self.attributes().lock();
            attributes.set_base_value(
                vanilla_attributes::SPAWN_REINFORCEMENTS,
                self.reinforcements_chance(),
            );
            attributes.set_modifier(
                vanilla_attributes::KNOCKBACK_RESISTANCE,
                AttributeModifier {
                    id: RANDOM_SPAWN_BONUS_ID,
                    amount: rand::random::<f64>() * KNOCKBACK_RESISTANCE_BONUS,
                    operation: AttributeModifierOperation::AddValue,
                },
                true,
            );
            let follow_range_modifier =
                rand::random::<f64>() * FOLLOW_RANGE_BONUS_SCALE * difficulty_modifier;
            if follow_range_modifier > 1.0 {
                attributes.set_modifier(
                    vanilla_attributes::FOLLOW_RANGE,
                    AttributeModifier {
                        id: ZOMBIE_RANDOM_SPAWN_BONUS_ID,
                        amount: follow_range_modifier,
                        operation: AttributeModifierOperation::AddMultipliedTotal,
                    },
                    true,
                );
            }
        }

        if f64::from(rand::random::<f32>()) >= difficulty_modifier * f64::from(ZOMBIE_LEADER_CHANCE)
        {
            return;
        }
        {
            let mut attributes = self.attributes().lock();
            attributes.set_modifier(
                vanilla_attributes::SPAWN_REINFORCEMENTS,
                AttributeModifier {
                    id: LEADER_ZOMBIE_BONUS_ID,
                    amount: rand::random::<f64>() * LEADER_REINFORCEMENT_SPAN
                        + LEADER_REINFORCEMENT_MIN,
                    operation: AttributeModifierOperation::AddValue,
                },
                true,
            );
            attributes.set_modifier(
                vanilla_attributes::MAX_HEALTH,
                AttributeModifier {
                    id: LEADER_ZOMBIE_BONUS_ID,
                    amount: rand::random::<f64>() * LEADER_HEALTH_SPAN + LEADER_HEALTH_MIN,
                    operation: AttributeModifierOperation::AddMultipliedTotal,
                },
                true,
            );
        }
        if !matches!(
            spawn_reason,
            EntitySpawnReason::Conversion
                | EntitySpawnReason::Load
                | EntitySpawnReason::DimensionTravel
        ) {
            self.set_health(self.get_max_health());
        }
        self.set_can_break_doors(true);
    }

    /// Vanilla `Zombie.tick`'s drowning check, after the living tick.
    fn tick_zombie_conversion(&self)
    where
        Self: Sized,
    {
        if self.converts_in_water() {
            self.zombie_base().drowning_tracker.tick(self);
        }
    }

    /// The zombie part of `aiStep`: the used item, then the monster step.
    fn zombie_ai_step(&self, entity: &SharedEntity) -> Option<MoveResult>
    where
        Self: Sized,
    {
        // Vanilla `LivingEntity.tick` updates the used item; Steel mobs opt in.
        mob_item_use::tick_using_item(self, entity);
        self.monster_ai_step(entity)
    }

    /// Vanilla `getBaseExperienceReward`, which multiplies a baby's reward each call.
    fn zombie_base_experience_reward(&self) -> i32 {
        if self.is_zombie_baby() {
            self.set_xp_reward((f64::from(self.xp_reward()) * BABY_XP_MULTIPLIER) as i32);
        }
        self.base_experience_reward_mob()
    }

    /// Vanilla `Zombie.hurtServer`: on hard, a hurt zombie may call a reinforcement
    /// against its target or attacker.
    fn hurt_server_zombie(&self, world: &World, source: &DamageSource, amount: f32) -> bool
    where
        Self: Sized,
    {
        if !self.default_hurt_server(world, source, amount) {
            return false;
        }
        let target = self.target().or_else(|| {
            source
                .causing_entity()
                .filter(|entity| entity.as_living_entity().is_some())
                .cloned()
        });
        let Some(target) = target else {
            return true;
        };
        let chance = self
            .attributes()
            .lock()
            .get_value(vanilla_attributes::SPAWN_REINFORCEMENTS)
            .unwrap_or(0.0);
        if world.difficulty() == Difficulty::Hard
            && f64::from(rand::random::<f32>()) < chance
            && world.is_spawning_monsters()
            && let Some(world) = self.level()
        {
            reinforcement::try_call_reinforcement(self, &world, &target);
        }
        true
    }

    /// Vanilla `Zombie.doHurtTarget`: a burning, empty-handed zombie may set its target
    /// on fire.
    fn do_hurt_target_zombie(
        &self,
        entity: &SharedEntity,
        world: &World,
        target: &SharedEntity,
    ) -> bool
    where
        Self: Sized,
    {
        let result = do_hurt_target_default(self, entity, world, target);
        if !result {
            return false;
        }
        let difficulty = world
            .get_current_difficulty_at(self.block_position())
            .effective_difficulty();
        if self.equipment_in_slot(EquipmentSlot::MainHand).is_empty()
            && self.is_on_fire()
            && rand::random::<f32>() < difficulty * FIRE_ATTACK_CHANCE_PER_DIFFICULTY
        {
            let seconds = FIRE_SECONDS_PER_DIFFICULTY * difficulty as i32;
            target.ignite_for_ticks(seconds * TICKS_PER_SECOND);
        }
        true
    }

    /// Vanilla `Zombie.canHoldItem`: a baby riding something leaves eggs alone.
    fn zombie_can_hold_item(&self, item_stack: &ItemStack) -> bool {
        let baby_passenger_egg = REGISTRY.items.is_in_tag(item_stack.item(), &ItemTag::EGGS)
            && self.is_zombie_baby()
            && self.is_passenger();
        !baby_passenger_egg
    }

    /// Vanilla `Zombie.wantsToPickUp`: never glow ink sacs.
    fn zombie_wants_to_pick_up(&self, item_stack: &ItemStack) -> bool {
        !item_stack.is(&vanilla_items::GLOW_INK_SAC) && self.zombie_can_hold_item(item_stack)
    }

    /// Vanilla `Zombie.onOffspringSpawnedFromEgg`: a spawn-egg baby may pick up loot.
    fn zombie_on_offspring_spawned_from_egg(&self, _spawner: &Player, offspring: &SharedEntity) {
        let (Some(world), Some(offspring)) = (self.level(), offspring.as_mob()) else {
            return;
        };
        let difficulty_modifier = world
            .get_current_difficulty_at(offspring.block_position())
            .special_multiplier();
        offspring.set_can_pick_up_loot(
            rand::random::<f32>() < PICK_UP_LOOT_CHANCE * difficulty_modifier,
        );
    }

    /// Vanilla `Zombie.populateDefaultEquipmentSlots`: armor, then rarely an iron
    /// sword, spear or shovel.
    fn populate_zombie_equipment_slots(&self, difficulty: DifficultyInstance)
    where
        Self: Sized,
    {
        populate_default_equipment_slots_default(self, difficulty);
        let hard = self
            .level()
            .is_some_and(|world| world.difficulty() == Difficulty::Hard);
        let chance = if hard {
            HARD_WEAPON_CHANCE
        } else {
            WEAPON_CHANCE
        };
        if rand::random::<f32>() >= chance {
            return;
        }
        let weapon = match rand::random_range(0..WEAPON_ROLL_BOUND) {
            0 => &vanilla_items::IRON_SWORD,
            1 => &vanilla_items::IRON_SPEAR,
            _ => &vanilla_items::IRON_SHOVEL,
        };
        self.living_base()
            .equipment()
            .lock()
            .set(EquipmentSlot::MainHand, ItemStack::new(weapon));
    }

    /// Vanilla `Zombie.finalizeSpawn`.
    fn finalize_spawn_zombie(
        &self,
        level: &dyn ServerLevelAccessor,
        difficulty: DifficultyInstance,
        spawn_reason: EntitySpawnReason,
        group_data: Option<SpawnGroupData>,
    ) -> Option<SpawnGroupData>
    where
        Self: Sized,
    {
        let group_data = self.finalize_spawn_mob_base(level, difficulty, spawn_reason, group_data);
        let difficulty_modifier = difficulty.special_multiplier();
        if spawn_reason != EntitySpawnReason::Conversion {
            self.set_can_pick_up_loot(
                rand::random::<f32>() < PICK_UP_LOOT_CHANCE * difficulty_modifier,
            );
        }
        let group_data = group_data.or_else(|| {
            Some(SpawnGroupData::Zombie(ZombieGroupData {
                is_baby: rand::random::<f32>() < BABY_CHANCE,
                can_spawn_jockey: true,
            }))
        });
        if let Some(SpawnGroupData::Zombie(zombie_data)) = group_data {
            if zombie_data.is_baby {
                self.set_baby(true);
                if zombie_data.can_spawn_jockey {
                    self.try_mount_chicken(level, difficulty);
                }
            }
            self.set_can_break_doors(
                rand::random::<f32>() < difficulty_modifier * BREAK_DOOR_CHANCE,
            );
            if spawn_reason != EntitySpawnReason::Conversion {
                self.populate_default_equipment_slots(difficulty);
                self.populate_default_equipment_enchantments(difficulty);
            }
        }

        if self.equipment_in_slot(EquipmentSlot::Head).is_empty()
            && special_dates::is_halloween()
            && rand::random::<f32>() < HALLOWEEN_HEAD_CHANCE
        {
            let head = if rand::random::<f32>() < HALLOWEEN_JACK_O_LANTERN_CHANCE {
                &vanilla_items::JACK_O_LANTERN
            } else {
                &vanilla_items::CARVED_PUMPKIN
            };
            self.living_base()
                .equipment()
                .lock()
                .set(EquipmentSlot::Head, ItemStack::new(head));
            self.set_equipment_drop_chance(EquipmentSlot::Head, 0.0);
        }

        self.handle_attributes(difficulty_modifier, spawn_reason);
        group_data
    }

    /// The chicken-jockey part of vanilla `finalizeSpawn`: a baby rides a nearby
    /// unridden chicken, or a new one.
    fn try_mount_chicken(&self, level: &dyn ServerLevelAccessor, difficulty: DifficultyInstance)
    where
        Self: Sized,
    {
        let world = level.get_level();
        let rides_nearby_chicken = f64::from(rand::random::<f32>()) < JOCKEY_CHANCE;
        if rides_nearby_chicken {
            let area = self.bounding_box().inflate_xyz(
                JOCKEY_SEARCH_HORIZONTAL,
                JOCKEY_SEARCH_VERTICAL,
                JOCKEY_SEARCH_HORIZONTAL,
            );
            let chickens = world.get_entities_in_aabb_matching(&area, |entity| {
                entity.downcast_ref::<ChickenEntity>().is_some() && !entity.is_vehicle()
            });
            if let Some(chicken) = chickens.first() {
                if let Some(chicken_entity) = chicken.downcast_ref::<ChickenEntity>() {
                    chicken_entity.set_chicken_jockey(true);
                }
                let _ = self.start_riding(chicken);
            }
            return;
        }
        if f64::from(rand::random::<f32>()) >= JOCKEY_CHANCE {
            return;
        }
        let Some(chicken) = ENTITIES.create(
            &vanilla_entities::CHICKEN,
            self.position(),
            Arc::downgrade(&world),
        ) else {
            return;
        };
        chicken.set_rotation((self.rotation().0, 0.0));
        if let Some(mob) = chicken.as_mob() {
            let _ = mob.finalize_spawn(level, difficulty, EntitySpawnReason::Jockey, None);
        }
        if let Some(chicken_entity) = chicken.downcast_ref::<ChickenEntity>() {
            chicken_entity.set_chicken_jockey(true);
        }
        let _ = self.start_riding(&chicken);
        let _ = level.add_fresh_entity_with_passengers(chicken);
    }

    /// Vanilla `Zombie.killedEntity`: on hard, and half the time on normal, a killed
    /// villager becomes a zombie villager instead of dying. Returns whether the victim
    /// perished (and drops its loot).
    fn zombie_killed_entity(&self, world: &World, entity: &dyn LivingEntity) -> bool
    where
        Self: Sized,
    {
        let difficulty = world.difficulty();
        if !matches!(difficulty, Difficulty::Normal | Difficulty::Hard) {
            return true;
        }
        let Some(villager) = entity
            .as_entity_event_source()
            .downcast_ref::<VillagerEntity>()
        else {
            return true;
        };
        if difficulty != Difficulty::Hard && rand::random::<bool>() {
            return true;
        }
        !ZombieVillagerEntity::convert_villager(self, villager)
    }

    /// Saves the mob data, `IsBaby`, `CanBreakDoors` and the drowning timers.
    fn save_zombie(&self, nbt: &mut NbtCompound)
    where
        Self: Sized,
    {
        self.save_mob(nbt);
        nbt.insert(IS_BABY_TAG, self.is_zombie_baby());
        nbt.insert(CAN_BREAK_DOORS_TAG, self.can_break_doors());
        self.zombie_base().drowning_tracker.save(self, nbt);
    }

    /// Loads what [`Self::save_zombie`] saves.
    fn load_zombie(&self, nbt: BorrowedNbtCompoundView<'_, '_>)
    where
        Self: Sized,
    {
        self.load_mob(nbt);
        self.set_baby(nbt.byte(IS_BABY_TAG).is_some_and(|value| value != 0));
        self.set_can_break_doors(
            nbt.byte(CAN_BREAK_DOORS_TAG)
                .is_some_and(|value| value != 0),
        );
        self.zombie_base().drowning_tracker.load(self, nbt);
    }
}

impl<T: Zombie> ConversionSubject for T {
    fn is_converting(&self) -> bool {
        self.is_under_water_converting()
    }

    fn set_converting(&self, converting: bool) {
        self.with_zombie_data(&mut |data| data.drowned_conversion.set(converting));
    }

    fn is_afflicted(&self) -> bool {
        self.is_eye_in_water()
    }

    fn converts_to(&self) -> EntityTypeRef {
        self.converts_to_when_drowning()
    }

    fn conversion_sound(&self) -> i32 {
        self.zombie_conversion_sound()
    }

    /// Vanilla rolls the converted zombie's attributes again as a conversion.
    fn after_conversion(&self, converted: &dyn Mob, world: &World) {
        let Some(zombie) = converted.as_zombie() else {
            return;
        };
        let difficulty = world.get_current_difficulty_at(converted.block_position());
        zombie.handle_attributes(
            difficulty.special_multiplier(),
            EntitySpawnReason::Conversion,
        );
    }
}
