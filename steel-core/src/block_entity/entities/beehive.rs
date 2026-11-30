//! Vanilla `BeehiveBlockEntity`: the bees living in a beehive or bee nest.

use std::mem;
use std::sync::{Arc, Weak};

use glam::DVec3;
use simdnbt::borrow::{BaseNbtCompound as BorrowedNbtCompound, NbtCompound as NbtCompoundView};
use simdnbt::owned::{NbtCompound, NbtTag};
use simdnbt::{FromNbtTag as _, ToNbtTag as _};
use steel_protocol::packets::game::SoundSource;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::blocks::properties::BlockStateProperties;
use steel_registry::data_components::DataComponentMap;
use steel_registry::data_components::components::{BeehiveOccupant, Bees, CustomData, EntityData};
use steel_registry::data_components::vanilla_components::BEES;
use steel_registry::vanilla_block_tags::BlockTag;
use steel_registry::vanilla_entity_type_tags::EntityTypeTag;
use steel_registry::{
    REGISTRY, TaggedRegistryExt as _, sound_events, vanilla_block_entity_types, vanilla_blocks,
    vanilla_entities, vanilla_game_events,
};
use steel_utils::types::UpdateFlags;
use steel_utils::{
    BlockPos, BlockStateId, Downcast as _, DowncastType, DowncastTypeKey, locks::SyncMutex,
};

use crate::behavior::blocks::CampfireBlock;
use crate::behavior::{BLOCK_BEHAVIORS, BlockCollisionContext};
use crate::block_entity::{BlockEntity, BlockEntityBase, ImplicitComponentGetter};
use crate::entity::entities::BeeEntity;
use crate::entity::{
    AgeableMob as _, Animal as _, Entity, EntitySpawnReason, Mob as _, RemovalReason, SharedEntity,
    load_entity_recursive_owned,
};
use crate::player::Player;
use crate::world::World;
use crate::world::game_event::GameEventContext;

/// Vanilla `MAX_OCCUPANTS`.
pub const BEEHIVE_MAX_OCCUPANTS: usize = 3;
/// Vanilla `MIN_OCCUPATION_TICKS_NECTARLESS`.
pub const BEEHIVE_MIN_OCCUPATION_TICKS_NECTARLESS: i32 = 600;
/// Vanilla `MIN_OCCUPATION_TICKS_NECTAR`.
const MIN_OCCUPATION_TICKS_NECTAR: i32 = 2400;
/// Vanilla `MIN_TICKS_BEFORE_REENTERING_HIVE`: sedated bees keep out this long.
const MIN_TICKS_BEFORE_REENTERING_HIVE: i32 = 400;
/// Vanilla `emptyAllLivingFromHive`: released bees this close to the player, squared,
/// react to them.
const PLAYER_REACTION_DISTANCE_SQR: f64 = 16.0;
/// Vanilla `BeehiveBlock.MAX_HONEY_LEVELS`.
const MAX_HONEY_LEVEL: u8 = 5;
/// Vanilla `releaseOccupant`: one honey delivery in this many adds two levels.
const DOUBLE_HONEY_CHANCE: u32 = 100;
/// Vanilla `releaseOccupant`: a bee without a flower learns the hive's this often.
const FLOWER_HANDOFF_CHANCE: f32 = 0.9;
/// Vanilla `releaseOccupant`: released bees appear this far out of the front, plus half
/// their width.
const EXIT_OFFSET: f64 = 0.55;
/// Vanilla `serverTick`: a busy hive hums with this chance each tick.
const WORK_SOUND_CHANCE: f64 = 0.005;
const SOUND_VOLUME: f32 = 1.0;
const SOUND_PITCH: f32 = 1.0;
const TAG_BEES: &str = "bees";
const TAG_FLOWER_POS: &str = "flower_pos";
const TAG_HAS_NECTAR: &str = "HasNectar";
/// Vanilla `IGNORED_BEE_TAGS`: entity data a bee leaves behind when it enters a hive.
const IGNORED_BEE_TAGS: [&str; 25] = [
    "Air",
    "drop_chances",
    "equipment",
    "Brain",
    "CanPickUpLoot",
    "DeathTime",
    "fall_distance",
    "FallFlying",
    "Fire",
    "HurtTime",
    "LeftHanded",
    "Motion",
    "NoGravity",
    "OnGround",
    "PortalCooldown",
    "Pos",
    "Rotation",
    "sleeping_pos",
    "CannotEnterHiveTicks",
    "TicksSincePollination",
    "CropsGrownSincePollination",
    "hive_pos",
    "Passengers",
    "leash",
    "UUID",
];

