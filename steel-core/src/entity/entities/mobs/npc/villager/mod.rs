//! Vanilla `Villager`: a merchant with a biome type and a profession that works, sleeps,
//! meets at the bell, gossips about players, breeds when well fed and summons iron golems
//! when frightened.

mod ai;
pub(crate) mod behaviors;
mod data;
mod reputation;
#[cfg(test)]
mod tests;

use std::borrow::Cow;
use std::mem;
use std::sync::{Arc, Weak};

use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_macros::entity_behavior;
use steel_registry::data_components::vanilla_components::{VILLAGER_FOOD, VILLAGER_VARIANT};
use steel_registry::entity_data::EntityPose;
use steel_registry::entity_type::{EntityDimensions, EntityTypeRef};
use steel_registry::item_stack::ItemStack;
use steel_registry::poi::PoiTypeRef;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_entity_data::VillagerEntityData;
use steel_registry::vanilla_item_tags::ItemTag;
use steel_registry::{
    REGISTRY, RegistryExt as _, TaggedRegistryExt as _, sound_events, vanilla_attributes,
    vanilla_custom_stats, vanilla_entities, vanilla_items, vanilla_mob_effects, vanilla_poi_types,
    vanilla_timelines, vanilla_villager_professions,
};
use steel_utils::entity_events::EntityStatus;
use steel_utils::locks::SyncMutex;
use steel_utils::nbt::NbtValueInput as _;
use steel_utils::random::RandomSource;
use steel_utils::random::legacy_random::LegacyRandom;
use steel_utils::types::{Difficulty, InteractionHand};
use steel_utils::{BlockPos, Downcast as _, DowncastType, DowncastTypeKey, GlobalPos, Identifier};
use text_components::TextComponent;
use text_components::translation::TranslatedMessage;
use uuid::Uuid;

pub(crate) use data::MIN_VILLAGER_LEVEL;
pub use data::VillagerData;
pub use reputation::ReputationEventType;

use super::abstract_villager::{TRADE_XP_BASE, TRADE_XP_SPREAD};
use super::wandering_trader::{FIRE_IN_NEIGHBOR_MALUS, FIRE_MALUS};
use super::{AbstractVillager, AbstractVillagerBase, refresh_trading_menu};
use crate::behavior::InteractionResult;
use crate::entity::ConversionParams;
use crate::entity::ai::brain::memory::{self, MemoryModuleType};
use crate::entity::ai::brain::sensing::GolemSensor;
use crate::entity::ai::gossip::{GossipContainer, GossipType};
use crate::entity::ai::path::PathType;
use crate::entity::damage::DamageSource;
use crate::entity::entities::{ItemEntity, LightningBoltEntity};
use crate::entity::{
    AgeableMob, AgeableMobBase, AgeableMobGroupData, DefaultEntityPush, Entity, EntityBase,
    EntityBaseLoad, EntitySpawnReason, EntitySyncedData, LivingEntity, LivingEntityBase,
    LivingEntitySyncedData, Mob, MobBase, MobEffectInstance, PathfinderMob, SharedEntity,
    SpawnGroupData, SpawnRule, SpawnStrategy, SpawnUtil, next_entity_id, sync_dirty_mob_effects,
};
use crate::inventory::container::Container as _;
use crate::physics::MoveResult;
use crate::player::Player;
use crate::trading::{Merchant, MerchantOffer, MerchantOffers};
use crate::world::{DifficultyInstance, ServerLevelAccessor, World};

const VILLAGER_DATA_TAG: &str = "VillagerData";
const VILLAGER_DATA_FINALIZED_TAG: &str = "VillagerDataFinalized";
const FOOD_LEVEL_TAG: &str = "FoodLevel";
const GOSSIPS_TAG: &str = "Gossips";
const XP_TAG: &str = "Xp";
const LAST_RESTOCK_TAG: &str = "LastRestock";
const LAST_GOSSIP_DECAY_TAG: &str = "LastGossipDecay";
const RESTOCKS_TODAY_TAG: &str = "RestocksToday";

