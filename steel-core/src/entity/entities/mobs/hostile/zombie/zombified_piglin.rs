//! Vanilla `ZombifiedPiglin`: a neutral Nether zombie that, once angered, rallies its kind.

use std::sync::Weak;

use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_macros::entity_behavior;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::entity_type::{EntityAttachments, EntityDimensions, EntityTypeRef};
use steel_registry::item_stack::ItemStack;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_entity_data::ZombifiedPiglinEntityData;
use steel_registry::{sound_events, vanilla_attributes, vanilla_blocks, vanilla_items};
use steel_utils::locks::SyncMutex;
use steel_utils::random::RandomSource;
use steel_utils::types::Difficulty;
use steel_utils::{BlockPos, DowncastType, DowncastTypeKey, Identifier, WorldAabb};

use super::{goals, zombie_dimensions};
use crate::entity::ai::goal::{
    HurtByTargetGoal, NearestAttackableTargetGoal, ResetUniversalAngerTargetGoal, SpearUseGoal,
    WaterAvoidingRandomStrollGoal, ZombieAttackGoal,
};
use crate::entity::ai::path::PathType;
use crate::entity::attribute::{AttributeModifier, AttributeModifierOperation};
use crate::entity::damage::DamageSource;
use crate::entity::zombie::{
    BABY_HEIGHT, BABY_VEHICLE_ATTACHMENTS, BABY_WIDTH, ZombieBase, zombie_entity,
};
use crate::entity::{
    Entity, EntityBase, EntityBaseLoad, EntityPose, EntitySpawnReason, LivingEntity as _,
    LivingEntityBase, Mob, MobBase, Monster, NeutralMob, PersistentAnger, SharedEntity,
    SpawnGroupData, SpawnRule, Zombie,
};
use crate::inventory::equipment::EquipmentSlot;
use crate::player::Player;
use crate::world::{DifficultyInstance, ServerLevelAccessor, World};

const BABY_EYE_HEIGHT: f32 = 0.78;
const BABY_DIMENSIONS: EntityDimensions = EntityDimensions::new_with_attachments(
    BABY_WIDTH,
    BABY_HEIGHT,
    BABY_EYE_HEIGHT,
    EntityAttachments::new(&[], &BABY_VEHICLE_ATTACHMENTS, &[], &[]),
);
/// Vanilla `SPEED_MODIFIER_ATTACKING`: angry adults move faster.
const SPEED_MODIFIER_ATTACKING_ID: Identifier = Identifier::vanilla_static("attacking");
const SPEED_MODIFIER_ATTACKING: f64 = 0.05;
const TICKS_PER_SECOND: i32 = 20;
/// Vanilla `FIRST_ANGER_SOUND_DELAY`: zero to one second.
const FIRST_ANGER_SOUND_DELAY_MAX: i32 = TICKS_PER_SECOND;
/// Vanilla `PERSISTENT_ANGER_TIME`: twenty to thirty-nine seconds.
const PERSISTENT_ANGER_MIN: i64 = 20 * 20;
const PERSISTENT_ANGER_MAX: i64 = 39 * 20;
/// Vanilla `ALERT_INTERVAL`: four to six seconds.
const ALERT_INTERVAL_MIN: i32 = 4 * TICKS_PER_SECOND;
const ALERT_INTERVAL_MAX: i32 = 6 * TICKS_PER_SECOND;
/// Vanilla `ALERT_RANGE_Y`.
const ALERT_RANGE_Y: f64 = 10.0;
/// Vanilla `playAngerSound`: twice as loud, nearly twice as high.
const ANGER_SOUND_VOLUME_SCALE: f32 = 2.0;
const ANGER_SOUND_PITCH_SCALE: f32 = 1.8;
/// Vanilla `populateDefaultEquipmentSlots`: one in twenty carries a golden spear.
const GOLDEN_SPEAR_ROLL: i32 = 20;
const LAVA_MALUS: f32 = 8.0;
/// Vanilla `addBehaviourGoals`.
const SPEAR_USE_PRIORITY: i32 = 1;
const ATTACK_PRIORITY: i32 = 2;
const STROLL_PRIORITY: i32 = 7;
const SPEAR_APPROACH_DISTANCE: f32 = 10.0;
const SPEAR_TARGET_IN_RANGE_RADIUS: f32 = 2.0;
const ANGER_TARGET_INTERVAL: i32 = 10;