/// Why bees leave a hive (vanilla `BeeReleaseStatus`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BeeReleaseStatus {
    /// A bee drops off its nectar, raising the honey level.
    HoneyDelivered,
    /// A bee leaves after its stay.
    BeeReleased,
    /// Bees are driven out, at any time and through a blocked front.
    Emergency,
}

/// Vanilla `BeeData`: an occupant whose stay keeps counting.
#[derive(Clone)]
struct BeeData {
    occupant: BeehiveOccupant,
    ticks_in_hive: i32,
}

impl BeeData {
    const fn new(occupant: BeehiveOccupant) -> Self {
        let ticks_in_hive = occupant.ticks_in_hive();
        Self {
            occupant,
            ticks_in_hive,
        }
    }

    /// Vanilla `tick`: counts the tick, reporting whether the stay was already over.
    const fn tick(&mut self) -> bool {
        let stay_over = self.ticks_in_hive > self.occupant.min_ticks_in_hive();
        self.ticks_in_hive += 1;
        stay_over
    }

    fn to_occupant(&self) -> BeehiveOccupant {
        BeehiveOccupant::new(
            self.occupant.entity_data().clone(),
            self.ticks_in_hive,
            self.occupant.min_ticks_in_hive(),
        )
    }

    fn has_nectar(&self) -> bool {
        has_nectar(self.occupant.entity_data().data().as_compound())
    }
}

fn has_nectar(entity_data: &NbtCompound) -> bool {
    entity_data
        .byte(TAG_HAS_NECTAR)
        .is_some_and(|value| value != 0)
}

struct BeehiveState {
    stored: Vec<BeeData>,
    saved_flower_pos: Option<BlockPos>,
}

/// Beehive and bee nest block entity.
pub struct BeehiveBlockEntity {
    base: BlockEntityBase,
    state: SyncMutex<BeehiveState>,
}

// SAFETY: This key is owned by Steel and uniquely identifies `BeehiveBlockEntity`.
unsafe impl DowncastType for BeehiveBlockEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:block_entity/beehive");
}

impl BeehiveBlockEntity {
    /// Creates a new beehive block entity.
    #[must_use]
    pub fn new(level: Weak<World>, pos: BlockPos, state: BlockStateId) -> Self {
        Self {
            base: BlockEntityBase::new(&vanilla_block_entity_types::BEEHIVE, level, pos, state),
            state: SyncMutex::new(BeehiveState {
                stored: Vec::new(),
                saved_flower_pos: None,
            }),
        }
    }

    /// Runs `f` on the hive at `pos`, if there is one.
    pub fn with_at<R>(world: &World, pos: BlockPos, f: impl FnOnce(&Self) -> R) -> Option<R> {
        let block_entity = world.get_block_entity(pos)?;
        let hive = block_entity.downcast_ref::<Self>()?;
        Some(f(hive))
    }

    /// Vanilla `isFireNearby`: fire in the 3x3x3 cube around the hive.
    #[must_use]
    pub fn is_fire_nearby(&self) -> bool {
        let Some(world) = self.get_level() else {
            return false;
        };
        let pos = self.get_block_pos();
        BlockPos::between_closed(pos.offset(-1, -1, -1), pos.offset(1, 1, 1))
            .any(|pos| world.get_block_state(pos).get_block() == &vanilla_blocks::FIRE)
    }

