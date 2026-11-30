//! Vanilla `ZombieVillager`: a villager a zombie killed, which keeps its profession,
//! trades and gossip. A golden apple fed while it is weakened cures it back into a
//! villager after three to five minutes.

#[cfg(test)]
mod tests;

use std::sync::{Arc, Weak};

use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::{NbtCompound, NbtTag};
use steel_macros::entity_behavior;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::data_components::vanilla_components::VILLAGER_VARIANT;
use steel_registry::enchantment_effect::EnchantmentEffectComponent;
use steel_registry::entity_type::{
    EntityAttachmentPoint, EntityAttachments, EntityDimensions, EntityTypeRef,
};
use steel_registry::item_stack::ItemStack;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_block_tags::BlockTag;
use steel_registry::vanilla_entity_data::ZombieVillagerEntityData;
use steel_registry::{
    level_events, sound_events, vanilla_entities, vanilla_items, vanilla_mob_effects,
};
use steel_utils::entity_events::EntityStatus;
use steel_utils::locks::SyncMutex;
use steel_utils::nbt::NbtValueInput as _;
use steel_utils::types::InteractionHand;
use steel_utils::{
    BlockPos, BlockStateId, Downcast as _, DowncastType, DowncastTypeKey, UuidExt as _,
};
use uuid::Uuid;

use super::{goals, zombie_dimensions};
use crate::behavior::InteractionResult;
use crate::entity::ai::gossip::GossipContainer;
use crate::entity::damage::DamageSource;
use crate::entity::entities::VillagerEntity;
use crate::entity::entities::mobs::npc::AbstractVillager as _;
use crate::entity::entities::mobs::npc::villager::{ReputationEventType, VillagerData};
use crate::entity::tamable_animal::runtime_random;
use crate::entity::zombie::{BABY_HEIGHT, BABY_WIDTH, ZombieBase, zombie_entity};
use crate::entity::{
    ConversionParams, Entity, EntityBase, EntityBaseLoad, EntityPose, EntitySpawnReason,
    LivingEntity, LivingEntityBase, Mob, MobBase, MobEffectInstance, Monster, SpawnGroupData,
    SpawnRule, Zombie, ZombieGroupData,
};
use crate::inventory::container::Container as _;
use crate::player::Player;
use crate::trading::MerchantOffers;
use crate::world::{DifficultyInstance, ServerLevelAccessor, World};

const VILLAGER_DATA_TAG: &str = "VillagerData";
const VILLAGER_DATA_FINALIZED_TAG: &str = "VillagerDataFinalized";
const OFFERS_TAG: &str = "Offers";
const GOSSIPS_TAG: &str = "Gossips";
const CONVERSION_TIME_TAG: &str = "ConversionTime";
const CONVERSION_PLAYER_TAG: &str = "ConversionPlayer";
const XP_TAG: &str = "Xp";

/// Vanilla `VILLAGER_CONVERSION_WAIT_MIN`/`MAX`: curing takes this many ticks.
const VILLAGER_CONVERSION_WAIT_MIN: i32 = 3600;
const VILLAGER_CONVERSION_WAIT_MAX: i32 = 6000;
/// Vanilla `NOT_CONVERTING`.
const NOT_CONVERTING: i32 = -1;
/// Vanilla `getConversionProgress`: one tick in a hundred, up to 14 curing blocks within
/// 4 blocks each speed the cure by a tick with a 30% chance.
const SPECIAL_BLOCK_SCAN_CHANCE: f32 = 0.01;
const MAX_SPECIAL_BLOCKS_COUNT: i32 = 14;
const SPECIAL_BLOCK_RADIUS: i32 = 4;
const SPECIAL_BLOCK_SPEEDUP_CHANCE: f32 = 0.3;
/// Vanilla `finishConversion`: the cured villager feels sick for ten seconds.
const CURED_NAUSEA_TICKS: i32 = 200;