/// The zombified piglin's own timers.
#[derive(Default)]
struct AngerTimers {
    play_first_anger_sound_in: i32,
    ticks_until_next_alert: i32,
}

/// Vanilla `ZombifiedPiglin`.
#[entity_behavior(class = "ZombifiedPiglin", spawn_rule)]
pub struct ZombifiedPiglinEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    zombie_base: ZombieBase,
    entity_data: SyncMutex<ZombifiedPiglinEntityData>,
    persistent_anger: SyncMutex<PersistentAnger>,
    timers: SyncMutex<AngerTimers>,
}

// SAFETY: The owner-scoped type key uniquely identifies ZombifiedPiglinEntity.
unsafe impl DowncastType for ZombifiedPiglinEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/zombified_piglin");
}

impl ZombifiedPiglinEntity {
    pub(crate) const SPAWN_RULE: SpawnRule = Self::check_zombified_piglin_spawn_rules;

    /// Creates a new zombified piglin.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Loads a saved zombified piglin.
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
        mob_base
            .pathfinding_malus()
            .lock()
            .set(PathType::Lava, LAVA_MALUS);
        let mut entity_data = ZombifiedPiglinEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);
        ZombieBase::register_goals(&mob_base, goals::TURTLE_EGG_SOUNDS);
        Self::add_behaviour_goals(&mob_base);

        let piglin = Self {
            base,
            entity_type,
            living_base,
            mob_base,
            zombie_base: ZombieBase::new(),
            entity_data: SyncMutex::new(entity_data),
            persistent_anger: SyncMutex::new(PersistentAnger::new()),
            timers: SyncMutex::new(AngerTimers::default()),
        };
        piglin.set_xp_reward(piglin.default_xp_reward_monster());
        piglin
    }

    /// Vanilla `addBehaviourGoals`: no village walks or door breaking, and only angered
    /// players are hunted.
    fn add_behaviour_goals(mob_base: &MobBase) {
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
            goals.add_goal(STROLL_PRIORITY, WaterAvoidingRandomStrollGoal::new(1.0));
        }
        let mut targets = mob_base.target_selector().lock();
        targets.add_goal(1, HurtByTargetGoal::new().set_alert_others([]));
        targets.add_goal(
            2,
            NearestAttackableTargetGoal::new_for_players_with_targeter_selector(
                ANGER_TARGET_INTERVAL,
                true,
                false,
                |target, world, piglin| {
                    piglin
                        .and_then(Entity::as_neutral_mob)
                        .is_some_and(|piglin| piglin.is_angry_at(target, world))
                },
            ),
        );
        targets.add_goal(3, ResetUniversalAngerTargetGoal::new(true));
    }

    /// Vanilla `checkZombifiedPiglinSpawnRules`: anywhere outside peaceful but nether wart.
    fn check_zombified_piglin_spawn_rules(
        _entity_type: EntityTypeRef,
        level: &dyn ServerLevelAccessor,
        _spawn_reason: EntitySpawnReason,
        pos: BlockPos,
        _random: &mut RandomSource,
    ) -> bool {
        level.get_level().difficulty() != Difficulty::Peaceful
            && level.get_block_state(pos.below()).get_block() != &vanilla_blocks::NETHER_WART_BLOCK
    }

    /// Vanilla `customServerAiStep`: speeds up while angry, then cools down and rallies.
    fn custom_server_ai_step_piglin(&self, world: &World) {
        let angry = self.is_angry();
        {
            let mut attributes = self.attributes().lock();
            let has_modifier = attributes.has_modifier(
                vanilla_attributes::MOVEMENT_SPEED,
                &SPEED_MODIFIER_ATTACKING_ID,
            );
            if angry && !self.is_baby() && !has_modifier {
                attributes.add_modifier(
                    vanilla_attributes::MOVEMENT_SPEED,
                    AttributeModifier {
                        id: SPEED_MODIFIER_ATTACKING_ID,
                        amount: SPEED_MODIFIER_ATTACKING,
                        operation: AttributeModifierOperation::AddValue,
                    },
                    false,
                );
            } else if !angry && has_modifier {
                attributes.remove_modifier(
                    vanilla_attributes::MOVEMENT_SPEED,
                    &SPEED_MODIFIER_ATTACKING_ID,
                );
            }
        }
        if angry {
            self.maybe_play_first_anger_sound();
        }
        self.update_persistent_anger(world, true);
        if self.target().is_some() {
            self.maybe_alert_others(world);
        }
    }

    fn maybe_play_first_anger_sound(&self) {
        let play_now = {
            let mut timers = self.timers.lock();
            if timers.play_first_anger_sound_in <= 0 {
                return;
            }
            timers.play_first_anger_sound_in -= 1;
            timers.play_first_anger_sound_in == 0
        };
        if play_now {
            self.play_anger_sound();
        }
    }

    fn maybe_alert_others(&self, world: &World) {
        let alert_now = {
            let mut timers = self.timers.lock();
            if timers.ticks_until_next_alert > 0 {
                timers.ticks_until_next_alert -= 1;
                return;
            }
            timers.ticks_until_next_alert =
                rand::random_range(ALERT_INTERVAL_MIN..=ALERT_INTERVAL_MAX);
            true
        };
        if alert_now
            && let Some(target) = self.target()
            && self.has_line_of_sight_cached(target.as_ref())
        {
            self.alert_others(world, &target);
        }
    }

    /// Vanilla `alertOthers`: idle zombified piglins in range take on the target.
    fn alert_others(&self, world: &World, target: &SharedEntity) {
        let within = self
            .attributes()
            .lock()
            .get_value(vanilla_attributes::FOLLOW_RANGE)
            .unwrap_or_default();
        let position = self.position();
        let search = WorldAabb::new(
            position.x,
            position.y,
            position.z,
            position.x + 1.0,
            position.y + 1.0,
            position.z + 1.0,
        )
        .inflate_xyz(within, ALERT_RANGE_Y, within);
        let id = self.id();
        for other in world.get_entities_of_class_matching(&search, |entity| {
            entity.downcast_type_key() == Self::TYPE_KEY && !entity.is_spectator()
        }) {
            if other.id() == id {
                continue;
            }
            let Some(mob) = other.as_mob() else {
                continue;
            };
            if mob.target().is_none() && !mob.is_allied_to(target.as_ref()) {
                let _ = mob.set_target(Some(target));
            }
        }
    }

    fn play_anger_sound(&self) {
        self.play_sound(
            &sound_events::ENTITY_ZOMBIFIED_PIGLIN_ANGRY,
            self.sound_volume() * ANGER_SOUND_VOLUME_SCALE,
            self.voice_pitch() * ANGER_SOUND_PITCH_SCALE,
        );
    }

    /// Vanilla `populateDefaultEquipmentSlots`: a golden sword, or rarely a golden spear.
    pub(crate) fn populate_golden_weapon(&self) {
        let weapon = if rand::random_range(0..GOLDEN_SPEAR_ROLL) == 0 {
            &vanilla_items::GOLDEN_SPEAR
        } else {
            &vanilla_items::GOLDEN_SWORD
        };
        self.living_base()
            .equipment()
            .lock()
            .set(EquipmentSlot::MainHand, ItemStack::new(weapon));
    }
}