/// Vanilla `BREEDING_FOOD_THRESHOLD`: food points a villager needs to breed.
pub const BREEDING_FOOD_THRESHOLD: i32 = 12;
/// Vanilla `hasExcessFood`: food points beyond which a villager shares.
const EXCESS_FOOD_THRESHOLD: i32 = 24;
/// Vanilla `MAX_GOSSIP_TOPICS`.
const MAX_GOSSIP_TOPICS: i32 = 10;
/// Vanilla `GOSSIP_COOLDOWN`: ticks between two gossips of the same villager.
const GOSSIP_COOLDOWN: i64 = 1200;
/// Vanilla `GOSSIP_DECAY_INTERVAL`: gossip fades once a day.
const GOSSIP_DECAY_INTERVAL: i64 = 24_000;
/// Vanilla `HOW_FAR_AWAY_TO_TALK_TO_OTHER_VILLAGERS_ABOUT_GOLEMS`.
const GOLEM_TALK_DISTANCE: f64 = 10.0;
/// Vanilla `HOW_MANY_VILLAGERS_NEED_TO_AGREE_TO_SPAWN_A_GOLEM`, as `gossip` passes it.
pub const VILLAGERS_NEEDED_TO_AGREE_ON_A_GOLEM: usize = 5;
/// Vanilla `TIME_SINCE_SLEEPING_FOR_GOLEM_SPAWNING`.
const TIME_SINCE_SLEEPING_FOR_GOLEM_SPAWNING: i64 = 24_000;
/// Vanilla `spawnGolemIfNeeded`'s `SpawnUtil.trySpawnMob` arguments.
const GOLEM_SPAWN_ATTEMPTS: i32 = 10;
const GOLEM_SPAWN_RANGE_XZ: i32 = 8;
const GOLEM_SPAWN_RANGE_Y: i32 = 6;
/// Vanilla `setUnhappy`: ticks of head shaking.
const UNHAPPY_TICKS: i32 = 40;
/// Vanilla `rewardTradeXp`: a level-up adds this much to the orb and regenerates.
const LEVEL_UP_BONUS_XP: i32 = 5;
const LEVEL_UP_REGENERATION_TICKS: i32 = 200;
/// Vanilla `updateSpecialPrices`: Hero of the Village takes `0.3 + 0.0625 * amplifier`
/// of the base price off.
const HERO_DISCOUNT_BASE: f32 = 0.3;
const HERO_DISCOUNT_PER_LEVEL: f32 = 0.0625;
/// Vanilla `shouldRestock`: half a day.
const HALF_DAY: i64 = 12_000;
/// Vanilla `allowedToRestock`: a second restock waits this long and is the last.
const RESTOCK_INTERVAL: i64 = 2400;
const MAX_RESTOCKS_PER_DAY: i32 = 2;
/// Vanilla `onReputationEventFrom` gossip amounts.
const CURED_MAJOR_POSITIVE: i32 = 20;
const CURED_MINOR_POSITIVE: i32 = 25;
const TRADE_GOSSIP: i32 = 2;
const HURT_GOSSIP: i32 = 25;
const KILLED_GOSSIP: i32 = 25;
/// Vanilla `Villager` constructor: `setRequiredPathLength(48.0F)`.
const REQUIRED_PATH_LENGTH: f32 = 48.0;
/// Vanilla `Villager.BABY_DIMENSIONS`.
const BABY_DIMENSIONS: EntityDimensions = EntityDimensions::new(0.49, 0.98, 0.63);
/// Vanilla `getBreedOffspring`'s type roll: below half the biome's type, then each
/// parent's with a quarter each.
const BIOME_TYPE_CHANCE: f64 = 0.5;
const OWN_TYPE_CHANCE: f64 = 0.75;
/// Vanilla `Villager.SPEED_MODIFIER`, every package's walking speed.
pub const SPEED_MODIFIER: f32 = 0.5;

/// Trading, food, gossip and restock state.
struct VillagerState {
    /// Vanilla `lastTradedPlayer`, rewarded with trade gossip on the next AI step.
    last_traded_player: Option<Weak<Player>>,
    food_level: i32,
    gossips: GossipContainer,
    last_gossip_time: i64,
    last_gossip_decay_time: i64,
    villager_xp: i32,
    last_restock_game_time: i64,
    number_of_restocks_today: i32,
    last_restock_check_day: i64,
    /// A [`VillagerEntity::refresh_brain`] asked for while the brain ticked.
    brain_refresh_pending: bool,
}

/// A villager.
///
/// TODO(raid): raids drive the pre-raid, raid and celebration behavior.
#[entity_behavior(class = "Villager", spawn_rule)]
pub struct VillagerEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    ageable_base: AgeableMobBase,
    villager_base: AbstractVillagerBase,
    entity_data: SyncMutex<VillagerEntityData>,
    state: SyncMutex<VillagerState>,
}

// SAFETY: The owner-scoped type key uniquely identifies VillagerEntity.
unsafe impl DowncastType for VillagerEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/villager");
}

impl VillagerEntity {
    /// Vanilla registers no spawn placement predicate, so `Mob.checkMobSpawnRules`.
    pub(crate) const SPAWN_RULE: SpawnRule = |entity_type, level, spawn_reason, pos, _random| {
        <Self as Mob>::check_mob_spawn_rules(entity_type, level, spawn_reason, pos)
    };