    /// Whether the hive holds no bees.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.state.lock().stored.is_empty()
    }

    /// Whether the hive holds as many bees as it can.
    #[must_use]
    pub fn is_full(&self) -> bool {
        self.state.lock().stored.len() == BEEHIVE_MAX_OCCUPANTS
    }

    /// How many bees the hive holds.
    #[must_use]
    pub fn occupant_count(&self) -> usize {
        self.state.lock().stored.len()
    }

    /// The flower the hive remembers.
    #[must_use]
    pub fn saved_flower_pos(&self) -> Option<BlockPos> {
        self.state.lock().saved_flower_pos
    }

    /// Vanilla `getBees`: the occupants with their stays so far.
    #[must_use]
    pub fn occupants(&self) -> Vec<BeehiveOccupant> {
        self.state
            .lock()
            .stored
            .iter()
            .map(BeeData::to_occupant)
            .collect()
    }

    /// Vanilla `emptyAllLivingFromHive`: releases every bee that can leave; those near
    /// `player` go for them, unless smoke calms them into keeping out of the hive.
    pub fn empty_all_living_from_hive(
        &self,
        player: Option<&Player>,
        state: BlockStateId,
        release_status: BeeReleaseStatus,
    ) {
        let released = self.release_all_occupants(state, release_status);
        let Some(player) = player else {
            return;
        };
        let Some(player_entity) = self
            .get_level()
            .and_then(|world| world.get_entity_by_id(player.id()))
        else {
            return;
        };
        for entity in &released {
            let Some(bee) = entity.downcast_ref::<BeeEntity>() else {
                continue;
            };
            if player.position().distance_squared(entity.position()) > PLAYER_REACTION_DISTANCE_SQR
            {
                continue;
            }
            if self.is_sedated() {
                bee.set_stay_out_of_hive_countdown(MIN_TICKS_BEFORE_REENTERING_HIVE);
            } else {
                let _ = bee.set_target(Some(&player_entity));
            }
        }
    }

    /// Vanilla `releaseAllOccupants`.
    fn release_all_occupants(
        &self,
        state: BlockStateId,
        release_status: BeeReleaseStatus,
    ) -> Vec<SharedEntity> {
        let Some(world) = self.get_level() else {
            return Vec::new();
        };
        let pos = self.get_block_pos();
        let (stored, saved_flower_pos) = {
            let mut hive = self.state.lock();
            (mem::take(&mut hive.stored), hive.saved_flower_pos)
        };
        let mut spawned = Vec::new();
        let kept = stored
            .into_iter()
            .filter(|data| {
                !Self::release_occupant(
                    &world,
                    pos,
                    state,
                    &data.to_occupant(),
                    Some(&mut spawned),
                    release_status,
                    saved_flower_pos,
                )
            })
            .collect();
        self.restore_kept(kept);
        if !spawned.is_empty() {
            self.base().set_changed();
        }
        spawned
    }

    /// Puts back the bees that stayed, ahead of any that arrived meanwhile.
    fn restore_kept(&self, mut kept: Vec<BeeData>) {
        let mut hive = self.state.lock();
        kept.append(&mut hive.stored);
        hive.stored = kept;
    }

    /// Vanilla `isSedated`: campfire smoke rises into the hive.
    #[must_use]
    pub fn is_sedated(&self) -> bool {
        self.get_level()
            .is_some_and(|world| CampfireBlock::is_smokey_pos(world.as_ref(), self.get_block_pos()))
    }

    /// Vanilla `addOccupant`: takes `bee` in, if there is room.
    pub fn add_occupant(&self, bee: &BeeEntity) {
        if self.occupant_count() >= BEEHIVE_MAX_OCCUPANTS {
            return;
        }
        bee.stop_riding();
        bee.eject_passengers();
        if let Some(leashable) = bee.as_leashable() {
            leashable.drop_leash();
        }
        let Some(occupant) = Self::occupant_of(bee) else {
            return;
        };
        self.store_bee(occupant);
        if let Some(world) = self.get_level() {
            if let Some(flower_pos) = bee.saved_flower_pos() {
                let mut hive = self.state.lock();
                if hive.saved_flower_pos.is_none() || rand::random::<bool>() {
                    hive.saved_flower_pos = Some(flower_pos);
                }
            }
            let pos = self.get_block_pos();
            // Vanilla plays the entry sound at the hive's corner, not its center.
            world.play_sound_at(
                &sound_events::BLOCK_BEEHIVE_ENTER,
                SoundSource::Blocks,
                DVec3::new(f64::from(pos.x()), f64::from(pos.y()), f64::from(pos.z())),
                SOUND_VOLUME,
                SOUND_PITCH,
                None,
            );
            world.game_event(
                &vanilla_game_events::BLOCK_CHANGE,
                pos,
                &GameEventContext::new(Some(bee), Some(self.get_block_state())),
            );
        }
        bee.set_removed(RemovalReason::Discarded);
        self.base().set_changed();
    }

    /// Vanilla `Occupant.of`: `entity` as an occupant that just arrived, its saved data
    /// without [`IGNORED_BEE_TAGS`]. It stays longer when it brought nectar.
    ///
    /// Steel's `nbt_for_data_compare` is vanilla `Entity.saveWithoutId`.
    #[must_use]
    pub fn occupant_of(entity: &dyn Entity) -> Option<BeehiveOccupant> {
        let mut entity_tag = entity.nbt_for_data_compare();
        for tag in IGNORED_BEE_TAGS {
            entity_tag.remove(tag);
        }
        let min_ticks_in_hive = if has_nectar(&entity_tag) {
            MIN_OCCUPATION_TICKS_NECTAR
        } else {
            BEEHIVE_MIN_OCCUPATION_TICKS_NECTARLESS
        };
        let data = CustomData::try_from_compound(entity_tag)?;
        Some(BeehiveOccupant::new(
            EntityData::new(entity.entity_type(), data),
            0,
            min_ticks_in_hive,
        ))
    }

    /// Vanilla `storeBee`.
    pub fn store_bee(&self, occupant: BeehiveOccupant) {
        self.state.lock().stored.push(BeeData::new(occupant));
    }

    /// Vanilla `storeBee(Occupant.create(ticksInHive))`: a worldgen bee part way through
    /// its stay.
    pub fn store_worldgen_bee(&self, ticks_in_hive: i32) {
        let Some(data) = CustomData::try_from_compound(NbtCompound::new()) else {
            return;
        };
        self.store_bee(BeehiveOccupant::new(
            EntityData::new(&vanilla_entities::BEE, data),
            ticks_in_hive,
            BEEHIVE_MIN_OCCUPATION_TICKS_NECTARLESS,
        ));
    }

    /// Vanilla `getHoneyLevel`.
    #[must_use]
    pub fn honey_level(state: BlockStateId) -> u8 {
        state.get_value(&BlockStateProperties::LEVEL_HONEY)
    }

    /// Vanilla `releaseOccupant`: lets `occupant` out in front of the hive, returning
    /// whether it came out.
    fn release_occupant(
        world: &Arc<World>,
        pos: BlockPos,
        state: BlockStateId,
        occupant: &BeehiveOccupant,
        spawned: Option<&mut Vec<SharedEntity>>,
        release_status: BeeReleaseStatus,
        saved_flower_pos: Option<BlockPos>,
    ) -> bool {
        let emergency = release_status == BeeReleaseStatus::Emergency;
        if world.bees_stay_in_hive() && !emergency {
            return false;
        }
        let facing = state.get_value(&BlockStateProperties::HORIZONTAL_FACING);
        let facing_pos = pos.relative(facing);
        let facing_state = world.get_block_state(facing_pos);
        let front_blocked = !BLOCK_BEHAVIORS
            .get_behavior(facing_state.get_block())
            .get_collision_shape(
                facing_state,
                world.as_ref(),
                facing_pos,
                BlockCollisionContext::empty(),
            )
            .is_empty();
        if front_blocked && !emergency {
            return false;
        }

        let Some(entity) = Self::create_entity(world, occupant, pos) else {
            return false;
        };
        if let Some(bee) = entity.downcast_ref::<BeeEntity>() {
            if let Some(saved_flower_pos) = saved_flower_pos
                && !bee.has_saved_flower_pos()
                && rand::random::<f32>() < FLOWER_HANDOFF_CHANCE
            {
                bee.set_saved_flower_pos(saved_flower_pos);
            }
            if release_status == BeeReleaseStatus::HoneyDelivered {
                bee.drop_off_nectar();
                Self::add_honey(world, pos, state);
            }
            if let Some(spawned) = spawned {
                spawned.push(Arc::clone(&entity));
            }
            let dimensions = entity.base().dimensions();
            let delta = if front_blocked {
                0.0
            } else {
                EXIT_OFFSET + f64::from(dimensions.width / 2.0)
            };
            let (step_x, step_z) = facing.offset_xz();
            let spawn = DVec3::new(
                f64::from(pos.x()) + 0.5 + delta * f64::from(step_x),
                f64::from(pos.y()) + 0.5 - f64::from(dimensions.height / 2.0),
                f64::from(pos.z()) + 0.5 + delta * f64::from(step_z),
            );
            let (y_rot, x_rot) = entity.rotation();
            entity.snap_to(spawn, y_rot, x_rot);
        }

        world.play_sound(
            &sound_events::BLOCK_BEEHIVE_EXIT,
            SoundSource::Blocks,
            pos,
            SOUND_VOLUME,
            SOUND_PITCH,
            None,
        );
        world.game_event(
            &vanilla_game_events::BLOCK_CHANGE,
            pos,
            &GameEventContext::new(Some(entity.as_ref()), Some(world.get_block_state(pos))),
        );
        world.try_add_entity(entity).is_ok()
    }

    /// The honey half of vanilla `releaseOccupant`: a delivery raises the level by one,
    /// rarely two, up to the maximum.
    fn add_honey(world: &Arc<World>, pos: BlockPos, state: BlockStateId) {
        if !state.get_block().has_tag(&BlockTag::BEEHIVES)
            || state
                .try_get_value(&BlockStateProperties::LEVEL_HONEY)
                .is_none()
        {
            return;
        }
        let honey_level = Self::honey_level(state);
        if honey_level >= MAX_HONEY_LEVEL {
            return;
        }
        let level_increase = Self::honey_level_increase(
            honey_level,
            rand::random_range(0..DOUBLE_HONEY_CHANCE) == 0,
        );
        world.set_block(
            pos,
            state.set_value(
                &BlockStateProperties::LEVEL_HONEY,
                honey_level + level_increase,
            ),
            UpdateFlags::UPDATE_ALL,
        );
    }

    /// How much a delivery raises `honey_level` by, rarely `double`, capped at the
    /// maximum.
    pub(crate) const fn honey_level_increase(honey_level: u8, double: bool) -> u8 {
        let level_increase = if double { 2 } else { 1 };
        if honey_level + level_increase > MAX_HONEY_LEVEL {
            level_increase - 1
        } else {
            level_increase
        }
    }

    /// Vanilla `Occupant.createEntity`: loads the occupant without
    /// [`IGNORED_BEE_TAGS`]; only `beehive_inhabitors` come back out, floating, and a
    /// bee learns its hive and ages by its stay.
    fn create_entity(
        world: &Arc<World>,
        occupant: &BeehiveOccupant,
        hive_pos: BlockPos,
    ) -> Option<SharedEntity> {
        let entity_data = occupant.entity_data();
        let mut entity_tag = entity_data.data().copy_tag();
        for tag in IGNORED_BEE_TAGS {
            entity_tag.remove(tag);
        }
        entity_tag.insert("id", entity_data.entity_type().key.to_string());
        let loaded =
            load_entity_recursive_owned(world, &entity_tag, EntitySpawnReason::Load, |_| {})?;
        let entity = loaded.root;
        if !REGISTRY
            .entity_types
            .is_in_tag(entity.entity_type(), &EntityTypeTag::BEEHIVE_INHABITORS)
        {
            return None;
        }
        entity.set_no_gravity(true);
        if let Some(bee) = entity.downcast_ref::<BeeEntity>() {
            bee.set_hive_pos(hive_pos);
            Self::set_bee_release_data(occupant.ticks_in_hive(), bee);
        }
        Some(entity)
    }

    /// Vanilla `setBeeReleaseData`: the stay counts towards growing up and cooling off.
    fn set_bee_release_data(ticks_in_hive: i32, bee: &BeeEntity) {
        if !bee.is_age_locked() {
            let age = bee.get_age();
            if age < 0 {
                bee.set_age((age + ticks_in_hive).min(0));
            } else if age > 0 {
                bee.set_age((age - ticks_in_hive).max(0));
            }
        }
        bee.set_in_love_time((bee.in_love_time() - ticks_in_hive).max(0));
    }

    /// Vanilla `tickOccupants`: bees whose stay is over leave, with honey if they brought
    /// nectar.
    fn tick_occupants(&self, world: &Arc<World>, state: BlockStateId) {
        let pos = self.get_block_pos();
        let (stored, saved_flower_pos) = {
            let mut hive = self.state.lock();
            (mem::take(&mut hive.stored), hive.saved_flower_pos)
        };
        let mut changed = false;
        let mut kept = Vec::with_capacity(stored.len());
        for mut data in stored {
            if data.tick() {
                let release_status = if data.has_nectar() {
                    BeeReleaseStatus::HoneyDelivered
                } else {
                    BeeReleaseStatus::BeeReleased
                };
                if Self::release_occupant(
                    world,
                    pos,
                    state,
                    &data.to_occupant(),
                    None,
                    release_status,
                    saved_flower_pos,
                ) {
                    changed = true;
                    continue;
                }
            }
            kept.push(data);
        }
        self.restore_kept(kept);
        if changed {
            self.base().set_changed();
        }
    }

    /// Vanilla `serverTick`.
    fn server_tick(&self, world: &Arc<World>) {
        let state = world.get_block_state(self.get_block_pos());
        self.tick_occupants(world, state);
        if !self.is_empty() && rand::random::<f64>() < WORK_SOUND_CHANCE {
            let pos = self.get_block_pos();
            world.play_sound_at(
                &sound_events::BLOCK_BEEHIVE_WORK,
                SoundSource::Blocks,
                DVec3::new(
                    f64::from(pos.x()) + 0.5,
                    f64::from(pos.y()),
                    f64::from(pos.z()) + 0.5,
                ),
                SOUND_VOLUME,
                SOUND_PITCH,
                None,
            );
        }
    }

    fn replace_occupants(&self, occupants: &[BeehiveOccupant]) {
        self.state.lock().stored = occupants.iter().cloned().map(BeeData::new).collect();
    }
}