const STEP_SOUND_VOLUME: f32 = 0.15;
const STEP_SOUND_PITCH: f32 = 1.0;
/// Vanilla `getVoicePitch`: a baby's voice centres on 2.0, an adult's on 1.0.
const BABY_VOICE_PITCH: f32 = 2.0;
const ADULT_VOICE_PITCH: f32 = 1.0;
const VOICE_PITCH_SPREAD: f32 = 0.2;
const BABY_EYE_HEIGHT: f32 = 0.67;
const BABY_VEHICLE_ATTACHMENTS: [EntityAttachmentPoint; 1] =
    [EntityAttachmentPoint::new(0.0, 0.125, 0.0)];
const BABY_DIMENSIONS: EntityDimensions = EntityDimensions::new_with_attachments(
    BABY_WIDTH,
    BABY_HEIGHT,
    BABY_EYE_HEIGHT,
    EntityAttachments::new(&[], &BABY_VEHICLE_ATTACHMENTS, &[], &[]),
);

/// What the zombie villager remembers of its villager life, and its cure.
#[derive(Debug)]
struct ZombieVillagerState {
    /// Ticks left of the cure; [`NOT_CONVERTING`] when not curing.
    conversion_time: i32,
    /// The player who fed the golden apple.
    conversion_starter: Option<Uuid>,
    gossips: Option<GossipContainer>,
    offers: Option<MerchantOffers>,
    villager_xp: i32,
}

/// Vanilla `ZombieVillager`.
#[entity_behavior(class = "ZombieVillager", spawn_rule)]
pub struct ZombieVillagerEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    zombie_base: ZombieBase,
    entity_data: SyncMutex<ZombieVillagerEntityData>,
    state: SyncMutex<ZombieVillagerState>,
}

// SAFETY: The owner-scoped type key uniquely identifies ZombieVillagerEntity.
unsafe impl DowncastType for ZombieVillagerEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/zombie_villager");
}

impl ZombieVillagerEntity {
    pub(crate) const SPAWN_RULE: SpawnRule = <Self as Monster>::check_monster_spawn_rules;

    /// Creates a new zombie villager with a random profession.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Loads a saved zombie villager.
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
        let mut entity_data = ZombieVillagerEntityData::new(&mut runtime_random());
        living_base.initialize_synced_data(&mut entity_data);
        ZombieBase::register_goals(&mob_base, goals::TURTLE_EGG_SOUNDS);
        ZombieBase::add_behaviour_goals(&mob_base);

