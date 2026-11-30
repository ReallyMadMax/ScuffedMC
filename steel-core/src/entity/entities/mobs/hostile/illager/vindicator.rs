//! Vanilla `Vindicator`: an axe illager that breaks doors in raids. One named Johnny
//! attacks anything.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak};

use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_macros::entity_behavior;
use steel_registry::entity_type::EntityTypeRef;
use steel_registry::item_stack::ItemStack;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_entity_data::VindicatorEntityData;
use steel_registry::{
    sound_events, vanilla_enchantment_providers, vanilla_entities, vanilla_items,
};
use steel_utils::locks::SyncMutex;
use steel_utils::nbt::NbtValueInput as _;
use steel_utils::text::DisplayResolutor;
use steel_utils::types::Difficulty;
use steel_utils::{DowncastType, DowncastTypeKey};
use text_components::TextComponent;

use super::{illager_can_attack, illager_considers_ally};
use crate::enchantment_helper;
use crate::entity::ai::goal::{
    AvoidEntityGoal, BreakDoorGoal, FloatGoal, Goal, GoalControls, HurtByTargetGoal,
    LookAtPlayerGoal, MeleeAttackGoal, NearestAttackableTargetGoal, RandomStrollGoal,
    reduced_tick_delay,
};
use crate::entity::raid::goals::{HoldGroundAttackGoal, RaiderOpenDoorGoal, register_raider_goals};
use crate::entity::raid::{num_groups, raider_entity};
use crate::entity::tamable_animal::runtime_random;
use crate::entity::{
    Entity, EntityBase, EntityBaseLoad, EntitySpawnReason, LivingEntity, LivingEntityBase,
    Mob as _, MobBase, Monster, PathfinderMob, Raider, RaiderBase, SharedEntity, SpawnRule,
};
use crate::inventory::equipment::EquipmentSlot;
use crate::world::{DifficultyInstance, ServerLevelAccessor, World};

/// Vanilla `TAG_JOHNNY`.
const TAG_JOHNNY: &str = "Johnny";
/// The custom name that makes a vindicator Johnny.
const JOHNNY_NAME: &str = "Johnny";
const AVOID_CREAKING_DISTANCE: f32 = 8.0;
const AVOID_CREAKING_WALK_SPEED: f64 = 1.0;
const AVOID_CREAKING_SPRINT_SPEED: f64 = 1.2;
const HOLD_GROUND_RADIUS: f32 = 10.0;
const MELEE_SPEED: f64 = 1.0;
const STROLL_SPEED: f64 = 0.6;
/// Vanilla `LookAtPlayerGoal(this, Player.class, 3.0F, 1.0F)` and `(Mob.class, 8.0F)`.
const LOOK_AT_PLAYER_DISTANCE: f64 = 3.0;
const LOOK_AT_PLAYER_PROBABILITY: f32 = 1.0;
const LOOK_AT_MOB_DISTANCE: f64 = 8.0;
const LOOK_AT_MOB_PROBABILITY: f32 = 0.02;
/// Vanilla `VindicatorBreakDoorGoal.canUse`: `nextInt(reducedTickDelay(10)) == 0`.
const BREAK_DOOR_CHECK_DELAY: i32 = 10;
/// Vanilla `VindicatorJohnnyAttackGoal`: `randomInterval` 0.
const JOHNNY_TARGET_INTERVAL: i32 = 0;

/// Vanilla `Vindicator.DOOR_BREAKING_PREDICATE`.
const fn can_break_doors_on(difficulty: Difficulty) -> bool {
    matches!(difficulty, Difficulty::Normal | Difficulty::Hard)
}

/// Vanilla `Vindicator`.
#[entity_behavior(class = "Vindicator", spawn_rule)]
pub struct VindicatorEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    raider_base: RaiderBase,
    entity_data: SyncMutex<VindicatorEntityData>,
    /// Vanilla `isJohnny`, shared with the Johnny target goal.
    johnny: Arc<AtomicBool>,
}

// SAFETY: The owner-scoped type key uniquely identifies VindicatorEntity.
unsafe impl DowncastType for VindicatorEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/vindicator");
}

impl VindicatorEntity {
    pub(crate) const SPAWN_RULE: SpawnRule = <Self as Monster>::check_monster_spawn_rules;

