//! Vault configuration and state, with vanilla's codec field defaults.

use simdnbt::borrow::NbtCompound as NbtCompoundView;
use simdnbt::owned::{NbtCompound, NbtList, NbtTag};
use steel_registry::item_stack::ItemStack;
use steel_registry::vanilla_items;
use steel_utils::nbt::NbtValueInput as _;
use steel_utils::{Identifier, UuidExt as _};
use uuid::Uuid;

use crate::block_entity::player_detector::PlayerDetector;

const LOOT_TABLE_KEY: &str = "loot_table";
const ACTIVATION_RANGE_KEY: &str = "activation_range";
const DEACTIVATION_RANGE_KEY: &str = "deactivation_range";
const KEY_ITEM_KEY: &str = "key_item";
const OVERRIDE_LOOT_TABLE_TO_DISPLAY_KEY: &str = "override_loot_table_to_display";
const REWARDED_PLAYERS_KEY: &str = "rewarded_players";
const STATE_UPDATING_RESUMES_AT_KEY: &str = "state_updating_resumes_at";
const ITEMS_TO_EJECT_KEY: &str = "items_to_eject";
const TOTAL_EJECTIONS_NEEDED_KEY: &str = "total_ejections_needed";
const DISPLAY_ITEM_KEY: &str = "display_item";
const CONNECTED_PLAYERS_KEY: &str = "connected_players";
const CONNECTED_PARTICLES_RANGE_KEY: &str = "connected_particles_range";

/// Vanilla `BuiltInLootTables.TRIAL_CHAMBERS_REWARD`, the default vault loot.
const TRIAL_CHAMBERS_REWARD: Identifier =
    Identifier::vanilla_static("chests/trial_chambers/reward");
const DEFAULT_ACTIVATION_RANGE: f64 = 4.0;
const DEFAULT_DEACTIVATION_RANGE: f64 = 4.5;
/// Vanilla `VaultServerData.MAX_REWARD_PLAYERS`.
const MAX_REWARD_PLAYERS: usize = 128;

/// Vanilla `VaultConfig`.
#[derive(Clone, Debug)]
pub struct VaultConfig {
    pub(super) loot_table: Identifier,
    pub(super) activation_range: f64,
    pub(super) deactivation_range: f64,
    pub(super) key_item: ItemStack,
    pub(super) override_loot_table_to_display: Option<Identifier>,
    pub(super) player_detector: PlayerDetector,
}

impl Default for VaultConfig {
    /// Vanilla `VaultConfig.DEFAULT`.
    fn default() -> Self {
        Self {
            loot_table: TRIAL_CHAMBERS_REWARD,
            activation_range: DEFAULT_ACTIVATION_RANGE,
            deactivation_range: DEFAULT_DEACTIVATION_RANGE,
            key_item: ItemStack::new(&vanilla_items::TRIAL_KEY),
            override_loot_table_to_display: None,
            player_detector: PlayerDetector::IncludingCreativePlayers,
        }
    }
}

fn read_identifier(nbt: &NbtCompoundView<'_, '_>, key: &str) -> Option<Identifier> {
    nbt.string(key)?.to_string().parse().ok()
}

fn read_item(nbt: &NbtCompoundView<'_, '_>, key: &str) -> Option<ItemStack> {
    nbt.compound(key)
        .and_then(|item| ItemStack::from_borrowed_compound(&item))
}

/// A lenient UUID set: any malformed entry discards the whole field, as vanilla's
/// `lenientOptionalFieldOf` does.
fn read_uuids(nbt: &NbtCompoundView<'_, '_>, key: &str) -> Vec<Uuid> {
    let Some(list) = nbt.list(key) else {
        return Vec::new();
    };
    let Some(arrays) = list.int_arrays() else {
        return Vec::new();
    };
    let mut uuids = Vec::new();
    for array in arrays {
        let Some(uuid) = Uuid::from_int_array(&array.to_vec()) else {
            return Vec::new();
        };
        if !uuids.contains(&uuid) {
            uuids.push(uuid);
        }
    }
    uuids
}

fn uuids_tag(uuids: &[Uuid]) -> NbtTag {
    NbtTag::List(NbtList::IntArray(
        uuids
            .iter()
            .map(|uuid| uuid.to_int_array().to_vec())
            .collect(),
    ))
}

/// Whether two connected-player sets hold the same players, as vanilla `Set.equals`.
fn same_players(a: &[Uuid], b: &[Uuid]) -> bool {
    a.len() == b.len() && a.iter().all(|uuid| b.contains(uuid))
}