        let zombie_villager = Self {
            base,
            entity_type,
            living_base,
            mob_base,
            zombie_base: ZombieBase::new(),
            entity_data: SyncMutex::new(entity_data),
            state: SyncMutex::new(ZombieVillagerState {
                conversion_time: NOT_CONVERTING,
                conversion_starter: None,
                gossips: None,
                offers: None,
                villager_xp: 0,
            }),
        };
        zombie_villager.set_xp_reward(zombie_villager.default_xp_reward_monster());
        zombie_villager
    }

    /// The type, profession and level of the villager it was.
    #[must_use]
    pub fn villager_data(&self) -> VillagerData {
        VillagerData::from_synced(*self.entity_data.lock().villager_data.get())
    }

    /// Vanilla `setVillagerData`: a new profession forgets the old offers.
    pub fn set_villager_data(&self, data: VillagerData) {
        if self.villager_data().profession().key != data.profession().key {
            self.state.lock().offers = None;
        }
        self.entity_data.lock().villager_data.set(data.to_synced());
    }

    /// Whether the type no longer follows the biome.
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

    /// The trading experience of the villager it was.
    #[must_use]
    pub fn villager_xp(&self) -> i32 {
        self.state.lock().villager_xp
    }

    /// Sets the trading experience.
    pub fn set_villager_xp(&self, xp: i32) {
        self.state.lock().villager_xp = xp;
    }

    /// Vanilla `setGossips`.
    pub fn set_gossips(&self, gossips: GossipContainer) {
        self.state.lock().gossips = Some(gossips);
    }

    /// The gossip of the villager it was, if it was one.
    #[must_use]
    pub fn gossips(&self) -> Option<GossipContainer> {
        self.state.lock().gossips.clone()
    }

    /// Vanilla `setTradeOffers`.
    pub fn set_trade_offers(&self, offers: MerchantOffers) {
        self.state.lock().offers = Some(offers);
    }

    /// The offers of the villager it was, if any were rolled.
    #[must_use]
    pub fn trade_offers(&self) -> Option<MerchantOffers> {
        self.state.lock().offers.clone()
    }

    /// Vanilla `isConverting`: whether it is being cured (synced).
    #[must_use]
    pub fn is_converting(&self) -> bool {
        *self.entity_data.lock().converting.get()
    }

    /// Ticks left of the cure.
    #[must_use]
    pub fn villager_conversion_time(&self) -> i32 {
        self.state.lock().conversion_time
    }

    /// Vanilla `setVillagerConversionTime`.
    pub fn set_villager_conversion_time(&self, time: i32) {
        self.state.lock().conversion_time = time;
    }

    /// The player who started the cure.
    #[must_use]
    pub fn conversion_starter(&self) -> Option<Uuid> {
        self.state.lock().conversion_starter
    }

    /// Vanilla `startConverting`, plus the cure sound for nearby players.
    fn start_converting(&self, player: Option<Uuid>, time: i32) {
        self.begin_conversion(player, time);
        self.broadcast_entity_event(EntityStatus::ZombieConverting);
    }

    /// Vanilla `startConverting` without the sound, which a loading entity has nobody to
    /// play to: the weakness gives way to strength for the whole cure.
    fn begin_conversion(&self, player: Option<Uuid>, time: i32) {
        {
            let mut state = self.state.lock();
            state.conversion_starter = player;
            state.conversion_time = time;
        }
        self.entity_data.lock().converting.set(true);
        let _ = self.remove_mob_effect(vanilla_mob_effects::WEAKNESS);
        let difficulty = self
            .level()
            .map_or_else(Default::default, |world| world.difficulty());
        let amplifier = (difficulty as i32 - 1).min(0);
        let _ = self.add_mob_effect(MobEffectInstance::with_duration(
            vanilla_mob_effects::STRENGTH,
            time,
            amplifier,
        ));
    }

    /// Vanilla `ZombieVillager.mobInteract`: a golden apple starts the cure of a
    /// weakened zombie villager.
    fn interact_zombie_villager(
        &self,
        player: &Player,
        hand: InteractionHand,
    ) -> InteractionResult {
        let holds_golden_apple = player
            .inventory
            .lock()
            .get_item_in_hand(hand)
            .is(&vanilla_items::GOLDEN_APPLE);
        if !holds_golden_apple {
            return InteractionResult::Pass;
        }
        if !self.has_mob_effect(vanilla_mob_effects::WEAKNESS) {
            return InteractionResult::Consume;
        }
        consume_held_item(player, hand);
        let time = rand::random_range(VILLAGER_CONVERSION_WAIT_MIN..=VILLAGER_CONVERSION_WAIT_MAX);
        self.start_converting(Some(player.uuid()), time);
        InteractionResult::SuccessServer
    }

    /// Vanilla `ZombieVillager.tick`'s cure countdown, ahead of the zombie tick.
    fn tick_cure(&self) {
        let Some(world) = self.level() else {
            return;
        };
        if !LivingEntity::is_alive(self) || !self.is_converting() {
            return;
        }
        let amount = self.conversion_progress(&world);
        let finished = {
            let mut state = self.state.lock();
            state.conversion_time -= amount;
            state.conversion_time <= 0
        };
        if finished {
            self.finish_conversion(&world);
        }
    }

    /// Vanilla `getConversionProgress`: iron bars and beds nearby speed the cure.
    fn conversion_progress(&self, world: &World) -> i32 {
        let mut amount = 1;
        if rand::random::<f32>() >= SPECIAL_BLOCK_SCAN_CHANCE {
            return amount;
        }
        let position = self.position();
        // Vanilla truncates with `(int)`.
        let (x, y, z) = (position.x as i32, position.y as i32, position.z as i32);
        let mut special_blocks_count = 0;
        'scan: for xx in (x - SPECIAL_BLOCK_RADIUS)..(x + SPECIAL_BLOCK_RADIUS) {
            for yy in (y - SPECIAL_BLOCK_RADIUS)..(y + SPECIAL_BLOCK_RADIUS) {
                for zz in (z - SPECIAL_BLOCK_RADIUS)..(z + SPECIAL_BLOCK_RADIUS) {
                    if special_blocks_count >= MAX_SPECIAL_BLOCKS_COUNT {
                        break 'scan;
                    }
                    let state = world.get_block_state(BlockPos::new(xx, yy, zz));
                    if state
                        .get_block()
                        .has_tag(&BlockTag::SPEEDS_UP_ZOMBIE_VILLAGER_CURING)
                    {
                        if rand::random::<f32>() < SPECIAL_BLOCK_SPEEDUP_CHANCE {
                            amount += 1;
                        }
                        special_blocks_count += 1;
                    }
                }
            }
        }
        amount
    }

    /// Vanilla `finishConversion`: turns back into a villager that remembers its trades
    /// and gossip, and thanks the player who cured it.
    fn finish_conversion(&self, world: &Arc<World>) {
        let finalize = |converted: &dyn Mob| {
            let Some(villager) = converted
                .as_entity_event_source()
                .downcast_ref::<VillagerEntity>()
            else {
                return;
            };
            self.cure_into(world, villager);
        };
        let _ = self.convert_to(
            &vanilla_entities::VILLAGER,
            ConversionParams::single(false, false),
            Some(&finalize),
        );
    }

    /// The body of vanilla `finishConversion`'s callback.
    fn cure_into(&self, world: &Arc<World>, villager: &VillagerEntity) {
        let undropped = self.drop_preserved_equipment_matching(&|stack| {
            !stack.has_enchantment_effect(EnchantmentEffectComponent::PreventArmorChange)
        });
        {
            let mut inventory = villager.abstract_villager_base().inventory().lock();
            for slot in undropped {
                // Vanilla offsets by 300 into `getSlot`, which subtracts it again.
                let index = slot.index_in_type();
                if index < inventory.get_container_size() {
                    inventory.set_item(index, self.equipment_in_slot(slot));
                }
            }
        }
        villager.set_villager_data_finalized(self.villager_data_finalized());
        villager.set_villager_data(self.villager_data());
        let (gossips, offers, villager_xp, starter) = {
            let state = self.state.lock();
            (
                state.gossips.clone(),
                state.offers.clone(),
                state.villager_xp,
                state.conversion_starter,
            )
        };
        if let Some(gossips) = gossips {
            villager.with_gossips(|current| *current = gossips);
        }
        if let Some(offers) = offers {
            villager.abstract_villager_base().set_offers(Some(offers));
        }
        villager.set_villager_xp(villager_xp);
        let difficulty = world.get_current_difficulty_at(villager.block_position());
        let _ = villager.finalize_spawn(world, difficulty, EntitySpawnReason::Conversion, None);
        villager.refresh_brain(world);
        if let Some(player) = starter.and_then(|uuid| world.players.get_by_uuid(&uuid)) {
            // TODO(advancements): vanilla fires `cured_zombie_villager` here.
            villager
                .on_reputation_event_from(ReputationEventType::ZombieVillagerCured, player.uuid());
        }
        let _ = villager.add_mob_effect(MobEffectInstance::with_duration(
            vanilla_mob_effects::NAUSEA,
            CURED_NAUSEA_TICKS,
            0,
        ));
        if !self.is_silent() {
            world.level_event(
                level_events::SOUND_ZOMBIE_CONVERTED,
                self.block_position(),
                0,
                None,
            );
        }
    }

    /// Vanilla `Zombie.convertVillagerToZombieVillager`: `killer` turns `villager` into a
    /// zombie villager that keeps its gear, profession, gossip, trades and experience.
    /// Returns whether the conversion happened.
    pub(crate) fn convert_villager(killer: &dyn Zombie, villager: &VillagerEntity) -> bool {
        let Some(world) = villager.level() else {
            return false;
        };
        let finalize = |converted: &dyn Mob| {
            let Some(zombie_villager) = converted.as_entity_event_source().downcast_ref::<Self>()
            else {
                return;
            };
            zombie_villager.set_villager_data_finalized(villager.villager_data_finalized());
            let difficulty = world.get_current_difficulty_at(zombie_villager.block_position());
            let _ = zombie_villager.finalize_spawn(
                &world,
                difficulty,
                EntitySpawnReason::Conversion,
                Some(SpawnGroupData::Zombie(ZombieGroupData {
                    is_baby: false,
                    can_spawn_jockey: true,
                })),
            );
            zombie_villager.set_villager_data(villager.villager_data());
            zombie_villager.set_gossips(villager.with_gossips(|gossips| gossips.clone()));
            if let Some(offers) = villager.with_villager_offers(|offers| offers.clone()) {
                zombie_villager.set_trade_offers(offers);
            }
            zombie_villager.set_villager_xp(villager.villager_xp());
            if !killer.is_silent() {
                world.level_event(
                    level_events::SOUND_ZOMBIE_INFECTED,
                    killer.block_position(),
                    0,
                    None,
                );
            }
        };
        villager
            .convert_to(
                &vanilla_entities::ZOMBIE_VILLAGER,
                ConversionParams::single(true, true),
                Some(&finalize),
            )
            .is_some()
    }

    /// Vanilla `ZombieVillager.finalizeSpawn`: settles the type, then spawns as a zombie.
    fn finalize_spawn_zombie_villager(
        &self,
        level: &dyn ServerLevelAccessor,
        difficulty: DifficultyInstance,
        spawn_reason: EntitySpawnReason,
        group_data: Option<SpawnGroupData>,
    ) -> Option<SpawnGroupData> {
        self.finalize_villager_type(&level.get_level(), self.block_position());
        self.finalize_spawn_zombie(level, difficulty, spawn_reason, group_data)
    }

    fn save_zombie_villager(&self, nbt: &mut NbtCompound) {
        nbt.insert(VILLAGER_DATA_TAG, self.villager_data().to_nbt());
        nbt.insert(VILLAGER_DATA_FINALIZED_TAG, self.villager_data_finalized());
        let converting = self.is_converting();
        let state = self.state.lock();
        if let Some(offers) = &state.offers {
            nbt.insert(OFFERS_TAG, offers.to_nbt());
        }
        if let Some(gossips) = &state.gossips {
            nbt.insert(GOSSIPS_TAG, gossips.to_nbt());
        }
        let conversion_time = if converting {
            state.conversion_time
        } else {
            NOT_CONVERTING
        };
        nbt.insert(CONVERSION_TIME_TAG, conversion_time);
        if let Some(starter) = state.conversion_starter {
            nbt.insert(
                CONVERSION_PLAYER_TAG,
                NbtTag::IntArray(starter.to_int_array().to_vec()),
            );
        }
        nbt.insert(XP_TAG, state.villager_xp);
    }

    fn load_zombie_villager(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        let data = nbt
            .compound(VILLAGER_DATA_TAG)
            .map(|data| VillagerData::from_nbt(&data));
        let finalized = nbt
            .byte_value(VILLAGER_DATA_FINALIZED_TAG)
            .is_some_and(|value| value != 0);
        if finalized || data.is_some() {
            self.set_villager_data_finalized(true);
            let data = data.unwrap_or_else(|| {
                VillagerData::from_synced(
                    *ZombieVillagerEntityData::new(&mut runtime_random())
                        .villager_data
                        .get(),
                )
            });
            self.entity_data.lock().villager_data.set(data.to_synced());
        }
        {
            let mut state = self.state.lock();
            state.offers = nbt
                .compound(OFFERS_TAG)
                .and_then(|offers| MerchantOffers::from_nbt(&offers));
            state.gossips = nbt
                .list(GOSSIPS_TAG)
                .and_then(|list| GossipContainer::from_nbt(&list));
        }
        let conversion_time = nbt.int_value(CONVERSION_TIME_TAG).unwrap_or(NOT_CONVERTING);
        if conversion_time == NOT_CONVERTING {
            self.entity_data.lock().converting.set(false);
            self.state.lock().conversion_time = NOT_CONVERTING;
        } else {
            let starter = nbt
                .int_array(CONVERSION_PLAYER_TAG)
                .and_then(|ints| Uuid::from_int_array(&ints));
            self.begin_conversion(starter, conversion_time);
        }
        self.state.lock().villager_xp = nbt.int_value(XP_TAG).unwrap_or(0);
    }
}