    /// Creates a new vindicator.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Loads a saved vindicator.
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
        let mut entity_data = VindicatorEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);
        let johnny = Arc::new(AtomicBool::new(false));
        register_raider_goals(&mob_base);
        {
            let mut goals = mob_base.goal_selector().lock();
            goals.add_goal(0, FloatGoal::new(&mob_base));
            goals.add_goal(
                1,
                AvoidEntityGoal::with_selector(
                    AVOID_CREAKING_DISTANCE,
                    AVOID_CREAKING_WALK_SPEED,
                    AVOID_CREAKING_SPRINT_SPEED,
                    |target, _| target.entity_type() == &vanilla_entities::CREAKING,
                ),
            );
            goals.add_goal(2, VindicatorBreakDoorGoal::new());
            goals.add_goal(3, RaiderOpenDoorGoal::new());
            goals.add_goal(4, HoldGroundAttackGoal::new(HOLD_GROUND_RADIUS));
            goals.add_goal(5, MeleeAttackGoal::new(MELEE_SPEED, false));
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
                NearestAttackableTargetGoal::new_for_players(true, |_, _| true),
            );
            // Vanilla `AbstractVillager`; every Steel merchant is one.
            targets.add_goal(
                3,
                NearestAttackableTargetGoal::new(true, |target, _| target.as_merchant().is_some()),
            );
            targets.add_goal(
                3,
                NearestAttackableTargetGoal::new(true, |target, _| {
                    target.entity_type() == &vanilla_entities::IRON_GOLEM
                }),
            );
            targets.add_goal(4, VindicatorJohnnyAttackGoal::new(Arc::clone(&johnny)));
        }
        {
            let mut goals = mob_base.goal_selector().lock();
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
        let vindicator = Self {
            base,
            entity_type,
            living_base,
            mob_base,
            raider_base: RaiderBase::new(),
            entity_data: SyncMutex::new(entity_data),
            johnny,
        };
        vindicator.set_xp_reward(vindicator.default_xp_reward_monster());
        vindicator
    }

    /// Vanilla `isJohnny`.
    #[must_use]
    pub fn is_johnny(&self) -> bool {
        self.johnny.load(Ordering::Relaxed)
    }

    /// Vanilla `applyRaidBuffs`: an iron axe, maybe sharpened.
    fn vindicator_raid_buffs(&self, world: &Arc<World>, wave: i32) {
        let mut axe = ItemStack::new(&vanilla_items::IRON_AXE);
        if let Some(raid) = self.current_raid()
            && rand::random::<f32>() <= raid.enchant_odds()
        {
            let provider = if wave > num_groups(Difficulty::Normal) {
                &vanilla_enchantment_providers::RAID_VINDICATOR_POST_WAVE_5
            } else {
                &vanilla_enchantment_providers::RAID_VINDICATOR
            };
            enchantment_helper::enchant_item_from_provider(
                &mut axe,
                provider,
                world.get_current_difficulty_at(self.block_position()),
                &mut runtime_random(),
            );
        }
        self.living_base
            .equipment()
            .lock()
            .set(EquipmentSlot::MainHand, axe);
    }
}

/// Vanilla `Vindicator.VindicatorBreakDoorGoal`: in a raid, on normal or hard, a
/// vindicator hacks through wooden doors.
struct VindicatorBreakDoorGoal {
    inner: BreakDoorGoal,
}

impl VindicatorBreakDoorGoal {
    const fn new() -> Self {
        Self {
            inner: BreakDoorGoal::new(can_break_doors_on),
        }
    }
}

impl Goal for VindicatorBreakDoorGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::MOVE
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        mob.as_raider().is_some_and(Raider::has_active_raid)
            && rand::random_range(0..reduced_tick_delay(BREAK_DOOR_CHECK_DELAY)) == 0
            && self.inner.can_use(mob)
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        mob.as_raider().is_some_and(Raider::has_active_raid) && self.inner.can_continue_to_use(mob)
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        self.inner.start(mob);
        mob.set_no_action_time(0);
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

/// Vanilla `Vindicator.VindicatorJohnnyAttackGoal`: Johnny targets any attackable living
/// entity it can see and reach.
struct VindicatorJohnnyAttackGoal {
    inner: NearestAttackableTargetGoal,
    johnny: Arc<AtomicBool>,
}