    /// Creates a villager.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Loads a saved villager.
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
        {
            let follow_range = living_base
                .attributes()
                .lock()
                .required_value(vanilla_attributes::FOLLOW_RANGE);
            let mut navigation = mob_base.navigation().lock();
            navigation.set_can_open_doors(true);
            navigation.set_can_float(true);
            navigation.set_required_path_length(REQUIRED_PATH_LENGTH, follow_range);
        }
        let mut entity_data = VillagerEntityData::new();
        entity_data
            .villager_data
            .set(VillagerData::default().to_synced());
        living_base.initialize_synced_data(&mut entity_data);
        let villager = Self {
            base,
            entity_type,
            living_base,
            mob_base,
            ageable_base: AgeableMobBase::new(),
            villager_base: AbstractVillagerBase::new(),
            entity_data: SyncMutex::new(entity_data),
            state: SyncMutex::new(VillagerState {
                last_traded_player: None,
                food_level: 0,
                gossips: GossipContainer::new(),
                last_gossip_time: 0,
                last_gossip_decay_time: 0,
                villager_xp: 0,
                last_restock_game_time: 0,
                number_of_restocks_today: 0,
                last_restock_check_day: 0,
                brain_refresh_pending: false,
            }),
        };
        villager.set_can_pick_up_loot(true);
        ai::VillagerAi::make_brain(&villager);
        villager
    }

    /// The villager's type, profession and level.
    #[must_use]
    pub fn villager_data(&self) -> VillagerData {
        VillagerData::from_synced(*self.entity_data.lock().villager_data.get())
    }

    /// Vanilla `setVillagerData`: a new profession forgets the old offers.
    pub fn set_villager_data(&self, data: VillagerData) {
        if self.villager_data().profession().key != data.profession().key {
            self.villager_base.set_offers(None);
        }
        self.entity_data.lock().villager_data.set(data.to_synced());
    }

    /// Whether the type no longer follows the biome (vanilla `getVillagerDataFinalized`).
    #[must_use]
    pub fn villager_data_finalized(&self) -> bool {
        *self.entity_data.lock().villager_data_finalized.get()
    }

    /// Marks the type as settled.
    pub fn set_villager_data_finalized(&self, finalized: bool) {
        self.entity_data
            .lock()
            .villager_data_finalized
            .set(finalized);
    }

    /// Vanilla `VillagerDataHolder.finalizeVillagerType`: takes the biome's type once.
    fn finalize_villager_type(&self, world: &World, pos: BlockPos) {
        if self.villager_data_finalized() {
            return;
        }
        let villager_type = VillagerData::type_by_biome(world.biome_at(pos));
        self.set_villager_data(self.villager_data().with_type(villager_type));
        self.set_villager_data_finalized(true);
    }

    /// The trading experience gathered so far.
    #[must_use]
    pub fn villager_xp(&self) -> i32 {
        self.state.lock().villager_xp
    }

    /// Sets the trading experience.
    pub fn set_villager_xp(&self, xp: i32) {
        self.state.lock().villager_xp = xp;
    }

    /// Food points eaten but not yet digested.
    #[must_use]
    pub fn food_level(&self) -> i32 {
        self.state.lock().food_level
    }

    /// Runs `f` on the gossip.
    pub fn with_gossips<R>(&self, f: impl FnOnce(&mut GossipContainer) -> R) -> R {
        f(&mut self.state.lock().gossips)
    }

    /// Vanilla `getPlayerReputation`: every kind of gossip about `player`.
    #[must_use]
    pub fn player_reputation(&self, player: &Uuid) -> i32 {
        self.state.lock().gossips.get_reputation(player, |_| true)
    }

    /// Vanilla `playWorkSound`.
    pub fn play_work_sound(&self) {
        self.make_sound(self.villager_data().profession().work_sound);
    }

    /// Vanilla `setUnhappy`: shakes the head and says no.
    pub fn set_unhappy(&self) {
        self.set_unhappy_counter(UNHAPPY_TICKS);
        self.make_sound(Some(&sound_events::ENTITY_VILLAGER_NO));
    }

    /// Vanilla `countFoodPointsInInventory`.
    fn count_food_points_in_inventory(&self) -> i32 {
        self.villager_base
            .inventory()
            .lock()
            .items()
            .iter()
            .filter_map(|stack| {
                stack
                    .get(VILLAGER_FOOD)
                    .map(|food| stack.count() * food.nutrition())
            })
            .sum()
    }

    /// Vanilla `canBreed`: well fed, awake and grown up.
    #[must_use]
    pub fn villager_can_breed(&self) -> bool {
        self.food_level() + self.count_food_points_in_inventory() >= BREEDING_FOOD_THRESHOLD
            && !self.is_sleeping()
            && self.get_age() == 0
    }

    /// Vanilla `hasExcessFood`: enough to share.
    #[must_use]
    pub fn has_excess_food(&self) -> bool {
        self.count_food_points_in_inventory() >= EXCESS_FOOD_THRESHOLD
    }

    /// Vanilla `wantsMoreFood`.
    #[must_use]
    pub fn wants_more_food(&self) -> bool {
        self.count_food_points_in_inventory() < BREEDING_FOOD_THRESHOLD
    }

    /// Vanilla `hasFarmSeeds`.
    #[must_use]
    pub fn has_farm_seeds(&self) -> bool {
        self.villager_base
            .inventory()
            .lock()
            .items()
            .iter()
            .any(|stack| {
                !stack.is_empty()
                    && REGISTRY
                        .items
                        .is_in_tag(stack.item(), &ItemTag::VILLAGER_PLANTABLE_SEEDS)
            })
    }

    /// Vanilla `eatUntilFull`: eats villager food from the inventory until no longer
    /// hungry.
    fn eat_until_full(&self) {
        let mut state = self.state.lock();
        if state.food_level >= BREEDING_FOOD_THRESHOLD {
            return;
        }
        let mut inventory = self.villager_base.inventory().lock();
        for slot in 0..inventory.items().len() {
            let stack = inventory.get_item(slot).clone();
            let Some(food) = stack.get(VILLAGER_FOOD).copied() else {
                continue;
            };
            let mut to_remove = 0;
            for _ in 0..stack.count() {
                state.food_level += food.nutrition();
                to_remove += 1;
                if state.food_level >= BREEDING_FOOD_THRESHOLD {
                    inventory.remove_item(slot, to_remove);
                    return;
                }
            }
            inventory.remove_item(slot, to_remove);
        }
    }

    /// Vanilla `eatAndDigestFood`: eats, then uses up a breeding's worth of food.
    pub fn eat_and_digest_food(&self) {
        self.eat_until_full();
        self.state.lock().food_level -= BREEDING_FOOD_THRESHOLD;
    }

    /// Vanilla `releasePoi`: gives up the POI in `memory` if it still is one of that
    /// memory's kind.
    pub fn release_poi(&self, memory_type: &'static MemoryModuleType<GlobalPos>) {
        let Some(world) = self.level() else {
            return;
        };
        let Some(pos) = self.living_base.brain().get_memory(memory_type) else {
            return;
        };
        if pos.dimension != world.key {
            return;
        }
        let mut storage = world.poi_storage.lock();
        let Some(poi_type) = storage
            .get_type(pos.pos)
            .and_then(|id| REGISTRY.poi_types.by_id(id))
        else {
            return;
        };
        if self.poi_matches_memory(memory_type, poi_type) {
            let _released = storage.release_ticket(pos.pos);
        }
    }

    /// Vanilla `POI_MEMORIES`: whether `poi_type` is what `memory_type` holds.
    pub(crate) fn poi_matches_memory(
        &self,
        memory_type: &'static MemoryModuleType<GlobalPos>,
        poi_type: PoiTypeRef,
    ) -> bool {
        let memory_key = memory_type.key();
        if memory_key == memory::HOME.key() {
            poi_type.key == vanilla_poi_types::HOME.key
        } else if memory_key == memory::JOB_SITE.key() {
            ai::VillagerAi::held_job_site(self.villager_data().profession(), poi_type)
        } else if memory_key == memory::POTENTIAL_JOB_SITE.key() {
            ai::VillagerAi::is_acquirable_job_site(poi_type)
        } else {
            memory_key == memory::MEETING_POINT.key()
                && poi_type.key == vanilla_poi_types::MEETING.key
        }
    }

    /// Vanilla `releaseAllPois`.
    fn release_all_pois(&self) {
        for memory_type in [
            &memory::HOME,
            &memory::JOB_SITE,
            &memory::POTENTIAL_JOB_SITE,
            &memory::MEETING_POINT,
        ] {
            self.release_poi(memory_type);
        }
    }

    /// Vanilla `refreshBrain`: rebuilds the brain for the current age and profession,
    /// keeping its memories.
    ///
    /// Vanilla rebuilds at once and keeps ticking the old brain to the end of its tick.
    /// Steel's brain cannot be rebuilt while it ticks, so a refresh asked for by one of
    /// its behaviors waits until the tick returns.
    pub fn refresh_brain(&self, world: &Arc<World>) {
        if self.living_base.brain().is_ticking() {
            self.state.lock().brain_refresh_pending = true;
            return;
        }
        let Some(entity) = world.get_entity_by_id(self.id()) else {
            ai::VillagerAi::rebuild_brain(self);
            return;
        };
        self.living_base.brain().stop_all(world, &entity);
        ai::VillagerAi::rebuild_brain(self);
    }

    /// Vanilla `shouldIncreaseLevel`.
    fn should_increase_level(&self) -> bool {
        let level = self.villager_data().level();
        VillagerData::can_level_up(level)
            && self.villager_xp() >= VillagerData::max_xp_per_level(level)
    }

    /// Vanilla `increaseMerchantCareer`: one level up and the new tier's offers.
    fn increase_merchant_career(&self) {
        let data = self.villager_data();
        self.set_villager_data(data.with_level(data.level() + 1));
        let Some(world) = self.level() else {
            return;
        };
        let _ = self.with_villager_offers(|offers| self.update_trades(&world, offers));
        self.refresh_trading_player_prices();
    }

    /// Vanilla `restock`.
    pub fn restock(&self) {
        let _ = self.with_villager_offers(|offers| {
            for offer in offers.iter_mut() {
                offer.update_demand();
                offer.reset_uses();
            }
        });
        self.refresh_trading_player_prices();
        let game_time = self.level().map_or(0, |world| world.game_time());
        let mut state = self.state.lock();
        state.last_restock_game_time = game_time;
        state.number_of_restocks_today += 1;
    }

    /// Vanilla `needsToRestock`.
    fn needs_to_restock(&self) -> bool {
        self.with_villager_offers(|offers| offers.iter().any(MerchantOffer::needs_restock))
            .unwrap_or(false)
    }

    /// Vanilla `allowedToRestock`.
    fn allowed_to_restock(&self, game_time: i64) -> bool {
        let state = self.state.lock();
        state.number_of_restocks_today == 0
            || (state.number_of_restocks_today < MAX_RESTOCKS_PER_DAY
                && game_time > state.last_restock_game_time + RESTOCK_INTERVAL)
    }

    /// Vanilla `shouldRestock`: a new day (by time or by the day clock) clears the
    /// count and catches up on missed demand; then restock if allowed and needed.
    pub fn should_restock(&self, world: &World) -> bool {
        let game_time = world.game_time();
        let current_day = {
            let level_data = world.level_data.read();
            let timeline = &vanilla_timelines::DAY;
            level_data
                .world_clocks()
                .total_ticks(timeline.clock)
                .map_or(0, |ticks| i64::from(timeline.period_count(ticks)))
        };
        let is_new_day = {
            let mut state = self.state.lock();
            let mut is_new_day = game_time > state.last_restock_game_time + HALF_DAY;
            is_new_day |=
                state.last_restock_check_day > 0 && current_day > state.last_restock_check_day;
            state.last_restock_check_day = current_day;
            if is_new_day {
                state.last_restock_game_time = game_time;
            }
            is_new_day
        };
        if is_new_day {
            self.reset_number_of_restocks();
        }
        self.allowed_to_restock(game_time) && self.needs_to_restock()
    }

    /// Vanilla `resetNumberOfRestocks`.
    fn reset_number_of_restocks(&self) {
        self.catch_up_demand();
        self.state.lock().number_of_restocks_today = 0;
    }

    /// Vanilla `catchUpDemand`: applies the restocks the villager missed.
    fn catch_up_demand(&self) {
        let missed_updates = MAX_RESTOCKS_PER_DAY - self.state.lock().number_of_restocks_today;
        let _ = self.with_villager_offers(|offers| {
            if missed_updates > 0 {
                for offer in offers.iter_mut() {
                    offer.reset_uses();
                }
            }
            for _ in 0..missed_updates {
                for offer in offers.iter_mut() {
                    offer.update_demand();
                }
            }
        });
        self.refresh_trading_player_prices();
    }

    /// Vanilla `resetSpecialPrices`.
    fn reset_special_prices(&self) {
        let _ = self.with_villager_offers(|offers| {
            for offer in offers.iter_mut() {
                offer.reset_special_price_diff();
            }
        });
    }

    /// Vanilla `updateSpecialPrices`: prices for `player` from reputation and Hero of the
    /// Village, then the open menu is refreshed.
    pub fn update_special_prices(&self, player: &Player) {
        self.reset_special_prices();
        let reputation = self.player_reputation(&player.uuid());
        let hero_modifier = player
            .mob_effect(vanilla_mob_effects::HERO_OF_THE_VILLAGE)
            .map_or(0.0, |hero| {
                f64::from(HERO_DISCOUNT_BASE + HERO_DISCOUNT_PER_LEVEL * hero.amplifier() as f32)
            });
        let has_offers = self
            .with_villager_offers(|offers| {
                for offer in offers.iter_mut() {
                    if reputation != 0 {
                        let discount =
                            (reputation as f32 * offer.price_multiplier()).floor() as i32;
                        offer.add_to_special_price_diff(-discount);
                    }
                    if hero_modifier > 0.0 {
                        let cost_reduction =
                            (hero_modifier * f64::from(offer.base_cost_a().count())).floor() as i32;
                        offer.add_to_special_price_diff(-cost_reduction.max(1));
                    }
                }
                !offers.is_empty()
            })
            .unwrap_or(false);
        if has_offers && let Some(trading_player) = self.villager_trading_player() {
            refresh_trading_menu(&trading_player);
        }
    }

    /// Vanilla `updateSpecialPrices(tradingPlayer)` wherever vanilla checks for a
    /// trading player first.
    fn refresh_trading_player_prices(&self) {
        if let Some(player) = self.villager_trading_player() {
            self.update_special_prices(&player);
        }
    }

    /// Vanilla `startTrading`.
    fn start_trading(&self, player: &Arc<Player>) {
        self.update_special_prices(player);
        Merchant::set_trading_player(self, Some(player));
        self.open_trading_screen(player, self.display_name());
    }

    /// Vanilla `gossip`: when both villagers are off cooldown, `self` hears gossip from
    /// `target`, both reset their cooldown, and a golem may be called.
    pub fn gossip(&self, world: &Arc<World>, target: &Self, timestamp: i64) {
        let off_cooldown = |last: i64| timestamp < last || timestamp >= last + GOSSIP_COOLDOWN;
        let target_gossips = {
            let target_state = target.state.lock();
            if !off_cooldown(target_state.last_gossip_time) {
                return;
            }
            target_state.gossips.clone()
        };
        let new_gossip = {
            let mut state = self.state.lock();
            if !off_cooldown(state.last_gossip_time) {
                return;
            }
            let mut random = runtime_random();
            let new_gossip =
                state
                    .gossips
                    .transfer_from(&target_gossips, &mut random, MAX_GOSSIP_TOPICS);
            state.last_gossip_time = timestamp;
            new_gossip
        };
        target.state.lock().last_gossip_time = timestamp;
        self.spawn_golem_if_needed(world, timestamp, VILLAGERS_NEEDED_TO_AGREE_ON_A_GOLEM);
        if new_gossip > 0 {
            self.refresh_trading_player_prices();
        }
    }

    /// Vanilla `maybeDecayGossip`.
    fn maybe_decay_gossip(&self) {
        let Some(world) = self.level() else {
            return;
        };
        let timestamp = world.game_time();
        let mut state = self.state.lock();
        if state.last_gossip_decay_time == 0 {
            state.last_gossip_decay_time = timestamp;
        } else if timestamp >= state.last_gossip_decay_time + GOSSIP_DECAY_INTERVAL {
            state.gossips.decay();
            state.last_gossip_decay_time = timestamp;
        }
    }

    /// Vanilla `spawnGolemIfNeeded`: when enough nearby villagers want a golem, one is
    /// summoned near this villager and they all remember it.
    pub fn spawn_golem_if_needed(
        &self,
        world: &Arc<World>,
        timestamp: i64,
        villagers_needed_to_agree: usize,
    ) {
        if !self.wants_to_spawn_golem(timestamp) {
            return;
        }
        let search_box = self.bounding_box().inflate_xyz(
            GOLEM_TALK_DISTANCE,
            GOLEM_TALK_DISTANCE,
            GOLEM_TALK_DISTANCE,
        );
        let nearby_villagers = world.get_entities_in_aabb_matching(&search_box, |entity| {
            entity.entity_type() == &vanilla_entities::VILLAGER
        });
        let agreeing = nearby_villagers
            .iter()
            .filter(|villager| {
                villager
                    .downcast_ref::<Self>()
                    .is_some_and(|villager| villager.wants_to_spawn_golem(timestamp))
            })
            .take(VILLAGERS_NEEDED_TO_AGREE_ON_A_GOLEM)
            .count();
        if agreeing < villagers_needed_to_agree {
            return;
        }
        let golem = SpawnUtil::try_spawn_mob(
            &vanilla_entities::IRON_GOLEM,
            EntitySpawnReason::MobSummoned,
            world,
            self.block_position(),
            GOLEM_SPAWN_ATTEMPTS,
            GOLEM_SPAWN_RANGE_XZ,
            GOLEM_SPAWN_RANGE_Y,
            SpawnStrategy::LEGACY_IRON_GOLEM,
            false,
        );
        if golem.is_some() {
            for villager in &nearby_villagers {
                if let Some(living) = villager.as_living_entity() {
                    GolemSensor::golem_detected(living);
                }
            }
        }
    }

    /// Vanilla `wantsToSpawnGolem`: slept within the last day and saw no golem lately.
    #[must_use]
    pub fn wants_to_spawn_golem(&self, _timestamp: i64) -> bool {
        let game_time = self.level().map_or(0, |world| world.game_time());
        self.golem_spawn_conditions_met(game_time)
            && !self
                .living_base
                .brain()
                .has_memory_value(&memory::GOLEM_DETECTED_RECENTLY)
    }

    /// Vanilla `golemSpawnConditionsMet`.
    fn golem_spawn_conditions_met(&self, game_time: i64) -> bool {
        self.living_base
            .brain()
            .get_memory(&memory::LAST_SLEPT)
            .is_some_and(|last_slept| {
                game_time - last_slept < TIME_SINCE_SLEEPING_FOR_GOLEM_SPAWNING
            })
    }

    /// Vanilla `onReputationEventFrom`.
    pub fn on_reputation_event_from(&self, kind: ReputationEventType, source: Uuid) {
        self.with_gossips(|gossips| match kind {
            ReputationEventType::ZombieVillagerCured => {
                gossips.add(source, GossipType::MajorPositive, CURED_MAJOR_POSITIVE);
                gossips.add(source, GossipType::MinorPositive, CURED_MINOR_POSITIVE);
            }
            ReputationEventType::Trade => gossips.add(source, GossipType::Trading, TRADE_GOSSIP),
            ReputationEventType::VillagerHurt => {
                gossips.add(source, GossipType::MinorNegative, HURT_GOSSIP);
            }
            ReputationEventType::VillagerKilled => {
                gossips.add(source, GossipType::MajorNegative, KILLED_GOSSIP);
            }
            ReputationEventType::GolemKilled => {}
        });
        if let Some(player) = self.villager_trading_player()
            && player.uuid() == source
        {
            self.update_special_prices(&player);
        }
    }

    /// Vanilla `tellWitnessesThatIWasMurdered`: every villager that saw it remembers.
    fn tell_witnesses_that_i_was_murdered(&self, murderer: Uuid) {
        let Some(witnesses) = self
            .living_base
            .brain()
            .get_memory(&memory::NEAREST_VISIBLE_LIVING_ENTITIES)
        else {
            return;
        };
        for witness in witnesses.find_all(self, |_| true) {
            if let Some(villager) = witness.downcast_ref::<Self>() {
                villager.on_reputation_event_from(ReputationEventType::VillagerKilled, murderer);
            }
        }
    }

    /// Vanilla `getBreedOffspring`: a jobless baby of the biome's type or either
    /// parent's.
    pub fn breed_offspring(&self, world: &Arc<World>, partner: &Self) -> Arc<Self> {
        let roll = runtime_random_f64();
        let villager_type = if roll < BIOME_TYPE_CHANCE {
            VillagerData::type_by_biome(world.biome_at(self.block_position()))
        } else if roll < OWN_TYPE_CHANCE {
            self.villager_data().villager_type()
        } else {
            partner.villager_data().villager_type()
        };
        let baby = Self::new(
            &vanilla_entities::VILLAGER,
            next_entity_id(),
            self.position(),
            Arc::downgrade(world),
        );
        baby.set_villager_data(
            baby.villager_data()
                .with_type(villager_type)
                .with_profession(&vanilla_villager_professions::NONE),
        );
        baby.set_villager_data_finalized(true);
        Arc::new(baby)
    }
}