/// Vanilla `ItemStack.consume(1, player)`: one of the held item, unless the player has
/// infinite materials.
fn consume_held_item(player: &Player, hand: InteractionHand) {
    let has_infinite_materials = player.has_infinite_materials();
    let mut inventory = player.inventory.lock();
    inventory
        .get_item_in_hand_mut(hand)
        .consume(1, has_infinite_materials);
    inventory.set_changed();
}

zombie_entity! {
    ZombieVillagerEntity;
    entity {
        fn dimensions_for_pose(&self, _pose: EntityPose) -> EntityDimensions {
            zombie_dimensions(self, BABY_DIMENSIONS)
        }

        fn play_step_sound(&self, _pos: BlockPos, _state: BlockStateId) {
            self.play_sound(
                &sound_events::ENTITY_ZOMBIE_VILLAGER_STEP,
                STEP_SOUND_VOLUME,
                STEP_SOUND_PITCH,
            );
        }

        /// Vanilla `applyImplicitComponent`: a villager variant sets and settles the type.
        fn apply_implicit_item_components(&self, item_stack: &ItemStack) {
            if let Some(variant) = item_stack.get(VILLAGER_VARIANT) {
                self.set_villager_data(self.villager_data().with_type(variant.value()));
                self.set_villager_data_finalized(true);
            }
        }
    }
    living {
        fn hurt_sound(&self, _source: &DamageSource) -> Option<SoundEventRef> {
            Some(&sound_events::ENTITY_ZOMBIE_VILLAGER_HURT)
        }

        fn death_sound(&self) -> Option<SoundEventRef> {
            Some(&sound_events::ENTITY_ZOMBIE_VILLAGER_DEATH)
        }

        fn voice_pitch(&self) -> f32 {
            let centre = if LivingEntity::is_baby(self) {
                BABY_VOICE_PITCH
            } else {
                ADULT_VOICE_PITCH
            };
            (rand::random::<f32>() - rand::random::<f32>()) * VOICE_PITCH_SPREAD + centre
        }
    }
    mob {
        fn ambient_sound(&self) -> Option<SoundEventRef> {
            Some(&sound_events::ENTITY_ZOMBIE_VILLAGER_AMBIENT)
        }

        fn mob_interact(&self, player: &Player, hand: InteractionHand) -> InteractionResult {
            self.interact_zombie_villager(player, hand)
        }

        /// Vanilla `removeWhenFarAway`: never while curing or after trading.
        fn remove_when_far_away(&self, _dist_sqr: f64) -> bool {
            !self.is_converting() && self.villager_xp() == 0
        }

        fn finalize_spawn(
            &self,
            level: &dyn ServerLevelAccessor,
            difficulty: DifficultyInstance,
            spawn_reason: EntitySpawnReason,
            group_data: Option<SpawnGroupData>,
        ) -> Option<SpawnGroupData> {
            self.finalize_spawn_zombie_villager(level, difficulty, spawn_reason, group_data)
        }
    }
    zombie {
        fn converts_in_water(&self) -> bool {
            false
        }

        fn zombie_pre_tick(&self) {
            self.tick_cure();
        }

        fn save_zombie_extra(&self, nbt: &mut NbtCompound) {
            self.save_zombie_villager(nbt);
        }

        fn load_zombie_extra(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
            self.load_zombie_villager(nbt);
        }
    }
}
