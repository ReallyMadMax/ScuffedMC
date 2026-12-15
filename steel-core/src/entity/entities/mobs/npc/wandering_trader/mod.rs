//! Vanilla `WanderingTrader`: a travelling merchant that turns invisible at night, flees
//! illagers and zombies, and leaves once its despawn delay runs out.

mod goals;
mod spawner;
#[cfg(test)]
mod tests;

use std::sync::{Arc, Weak};

use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::{NbtCompound, NbtTag};
use steel_macros::entity_behavior;
use steel_registry::data_components::PotionContents;
use steel_registry::entity_type::EntityTypeRef;
use steel_registry::item_stack::ItemStack;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_entity_data::WanderingTraderEntityData;
use steel_registry::{
    sound_events, vanilla_custom_stats, vanilla_entities, vanilla_items, vanilla_potions,
};
use steel_utils::locks::SyncMutex;
use steel_utils::nbt::NbtValueInput as _;
use steel_utils::types::InteractionHand;
use steel_utils::{BlockPos, DowncastType, DowncastTypeKey};

use goals::WanderToPositionGoal;
pub use spawner::{WanderingTraderData, WanderingTraderSpawner};

use super::{AbstractVillager, AbstractVillagerBase};
use crate::behavior::InteractionResult;
use crate::entity::ai::goal::{
    AvoidEntityGoal, FloatGoal, InteractGoal, LookAtPlayerGoal, LookAtTradingPlayerGoal,
    MoveTowardsRestrictionGoal, PanicGoal, TradeWithPlayerGoal, UseItemGoal,
    WaterAvoidingRandomStrollGoal,
};
use crate::entity::ai::path::PathType;
use crate::entity::damage::DamageSource;
use crate::entity::entities::ItemEntity;
use crate::entity::mob_item_use::tick_using_item;
use crate::entity::{
    AgeableMob, AgeableMobBase, AgeableMobGroupData, DefaultEntityPush, Entity, EntityBase,
    EntityBaseLoad, EntitySpawnReason, EntitySyncedData, LivingEntity, LivingEntityBase,
    LivingEntitySyncedData, Mob, MobBase, PathfinderMob, RemovalReason, SharedEntity,
    SpawnGroupData, SpawnRule, sync_dirty_mob_effects,
};
use crate::physics::MoveResult;
use crate::player::Player;
use crate::trading::{Merchant, MerchantOffer, MerchantOffers, vanilla_trade_sets};
use crate::world::{DifficultyInstance, ServerLevelAccessor, World};

const DESPAWN_DELAY_TAG: &str = "DespawnDelay";
const WANDER_TARGET_TAG: &str = "wander_target";
/// Vanilla `WanderingTrader.DEFAULT_DESPAWN_DELAY`: zero never despawns.
const DEFAULT_DESPAWN_DELAY: i32 = 0;
/// Vanilla `openTradingScreen` level: the trader has none.
const TRADER_LEVEL: i32 = 1;
/// Vanilla `AbstractVillager` pathfinding malus next to and on fire.
pub(crate) const FIRE_IN_NEIGHBOR_MALUS: f32 = 16.0;
pub(crate) const FIRE_MALUS: f32 = -1.0;
/// Vanilla `registerGoals` speeds and ranges.
const PANIC_SPEED: f64 = 0.5;
const AVOID_SPEED: f64 = 0.5;
const WANDER_STOP_DISTANCE: f64 = 2.0;
const WANDER_SPEED: f64 = 0.35;
const INTERACT_LOOK_DISTANCE: f64 = 3.0;
const INTERACT_PROBABILITY: f32 = 1.0;
const LOOK_AT_MOB_DISTANCE: f64 = 8.0;
/// Vanilla avoids every zombie (`instanceof Zombie`) within this distance.
const ZOMBIE_AVOID_DISTANCE: f32 = 8.0;
/// Vanilla's illager and other avoidance, by entity type and distance.
// TODO(illager): vanilla avoids illager classes; switch to a capability once they exist.
const AVOIDED: [(EntityTypeRef, f32); 6] = [
    (&vanilla_entities::EVOKER, 12.0),
    (&vanilla_entities::VINDICATOR, 8.0),
    (&vanilla_entities::VEX, 8.0),
    (&vanilla_entities::PILLAGER, 15.0),
    (&vanilla_entities::ILLUSIONER, 12.0),
    (&vanilla_entities::ZOGLIN, 10.0),
];

/// Movement and despawn state.
struct WanderingTraderState {
    despawn_delay: i32,
    wander_target: Option<BlockPos>,
}