/// A runtime-seeded vanilla random, standing in for the entity's random.
fn runtime_random() -> RandomSource {
    RandomSource::Legacy(LegacyRandom::from_seed(rand::random()))
}

fn runtime_random_f64() -> f64 {
    rand::random::<f64>()
}

impl DefaultEntityPush for VillagerEntity {}

impl Entity for VillagerEntity {
    fn as_default_entity_push(&self) -> Option<&dyn DefaultEntityPush> {
        Some(self)
    }

    fn base(&self) -> &EntityBase {
        &self.base
    }

    fn entity_type(&self) -> EntityTypeRef {
        self.entity_type
    }

    /// Vanilla `getTypeName`: the profession's name.
    fn name(&self) -> TextComponent {
        self.custom_name().unwrap_or_else(|| {
            let profession = &self.villager_data().profession().key;
            TextComponent::translated(TranslatedMessage {
                key: Cow::Owned(format!(
                    "entity.{}.villager.{}",
                    profession.namespace, profession.path
                )),
                fallback: None,
                args: None,
            })
        })
    }

    fn base_tick(&self) {
        Mob::base_tick_mob(self);
    }

    fn dimensions_for_pose(&self, pose: EntityPose) -> EntityDimensions {
        let dimensions = if AgeableMob::is_baby(self) {
            BABY_DIMENSIONS
        } else {
            self.entity_type.dimensions
        };
        let _ = pose;
        dimensions.scale(LivingEntity::get_scale(self))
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
        nbt.insert(VILLAGER_DATA_TAG, self.villager_data().to_nbt());
        nbt.insert(VILLAGER_DATA_FINALIZED_TAG, self.villager_data_finalized());
        let state = self.state.lock();
        nbt.insert(FOOD_LEVEL_TAG, state.food_level as i8);
        nbt.insert(GOSSIPS_TAG, state.gossips.to_nbt());
        nbt.insert(XP_TAG, state.villager_xp);
        nbt.insert(LAST_RESTOCK_TAG, state.last_restock_game_time);
        nbt.insert(LAST_GOSSIP_DECAY_TAG, state.last_gossip_decay_time);
        nbt.insert(RESTOCKS_TODAY_TAG, state.number_of_restocks_today);
    }