impl VaultConfig {
    /// Vanilla `VaultConfig.CODEC` decoding; `None` when validation fails.
    pub(super) fn load(nbt: &NbtCompoundView<'_, '_>) -> Option<Self> {
        let defaults = Self::default();
        let config = Self {
            loot_table: read_identifier(nbt, LOOT_TABLE_KEY).unwrap_or(defaults.loot_table),
            activation_range: nbt
                .double_value(ACTIVATION_RANGE_KEY)
                .unwrap_or(defaults.activation_range),
            deactivation_range: nbt
                .double_value(DEACTIVATION_RANGE_KEY)
                .unwrap_or(defaults.deactivation_range),
            // A present config without a key item has no key at all.
            key_item: read_item(nbt, KEY_ITEM_KEY).unwrap_or_else(ItemStack::empty),
            override_loot_table_to_display: read_identifier(
                nbt,
                OVERRIDE_LOOT_TABLE_TO_DISPLAY_KEY,
            ),
            player_detector: defaults.player_detector,
        };
        (config.activation_range <= config.deactivation_range).then_some(config)
    }

    /// Vanilla `VaultConfig.CODEC` encoding: fields equal to their defaults are omitted.
    #[expect(
        clippy::float_cmp,
        reason = "vanilla omits a range only when it equals the default exactly"
    )]
    pub(super) fn save(&self) -> NbtCompound {
        let defaults = Self::default();
        let mut nbt = NbtCompound::new();
        if self.loot_table != defaults.loot_table {
            nbt.insert(LOOT_TABLE_KEY, self.loot_table.to_string());
        }
        if self.activation_range != defaults.activation_range {
            nbt.insert(ACTIVATION_RANGE_KEY, self.activation_range);
        }
        if self.deactivation_range != defaults.deactivation_range {
            nbt.insert(DEACTIVATION_RANGE_KEY, self.deactivation_range);
        }
        if !self.key_item.is_empty() {
            nbt.insert(KEY_ITEM_KEY, self.key_item.to_nbt_tag_ref());
        }
        if let Some(display) = &self.override_loot_table_to_display {
            nbt.insert(OVERRIDE_LOOT_TABLE_TO_DISPLAY_KEY, display.to_string());
        }
        nbt
    }

    /// Vanilla `isValidToInsert`.
    pub(super) fn is_valid_to_insert(&self, stack: &ItemStack) -> bool {
        ItemStack::is_same_item_same_components(stack, &self.key_item)
            && stack.count() >= self.key_item.count()
    }

    /// The table display items cycle through.
    pub(super) fn display_loot_table(&self) -> &Identifier {
        self.override_loot_table_to_display
            .as_ref()
            .unwrap_or(&self.loot_table)
    }
}

/// Vanilla `VaultServerData`.
#[derive(Debug, Default)]
pub struct VaultServerData {
    /// Insertion-ordered, as vanilla's linked set, so the oldest entry is evicted first.
    rewarded_players: Vec<Uuid>,
    pub(super) state_updating_resumes_at: i64,
    items_to_eject: Vec<ItemStack>,
    pub(super) last_insert_fail_timestamp: i64,
    total_ejections_needed: i32,
    pub(super) is_dirty: bool,
}

impl VaultServerData {
    /// Vanilla decoding followed by `set`, which does not restore the ejection total.
    pub(super) fn load(&mut self, nbt: &NbtCompoundView<'_, '_>) {
        self.state_updating_resumes_at = nbt.long_value(STATE_UPDATING_RESUMES_AT_KEY).unwrap_or(0);
        self.items_to_eject = nbt
            .list(ITEMS_TO_EJECT_KEY)
            .and_then(|list| list.compounds())
            .and_then(|items| {
                items
                    .into_iter()
                    .map(|item| ItemStack::from_borrowed_compound(&item))
                    .collect::<Option<Vec<_>>>()
            })
            .unwrap_or_default();
        self.rewarded_players = read_uuids(nbt, REWARDED_PLAYERS_KEY);
    }

    pub(super) fn save(&self) -> NbtCompound {
        let mut nbt = NbtCompound::new();
        if !self.rewarded_players.is_empty() {
            nbt.insert(REWARDED_PLAYERS_KEY, uuids_tag(&self.rewarded_players));
        }
        if self.state_updating_resumes_at != 0 {
            nbt.insert(
                STATE_UPDATING_RESUMES_AT_KEY,
                self.state_updating_resumes_at,
            );
        }
        if !self.items_to_eject.is_empty() {
            nbt.insert(
                ITEMS_TO_EJECT_KEY,
                NbtTag::List(NbtList::Compound(
                    self.items_to_eject
                        .iter()
                        .filter_map(|item| match item.to_nbt_tag_ref() {
                            NbtTag::Compound(item) => Some(item),
                            _ => None,
                        })
                        .collect(),
                )),
            );
        }
        if self.total_ejections_needed != 0 {
            nbt.insert(TOTAL_EJECTIONS_NEEDED_KEY, self.total_ejections_needed);
        }
        nbt
    }