impl VindicatorJohnnyAttackGoal {
    fn new(johnny: Arc<AtomicBool>) -> Self {
        Self {
            inner: NearestAttackableTargetGoal::new_with_interval(
                JOHNNY_TARGET_INTERVAL,
                true,
                true,
                |target, _| target.attackable(),
            ),
            johnny,
        }
    }
}

impl Goal for VindicatorJohnnyAttackGoal {
    fn controls(&self) -> GoalControls {
        self.inner.controls()
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.johnny.load(Ordering::Relaxed) && self.inner.can_use(mob)
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        self.inner.can_continue_to_use(mob)
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        self.inner.start(mob);
        mob.set_no_action_time(0);
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        self.inner.stop(mob);
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, entity: &SharedEntity) {
        self.inner.tick(mob, entity);
    }
}

raider_entity! {
    VindicatorEntity;
    sounds {
        ambient: &sound_events::ENTITY_VINDICATOR_AMBIENT,
        hurt: &sound_events::ENTITY_VINDICATOR_HURT,
        death: &sound_events::ENTITY_VINDICATOR_DEATH,
    }
    raider {
        fn apply_raid_buffs(&self, world: &Arc<World>, wave: i32, _is_captain: bool) {
            self.vindicator_raid_buffs(world, wave);
        }

        fn celebrate_sound(&self) -> SoundEventRef {
            &sound_events::ENTITY_VINDICATOR_CELEBRATE
        }

        /// Vanilla `Vindicator.finalizeSpawn`: doors open to it, and an axe outside raids.
        fn raider_finalize_spawn_extra(
            &self,
            _level: &dyn ServerLevelAccessor,
            difficulty: DifficultyInstance,
            _spawn_reason: EntitySpawnReason,
        ) {
            self.mob_base.navigation().lock().set_can_open_doors(true);
            self.populate_default_equipment_slots(difficulty);
            self.populate_default_equipment_enchantments(difficulty);
        }

        fn save_raider_extra(&self, nbt: &mut NbtCompound) {
            if self.is_johnny() {
                nbt.insert(TAG_JOHNNY, true);
            }
        }

        fn load_raider_extra(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
            let johnny = nbt.byte_value(TAG_JOHNNY).is_some_and(|value| value != 0);
            self.johnny.store(johnny, Ordering::Relaxed);
        }
    }
    entity {
        fn considers_entity_as_ally(&self, other: &dyn Entity) -> bool {
            illager_considers_ally(other)
        }

        /// Vanilla `Vindicator.setCustomName`: the name Johnny makes it Johnny for good.
        fn set_custom_name(&self, custom_name: Option<TextComponent>) {
            let is_johnny = custom_name
                .as_ref()
                .is_some_and(|name| name.to_plain(&DisplayResolutor) == JOHNNY_NAME);
            self.base.set_custom_name(custom_name.clone());
            if let Some(synced_data) = self.synced_data() {
                synced_data.set_custom_name(custom_name);
            }
            if is_johnny {
                self.johnny.store(true, Ordering::Relaxed);
            }
        }
    }
    living {}
    mob {
        fn can_attack(&self, target: &dyn LivingEntity) -> bool {
            illager_can_attack(self, target)
        }

        /// Vanilla `customServerAiStep`: doors open to it only where a raid is.
        fn custom_server_ai_step(&self, _entity: &SharedEntity) {
            let Some(world) = self.level() else {
                return;
            };
            let ground = self
                .mob_base
                .navigation()
                .lock()
                .navigation_type()
                .can_navigate_ground();
            if !self.is_no_ai() && ground {
                let raided = world.raids.raid_at(self.block_position()).is_some();
                self.mob_base.navigation().lock().set_can_open_doors(raided);
            }
        }

        /// Vanilla `populateDefaultEquipmentSlots`: an iron axe, unless in a raid.
        fn populate_default_equipment_slots(&self, _difficulty: DifficultyInstance) {
            if self.current_raid().is_none() {
                self.living_base
                    .equipment()
                    .lock()
                    .set(EquipmentSlot::MainHand, ItemStack::new(&vanilla_items::IRON_AXE));
            }
        }
    }
}