    fn load_additional(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.load_mob(nbt);
        self.load_ageable_mob(nbt);
        self.load_abstract_villager(nbt);
        let data = nbt
            .compound(VILLAGER_DATA_TAG)
            .map(|data| VillagerData::from_nbt(&data));
        let finalized = nbt
            .byte_value(VILLAGER_DATA_FINALIZED_TAG)
            .is_some_and(|value| value != 0);
        if finalized || data.is_some() {
            self.set_villager_data_finalized(true);
            self.entity_data
                .lock()
                .villager_data
                .set(data.unwrap_or_default().to_synced());
        }
        {
            let mut state = self.state.lock();
            state.food_level = i32::from(nbt.byte_value(FOOD_LEVEL_TAG).unwrap_or(0));
            state.gossips.clear();
            if let Some(gossips) = nbt
                .list(GOSSIPS_TAG)
                .and_then(|list| GossipContainer::from_nbt(&list))
            {
                state.gossips.put_all(&gossips);
            }
            state.villager_xp = nbt.int_value(XP_TAG).unwrap_or(0);
            state.last_restock_game_time = nbt.long_value(LAST_RESTOCK_TAG).unwrap_or(0);
            state.last_gossip_decay_time = nbt.long_value(LAST_GOSSIP_DECAY_TAG).unwrap_or(0);
            state.number_of_restocks_today = nbt.int_value(RESTOCKS_TODAY_TAG).unwrap_or(0);
        }
        ai::VillagerAi::rebuild_brain(self);
    }