    pub(super) fn has_rewarded_player(&self, uuid: Uuid) -> bool {
        self.rewarded_players.contains(&uuid)
    }

    pub(super) fn rewarded_players(&self) -> &[Uuid] {
        &self.rewarded_players
    }

    pub(super) fn add_to_rewarded_players(&mut self, uuid: Uuid) {
        if !self.rewarded_players.contains(&uuid) {
            self.rewarded_players.push(uuid);
        }
        if self.rewarded_players.len() > MAX_REWARD_PLAYERS {
            self.rewarded_players.remove(0);
        }
        self.is_dirty = true;
    }

    pub(super) const fn pause_state_updating_until(&mut self, game_time: i64) {
        self.state_updating_resumes_at = game_time;
        self.is_dirty = true;
    }

    pub(super) fn items_to_eject(&self) -> &[ItemStack] {
        &self.items_to_eject
    }

    pub(super) const fn mark_ejection_finished(&mut self) {
        self.total_ejections_needed = 0;
        self.is_dirty = true;
    }

    pub(super) fn set_items_to_eject(&mut self, items: Vec<ItemStack>) {
        self.items_to_eject = items;
        self.total_ejections_needed = self.items_to_eject.len() as i32;
        self.is_dirty = true;
    }

    /// Ejection pops from the end of the list.
    pub(super) fn next_item_to_eject(&self) -> ItemStack {
        self.items_to_eject
            .last()
            .cloned()
            .unwrap_or_else(ItemStack::empty)
    }

    pub(super) fn pop_next_item_to_eject(&mut self) -> ItemStack {
        let Some(item) = self.items_to_eject.pop() else {
            return ItemStack::empty();
        };
        self.is_dirty = true;
        item
    }

    /// Vanilla `ejectionProgress`, in `[0, 1]` across a reward's items.
    pub(super) fn ejection_progress(&self) -> f32 {
        if self.total_ejections_needed == 1 {
            return 1.0;
        }
        let remaining = self.items_to_eject.len() as f32;
        // Vanilla `Mth.inverseLerp(remaining, 1, total)`.
        1.0 - (remaining - 1.0) / (self.total_ejections_needed as f32 - 1.0)
    }
}

/// Vanilla `VaultSharedData`: the part clients render.
#[derive(Debug)]
pub struct VaultSharedData {
    display_item: ItemStack,
    connected_players: Vec<Uuid>,
    connected_particles_range: f64,
    pub(super) is_dirty: bool,
}

impl Default for VaultSharedData {
    fn default() -> Self {
        Self {
            display_item: ItemStack::empty(),
            connected_players: Vec::new(),
            connected_particles_range: DEFAULT_DEACTIVATION_RANGE,
            is_dirty: false,
        }
    }
}

impl VaultSharedData {
    pub(super) fn load(&mut self, nbt: &NbtCompoundView<'_, '_>) {
        self.display_item = read_item(nbt, DISPLAY_ITEM_KEY).unwrap_or_else(ItemStack::empty);
        self.connected_players = read_uuids(nbt, CONNECTED_PLAYERS_KEY);
        self.connected_particles_range = nbt
            .double_value(CONNECTED_PARTICLES_RANGE_KEY)
            .unwrap_or(DEFAULT_DEACTIVATION_RANGE);
    }

    pub(super) fn save(&self) -> NbtCompound {
        let mut nbt = NbtCompound::new();
        if !self.display_item.is_empty() {
            nbt.insert(DISPLAY_ITEM_KEY, self.display_item.to_nbt_tag_ref());
        }
        if !self.connected_players.is_empty() {
            nbt.insert(CONNECTED_PLAYERS_KEY, uuids_tag(&self.connected_players));
        }
        if self.connected_particles_range != DEFAULT_DEACTIVATION_RANGE {
            nbt.insert(
                CONNECTED_PARTICLES_RANGE_KEY,
                self.connected_particles_range,
            );
        }
        nbt
    }

    /// The item shown inside the vault.
    #[must_use]
    pub const fn display_item(&self) -> &ItemStack {
        &self.display_item
    }

    pub(super) fn has_display_item(&self) -> bool {
        !self.display_item.is_empty()
    }

    pub(super) fn set_display_item(&mut self, stack: ItemStack) {
        if !ItemStack::matches(&self.display_item, &stack) {
            self.display_item = stack;
            self.is_dirty = true;
        }
    }

    /// Players the vault is currently connected to.
    #[must_use]
    pub fn connected_players(&self) -> &[Uuid] {
        &self.connected_players
    }

    pub(super) const fn has_connected_players(&self) -> bool {
        !self.connected_players.is_empty()
    }

    pub(super) fn set_connected_players(&mut self, players: Vec<Uuid>) {
        if !same_players(&self.connected_players, &players) {
            self.connected_players = players;
            self.is_dirty = true;
        }
    }
}