/// A wandering trader.
#[entity_behavior(class = "WanderingTrader", spawn_rule)]
pub struct WanderingTraderEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    ageable_base: AgeableMobBase,
    villager_base: AbstractVillagerBase,
    entity_data: SyncMutex<WanderingTraderEntityData>,
    state: SyncMutex<WanderingTraderState>,
}

// SAFETY: The owner-scoped type key uniquely identifies WanderingTraderEntity.
unsafe impl DowncastType for WanderingTraderEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/wandering_trader");
}

impl WanderingTraderEntity {
    /// Vanilla registers no spawn placement predicate, so `Mob.checkMobSpawnRules`.
    pub(crate) const SPAWN_RULE: SpawnRule = |entity_type, level, spawn_reason, pos, _random| {
        <Self as Mob>::check_mob_spawn_rules(entity_type, level, spawn_reason, pos)
    };

    /// Creates a wandering trader.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Loads a saved wandering trader.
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
        {
            let mut malus = mob_base.pathfinding_malus().lock();
            malus.set(PathType::FireInNeighbor, FIRE_IN_NEIGHBOR_MALUS);
            malus.set(PathType::Fire, FIRE_MALUS);
        }
        Self::register_goals(&mob_base);
        let mut entity_data = WanderingTraderEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);
        Self {
            base,
            entity_type,
            living_base,
            mob_base,
            ageable_base: AgeableMobBase::new(),
            villager_base: AbstractVillagerBase::new(),
            entity_data: SyncMutex::new(entity_data),
            state: SyncMutex::new(WanderingTraderState {
                despawn_delay: DEFAULT_DESPAWN_DELAY,
                wander_target: None,
            }),
        }
    }

    /// Vanilla `registerGoals`.
    fn register_goals(mob_base: &MobBase) {
        let mut goals = mob_base.goal_selector().lock();
        goals.add_goal(0, FloatGoal::new(mob_base));
        goals.add_goal(
            0,
            UseItemGoal::new(
                PotionContents::create_item_stack(
                    &vanilla_items::POTION,
                    &vanilla_potions::INVISIBILITY,
                ),
                Some(&sound_events::ENTITY_WANDERING_TRADER_DISAPPEARED),
                |mob| {
                    mob.level().is_some_and(|world| world.is_dark_outside()) && !mob.is_invisible()
                },
            ),
        );
        goals.add_goal(
            0,
            UseItemGoal::new(
                ItemStack::new(&vanilla_items::MILK_BUCKET),
                Some(&sound_events::ENTITY_WANDERING_TRADER_REAPPEARED),
                |mob| {
                    mob.level().is_some_and(|world| world.is_bright_outside()) && mob.is_invisible()
                },
            ),
        );
        goals.add_goal(1, TradeWithPlayerGoal::new());
        goals.add_goal(
            1,
            AvoidEntityGoal::with_selector(
                ZOMBIE_AVOID_DISTANCE,
                AVOID_SPEED,
                AVOID_SPEED,
                |entity, _| entity.as_zombie().is_some(),
            ),
        );
        for (avoided, distance) in AVOIDED {
            goals.add_goal(
                1,
                AvoidEntityGoal::with_selector(
                    distance,
                    AVOID_SPEED,
                    AVOID_SPEED,
                    move |entity, _| entity.entity_type() == avoided,
                ),
            );
        }
        goals.add_goal(1, PanicGoal::new(PANIC_SPEED));
        goals.add_goal(1, LookAtTradingPlayerGoal::new());
        goals.add_goal(
            2,
            WanderToPositionGoal::new(WANDER_STOP_DISTANCE, WANDER_SPEED),
        );
        goals.add_goal(4, MoveTowardsRestrictionGoal::new(WANDER_SPEED));
        goals.add_goal(8, WaterAvoidingRandomStrollGoal::new(WANDER_SPEED));
        goals.add_goal(
            9,
            InteractGoal::new_player(INTERACT_LOOK_DISTANCE, INTERACT_PROBABILITY),
        );
        goals.add_goal(
            10,
            LookAtPlayerGoal::new_for_living_entities(LOOK_AT_MOB_DISTANCE, 0.02, |entity, _| {
                entity.as_mob().is_some()
            }),
        );
    }

    /// Ticks until the trader leaves; zero means never.
    #[must_use]
    pub fn despawn_delay(&self) -> i32 {
        self.state.lock().despawn_delay
    }

    /// Sets the ticks until the trader leaves.
    pub fn set_despawn_delay(&self, despawn_delay: i32) {
        self.state.lock().despawn_delay = despawn_delay;
    }

    /// Where the trader is heading, if anywhere.
    #[must_use]
    pub fn wander_target(&self) -> Option<BlockPos> {
        self.state.lock().wander_target
    }

    /// Sets or clears where the trader heads.
    pub fn set_wander_target(&self, target: Option<BlockPos>) {
        self.state.lock().wander_target = target;
    }

    /// Vanilla `maybeDespawn`.
    fn maybe_despawn(&self) {
        let despawned = {
            let mut state = self.state.lock();
            if state.despawn_delay > 0 && !self.is_trading() {
                state.despawn_delay -= 1;
                state.despawn_delay == 0
            } else {
                false
            }
        };
        if despawned {
            self.set_removed(RemovalReason::Discarded);
        }
    }
}