    /// Vanilla `applyImplicitComponent`: a villager variant sets and settles the type.
    fn apply_implicit_item_components(&self, item_stack: &ItemStack) {
        if let Some(variant) = item_stack.get(VILLAGER_VARIANT) {
            self.set_villager_data(self.villager_data().with_type(variant.value()));
            self.set_villager_data_finalized(true);
        }
    }

    /// Vanilla `Villager.thunderHit`: outside peaceful, lightning turns it into a
    /// persistent witch and frees its POIs.
    fn thunder_hit(&self, world: &Arc<World>, lightning_bolt: &LightningBoltEntity) {
        if world.difficulty() != Difficulty::Peaceful {
            let finalize = |witch: &dyn Mob| {
                let _ = witch.finalize_spawn(
                    world,
                    world.get_current_difficulty_at(witch.block_position()),
                    EntitySpawnReason::Conversion,
                    None,
                );
                witch.set_persistence_required();
                self.release_all_pois();
            };
            if self
                .convert_to(
                    &vanilla_entities::WITCH,
                    ConversionParams::single(false, false),
                    Some(&finalize),
                )
                .is_some()
            {
                return;
            }
        }
        self.default_thunder_hit(world, lightning_bolt);
    }
}

impl LivingEntity for VillagerEntity {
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