impl BlockEntity for BeehiveBlockEntity {
    fn base(&self) -> &BlockEntityBase {
        &self.base
    }

    /// Vanilla `setChanged`: a hive changed beside fire drives its bees out first.
    fn set_changed(&self) {
        if self.is_fire_nearby()
            && let Some(world) = self.get_level()
        {
            self.empty_all_living_from_hive(
                None,
                world.get_block_state(self.get_block_pos()),
                BeeReleaseStatus::Emergency,
            );
        }
        self.base().set_changed();
    }

    fn tick(&self, world: &Arc<World>) {
        self.server_tick(world);
    }

    fn load_additional(&self, nbt: &BorrowedNbtCompound<'_>) {
        let nbt: NbtCompoundView<'_, '_> = nbt.into();
        let bees = nbt
            .get(TAG_BEES)
            .and_then(Bees::from_nbt_tag)
            .unwrap_or_default();
        self.replace_occupants(bees.bees());
        self.state.lock().saved_flower_pos = nbt
            .int_array(TAG_FLOWER_POS)
            .filter(|position| position.len() == 3)
            .map(|position| BlockPos::new(position[0], position[1], position[2]));
    }

    fn save_additional(&self, nbt: &mut NbtCompound) {
        nbt.insert(TAG_BEES, Bees::new(self.occupants()).to_nbt_tag());
        if let Some(pos) = self.saved_flower_pos() {
            nbt.insert(
                TAG_FLOWER_POS,
                NbtTag::IntArray(vec![pos.x(), pos.y(), pos.z()]),
            );
        }
    }

    fn apply_implicit_components(&self, components: &mut ImplicitComponentGetter<'_>) {
        let bees = components.get_or_default(BEES, Bees::empty());
        self.replace_occupants(bees.bees());
    }

    fn collect_implicit_components(&self, components: &mut DataComponentMap) {
        components.set(BEES, Some(Bees::new(self.occupants())));
    }
}