impl DefaultEntityPush for WanderingTraderEntity {}

impl Entity for WanderingTraderEntity {
    fn as_default_entity_push(&self) -> Option<&dyn DefaultEntityPush> {
        Some(self)
    }

    fn base(&self) -> &EntityBase {
        &self.base
    }

    fn entity_type(&self) -> EntityTypeRef {
        self.entity_type
    }

    fn base_tick(&self) {
        Mob::base_tick_mob(self);
    }

    fn synced_data(&self) -> Option<&dyn EntitySyncedData> {
        Some(&self.entity_data)
    }

    fn update_data_before_sync(&self) {
        sync_dirty_mob_effects(&self.living_base, &self.entity_data);
    }

    fn save_additional(&self, nbt: &mut NbtCompound) {
        self.save_mob(nbt);
        self.save_ageable_mob(nbt);
        self.save_abstract_villager(nbt);
        let state = self.state.lock();
        nbt.insert(DESPAWN_DELAY_TAG, state.despawn_delay);
        if let Some(target) = state.wander_target {
            nbt.insert(
                WANDER_TARGET_TAG,
                NbtTag::IntArray(vec![target.x(), target.y(), target.z()]),
            );
        }
    }

    fn load_additional(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.load_mob(nbt);
        self.load_ageable_mob(nbt);
        self.load_abstract_villager(nbt);
        {
            let mut state = self.state.lock();
            state.despawn_delay = nbt
                .int_value(DESPAWN_DELAY_TAG)
                .unwrap_or(DEFAULT_DESPAWN_DELAY);
            state.wander_target = nbt
                .int_array(WANDER_TARGET_TAG)
                .filter(|position| position.len() == 3)
                .map(|position| BlockPos::new(position[0], position[1], position[2]));
        }
        self.set_age(self.get_age().max(0));
    }
}

impl LivingEntity for WanderingTraderEntity {
    fn living_base(&self) -> &LivingEntityBase {
        &self.living_base
    }

    fn living_synced_data(&self) -> Option<&dyn LivingEntitySyncedData> {
        Some(&self.entity_data)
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

    fn is_using_item(&self) -> bool {
        self.living_base.is_using_item()
    }

    fn hurt_sound(&self, _source: &DamageSource) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_WANDERING_TRADER_HURT)
    }

    fn death_sound(&self) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_WANDERING_TRADER_DEATH)
    }

    /// Vanilla `Consumable.OverrideConsumeSound`.
    fn consume_sound_override(&self, stack: &ItemStack) -> Option<SoundEventRef> {
        Some(if stack.is(&vanilla_items::MILK_BUCKET) {
            &sound_events::ENTITY_WANDERING_TRADER_DRINK_MILK
        } else {
            &sound_events::ENTITY_WANDERING_TRADER_DRINK_POTION
        })
    }

    /// Vanilla `AbstractVillager.die`: a dying merchant stops trading.
    fn die(&self, source: &DamageSource) {
        self.default_die(source);
        self.stop_trading();
    }

    fn server_ai_step(&self, entity: &SharedEntity) {
        Mob::mob_server_ai_step(self, entity);
    }

    fn ai_step(&self, entity: &SharedEntity) -> Option<MoveResult> {
        tick_using_item(self, entity);
        let result = Mob::mob_ai_step(self, entity);
        AgeableMob::tick_ageable_mob(self);
        self.maybe_despawn();
        result
    }
}

impl AgeableMob for WanderingTraderEntity {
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

    /// Vanilla `getBreedOffspring` returns null: traders never breed.
    fn get_breed_offspring(
        &self,
        _world: &Arc<World>,
        _partner: &dyn AgeableMob,
    ) -> Option<SharedEntity> {
        None
    }
}