    fn villager_loot_variant(&self) -> Option<&Identifier> {
        let id = self.entity_data.lock().villager_data.get().villager_type;
        usize::try_from(id)
            .ok()
            .and_then(|id| REGISTRY.villager_types.by_id(id))
            .map(|villager_type| &villager_type.key)
    }

    fn hurt_sound(&self, _source: &DamageSource) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_VILLAGER_HURT)
    }

    fn death_sound(&self) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_VILLAGER_DEATH)
    }

    /// Vanilla `setLastHurtByMob`: the attacker loses reputation, and a player makes
    /// the villager angry.
    fn set_last_hurt_by_mob(&self, target: Option<&SharedEntity>) {
        if let Some(attacker) = target
            && self.level().is_some()
        {
            self.on_reputation_event_from(ReputationEventType::VillagerHurt, attacker.uuid());
            if LivingEntity::is_alive(self) && attacker.as_player().is_some() {
                self.broadcast_entity_event(EntityStatus::VillagerAngry);
            }
        }
        self.living_base
            .set_last_hurt_by_mob(target, self.tick_count());
    }

    /// Vanilla `Villager.die`: witnesses learn of the murder and the POIs are freed.
    fn die(&self, source: &DamageSource) {
        if let Some(murderer) = source.causing_entity() {
            self.tell_witnesses_that_i_was_murdered(murderer.uuid());
        }
        self.release_all_pois();
        self.default_die(source);
        self.stop_trading();
    }

    /// Vanilla `stopSleeping`: remembers when it woke.
    fn stop_sleeping(&self) {
        self.default_stop_sleeping();
        if let Some(world) = self.level() {
            self.living_base
                .brain()
                .set_memory(&memory::LAST_WOKEN, world.game_time());
        }
    }

    fn server_ai_step(&self, entity: &SharedEntity) {
        Mob::mob_server_ai_step(self, entity);
    }

    fn ai_step(&self, entity: &SharedEntity) -> Option<MoveResult> {
        let result = Mob::mob_ai_step(self, entity);
        AgeableMob::tick_ageable_mob(self);
        // Vanilla `Villager.tick`.
        let unhappy = self.unhappy_counter();
        if unhappy > 0 {
            self.set_unhappy_counter(unhappy - 1);
        }
        self.maybe_decay_gossip();
        result
    }
}

impl AgeableMob for VillagerEntity {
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

    /// Vanilla `ageBoundaryReached`: growing up changes the brain.
    fn age_boundary_changed(&self, _baby: bool) {
        self.refresh_dimensions();
        if let Some(world) = self.level() {
            self.refresh_brain(&world);
        }
    }

    /// Villagers breed through their brain (vanilla `VillagerMakeLove`).
    fn get_breed_offspring(
        &self,
        world: &Arc<World>,
        partner: &dyn AgeableMob,
    ) -> Option<SharedEntity> {
        let partner: &dyn Entity = partner;
        let partner = partner.downcast_ref::<Self>()?;
        let baby: SharedEntity = self.breed_offspring(world, partner);
        Some(baby)
    }
}

impl AbstractVillager for VillagerEntity {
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

    /// Vanilla `updateTrades`: the offers of the profession's trade set for the level.
    fn update_trades(&self, world: &Arc<World>, offers: &mut MerchantOffers) {
        let data = self.villager_data();
        if let Some(set) = ai::VillagerAi::trade_set(data.profession(), data.level()) {
            self.add_offers_from_trade_set(world, offers, set);
        }
    }

    /// Vanilla `rewardTradeXp`: experience towards the next level and an orb.
    fn reward_trade_xp(&self, offer: &MerchantOffer) {
        let mut pop_xp = TRADE_XP_BASE + rand::random_range(0..TRADE_XP_SPREAD);
        {
            let mut state = self.state.lock();
            state.villager_xp += offer.xp();
            state.last_traded_player = self
                .villager_trading_player()
                .map(|player| Arc::downgrade(&player));
        }
        if self.should_increase_level() {
            self.increase_merchant_career();
            self.add_mob_effect(MobEffectInstance::with_duration(
                vanilla_mob_effects::REGENERATION,
                LEVEL_UP_REGENERATION_TICKS,
                0,
            ));
            pop_xp += LEVEL_UP_BONUS_XP;
        }
        if offer.should_reward_exp() {
            self.drop_trade_experience(pop_xp);
        }
    }