#[cfg(test)]
impl ZombifiedPiglinEntity {
    /// Rallies the others at `target` right away.
    pub(crate) fn alert_others_for_test(&self, world: &World, target: &SharedEntity) {
        self.alert_others(world, target);
    }
}

impl NeutralMob for ZombifiedPiglinEntity {
    fn persistent_anger(&self) -> &SyncMutex<PersistentAnger> {
        &self.persistent_anger
    }

    fn start_persistent_anger_timer(&self) {
        self.set_time_to_remain_angry(rand::random_range(
            PERSISTENT_ANGER_MIN..=PERSISTENT_ANGER_MAX,
        ));
    }
}

zombie_entity! {
    ZombifiedPiglinEntity;
    entity {
        fn dimensions_for_pose(&self, _pose: EntityPose) -> EntityDimensions {
            zombie_dimensions(self, BABY_DIMENSIONS)
        }

        fn as_neutral_mob(&self) -> Option<&dyn NeutralMob> {
            Some(self)
        }
    }
    living {
        fn hurt_sound(&self, _source: &DamageSource) -> Option<SoundEventRef> {
            Some(&sound_events::ENTITY_ZOMBIFIED_PIGLIN_HURT)
        }

        fn death_sound(&self) -> Option<SoundEventRef> {
            Some(&sound_events::ENTITY_ZOMBIFIED_PIGLIN_DEATH)
        }
    }
    mob {
        fn ambient_sound(&self) -> Option<SoundEventRef> {
            Some(if self.is_angry() {
                &sound_events::ENTITY_ZOMBIFIED_PIGLIN_ANGRY
            } else {
                &sound_events::ENTITY_ZOMBIFIED_PIGLIN_AMBIENT
            })
        }

        fn custom_server_ai_step(&self, _entity: &SharedEntity) {
            if let Some(world) = self.level() {
                self.custom_server_ai_step_piglin(&world);
            }
        }

        /// Vanilla `setTarget`: a first target starts the anger sound and alert timers.
        fn set_target(&self, target: Option<&SharedEntity>) -> bool {
            if self.target().is_none() && target.is_some() {
                let mut timers = self.timers.lock();
                timers.play_first_anger_sound_in = rand::random_range(0..=FIRST_ANGER_SOUND_DELAY_MAX);
                timers.ticks_until_next_alert = rand::random_range(ALERT_INTERVAL_MIN..=ALERT_INTERVAL_MAX);
            }
            self.mob_base()
                .set_target(target, |target| self.is_valid_target(target))
        }

        fn finalize_spawn(
            &self,
            level: &dyn ServerLevelAccessor,
            difficulty: DifficultyInstance,
            spawn_reason: EntitySpawnReason,
            group_data: Option<SpawnGroupData>,
        ) -> Option<SpawnGroupData> {
            self.finalize_spawn_zombie(level, difficulty, spawn_reason, group_data)
        }
    }
    zombie {
        fn converts_in_water(&self) -> bool {
            false
        }

        /// Vanilla `randomizeReinforcementsChance`: it never calls reinforcements.
        fn reinforcements_chance(&self) -> f64 {
            0.0
        }

        fn populate_zombie_equipment_slots(&self, _difficulty: DifficultyInstance) {
            self.populate_golden_weapon();
        }

        /// Vanilla `wantsToPickUp`: anything it can hold.
        fn zombie_wants_to_pick_up(&self, item_stack: &ItemStack) -> bool {
            self.can_hold_item(item_stack)
        }

        fn save_zombie_extra(&self, nbt: &mut NbtCompound) {
            self.add_persistent_anger_save_data(nbt);
        }

        fn load_zombie_extra(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
            self.read_persistent_anger_save_data(nbt);
        }

        /// Vanilla `isPreventingPlayerRest`: only while angry at the player.
        fn zombie_prevents_player_rest(&self, level: &World, player: &Player) -> bool {
            self.is_angry_at(player, level)
        }
    }
}