impl AbstractVillager for WanderingTraderEntity {
    fn abstract_villager_base(&self) -> &AbstractVillagerBase {
        &self.villager_base
    }

    fn unhappy_counter(&self) -> i32 {
        *self
            .entity_data
            .lock()
            .abstract_villager()
            .unhappy_counter
            .get()
    }

    fn set_unhappy_counter(&self, value: i32) {
        self.entity_data
            .lock()
            .abstract_villager_mut()
            .unhappy_counter
            .set(value);
    }

    /// Vanilla `updateTrades`: buying, then uncommon, then common offers.
    fn update_trades(&self, world: &Arc<World>, offers: &mut MerchantOffers) {
        for set in [
            &vanilla_trade_sets::WANDERING_TRADER_BUYING,
            &vanilla_trade_sets::WANDERING_TRADER_UNCOMMON,
            &vanilla_trade_sets::WANDERING_TRADER_COMMON,
        ] {
            self.add_offers_from_trade_set(world, offers, set);
        }
    }

    /// Vanilla `rewardTradeXp`: an orb only; traders never level up.
    fn reward_trade_xp(&self, offer: &MerchantOffer) {
        if offer.should_reward_exp() {
            let xp = super::abstract_villager::TRADE_XP_BASE
                + rand::random_range(0..super::abstract_villager::TRADE_XP_SPREAD);
            self.drop_trade_experience(xp);
        }
    }

    fn merchant_level(&self) -> i32 {
        TRADER_LEVEL
    }

    fn show_progress_bar(&self) -> bool {
        false
    }

    fn notify_trade_sound(&self) -> SoundEventRef {
        &sound_events::ENTITY_WANDERING_TRADER_YES
    }

    fn trade_updated_sound(&self, valid_trade: bool) -> SoundEventRef {
        if valid_trade {
            &sound_events::ENTITY_WANDERING_TRADER_YES
        } else {
            &sound_events::ENTITY_WANDERING_TRADER_NO
        }
    }
}

impl Mob for WanderingTraderEntity {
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

    fn ambient_sound(&self) -> Option<SoundEventRef> {
        Some(if self.is_trading() {
            &sound_events::ENTITY_WANDERING_TRADER_TRADE
        } else {
            &sound_events::ENTITY_WANDERING_TRADER_AMBIENT
        })
    }

    fn remove_when_far_away(&self, _dist_sqr: f64) -> bool {
        false
    }

    fn mob_can_be_leashed(&self) -> bool {
        false
    }

    /// Vanilla `WanderingTrader.mobInteract`.
    fn mob_interact(&self, player: &Player, hand: InteractionHand) -> InteractionResult {
        let holds_spawn_egg = player
            .inventory
            .lock()
            .get_item_in_hand(hand)
            .is(&vanilla_items::VILLAGER_SPAWN_EGG);
        if holds_spawn_egg
            || !LivingEntity::is_alive(self)
            || self.is_trading()
            || AgeableMob::is_baby(self)
        {
            return AgeableMob::mob_interact_ageable(self, player, hand);
        }
        if hand == InteractionHand::MainHand {
            player.award_custom_stat(&vanilla_custom_stats::TALKED_TO_VILLAGER);
        }
        let has_offers = self
            .with_villager_offers(|offers| !offers.is_empty())
            .unwrap_or(false);
        if !has_offers {
            return InteractionResult::Consume;
        }
        let Some(world) = self.level() else {
            return InteractionResult::Consume;
        };
        let Some(trading_player) = world.players.get_by_entity_id(player.id()) else {
            return InteractionResult::Consume;
        };
        Merchant::set_trading_player(self, Some(&trading_player));
        self.open_trading_screen(player, self.display_name());
        InteractionResult::SuccessServer
    }

    /// Vanilla `AbstractVillager.finalizeSpawn`: never spawns as a baby.
    fn finalize_spawn(
        &self,
        level: &dyn ServerLevelAccessor,
        difficulty: DifficultyInstance,
        spawn_reason: EntitySpawnReason,
        group_data: Option<SpawnGroupData>,
    ) -> Option<SpawnGroupData> {
        let group_data = group_data.or(Some(SpawnGroupData::AgeableMob(
            AgeableMobGroupData::with_should_spawn_baby(false),
        )));
        self.finalize_spawn_ageable_mob(level, difficulty, spawn_reason, group_data)
    }

    /// Vanilla never lets the trader pick up items: `canPickUpLoot` stays false.
    fn pick_up_item(&self, _world: &Arc<World>, _item_entity: &ItemEntity) {}
}

impl PathfinderMob for WanderingTraderEntity {}