    fn villager_xp(&self) -> i32 {
        self.state.lock().villager_xp
    }

    fn merchant_level(&self) -> i32 {
        self.villager_data().level()
    }

    fn can_restock(&self) -> bool {
        true
    }

    /// Vanilla `Villager.stopTrading`.
    fn on_stop_trading(&self) {
        self.reset_special_prices();
    }
}

impl Mob for VillagerEntity {
    fn mob_base(&self) -> &MobBase {
        &self.mob_base
    }

    fn mob_flags(&self) -> i8 {
        *self.entity_data.lock().mob().mob_flags.get()
    }

    fn set_mob_flags(&self, flags: i8) {
        self.entity_data.lock().mob_mut().mob_flags.set(flags);
    }

    fn tick_path_navigation(&self) {
        PathfinderMob::tick_pathfinder_path_navigation(self);
    }

    /// Vanilla `Villager.customServerAiStep`.
    fn custom_server_ai_step(&self, entity: &SharedEntity) {
        let Some(world) = self.level() else {
            return;
        };
        self.living_base.brain().tick(&world, entity);
        if mem::take(&mut self.state.lock().brain_refresh_pending) {
            self.refresh_brain(&world);
        }
        let last_traded = self
            .state
            .lock()
            .last_traded_player
            .take()
            .and_then(|player| player.upgrade());
        if let Some(player) = last_traded {
            self.on_reputation_event_from(ReputationEventType::Trade, player.uuid());
            self.broadcast_entity_event(EntityStatus::VillagerHappy);
        }
        // TODO(raid): vanilla shows splash particles one tick in a hundred during an
        // active raid around the villager.
        let no_offers = self
            .with_villager_offers(|offers| offers.is_empty())
            .unwrap_or(true);
        if no_offers && self.is_trading() {
            self.stop_trading();
        }
    }

    fn ambient_sound(&self) -> Option<SoundEventRef> {
        if self.is_sleeping() {
            None
        } else if self.is_trading() {
            Some(&sound_events::ENTITY_VILLAGER_TRADE)
        } else {
            Some(&sound_events::ENTITY_VILLAGER_AMBIENT)
        }
    }

    fn remove_when_far_away(&self, _dist_sqr: f64) -> bool {
        false
    }

    fn mob_can_be_leashed(&self) -> bool {
        false
    }

    /// Vanilla `wantsToPickUp`: picked-up items, food and the profession's wishes, if
    /// they fit.
    fn wants_to_pick_up(&self, item_stack: &ItemStack) -> bool {
        (REGISTRY
            .items
            .is_in_tag(item_stack.item(), &ItemTag::VILLAGER_PICKS_UP)
            || item_stack.has(VILLAGER_FOOD)
            || ai::VillagerAi::requested_items(self.villager_data().profession())
                .any(|item| item_stack.is(item)))
            && self.can_add_to_inventory(item_stack)
    }

    /// Vanilla `pickUpItem`: into the inventory (vanilla `InventoryCarrier.pickUpItem`).
    fn pick_up_item(&self, world: &Arc<World>, item_entity: &ItemEntity) {
        if self.wants_to_pick_up(&item_entity.get_item()) {
            self.pick_up_into_inventory(world, item_entity);
        }
    }

    /// Vanilla `Villager.mobInteract`.
    fn mob_interact(&self, player: &Player, hand: InteractionHand) -> InteractionResult {
        let holds_spawn_egg = player
            .inventory
            .lock()
            .get_item_in_hand(hand)
            .is(&vanilla_items::VILLAGER_SPAWN_EGG);
        if holds_spawn_egg
            || !LivingEntity::is_alive(self)
            || self.is_trading()
            || self.is_sleeping()
        {
            return AgeableMob::mob_interact_ageable(self, player, hand);
        }
        if AgeableMob::is_baby(self) {
            self.set_unhappy();
            return InteractionResult::Success;
        }
        let no_offers = self
            .with_villager_offers(|offers| offers.is_empty())
            .unwrap_or(true);
        if hand == InteractionHand::MainHand {
            if no_offers {
                self.set_unhappy();
            }
            player.award_custom_stat(&vanilla_custom_stats::TALKED_TO_VILLAGER);
        }
        if no_offers {
            return InteractionResult::Consume;
        }
        let Some(trading_player) = self
            .level()
            .and_then(|world| world.players.get_by_entity_id(player.id()))
        else {
            return InteractionResult::Consume;
        };
        self.start_trading(&trading_player);
        InteractionResult::Success
    }

    /// Vanilla `Villager.finalizeSpawn`: a bred baby is jobless, and the type follows
    /// the biome.
    fn finalize_spawn(
        &self,
        level: &dyn ServerLevelAccessor,
        difficulty: DifficultyInstance,
        spawn_reason: EntitySpawnReason,
        group_data: Option<SpawnGroupData>,
    ) -> Option<SpawnGroupData> {
        if spawn_reason == EntitySpawnReason::Breeding {
            self.set_villager_data(
                self.villager_data()
                    .with_profession(&vanilla_villager_professions::NONE),
            );
        }
        if let Some(world) = self.level() {
            self.finalize_villager_type(&world, self.block_position());
        }
        // Vanilla `AbstractVillager.finalizeSpawn`: never a baby by default.
        let group_data = group_data.or(Some(SpawnGroupData::AgeableMob(
            AgeableMobGroupData::with_should_spawn_baby(false),
        )));
        self.finalize_spawn_ageable_mob(level, difficulty, spawn_reason, group_data)
    }
}

impl PathfinderMob for VillagerEntity {}
