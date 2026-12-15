//! Vanilla `ContainerEntity`: the 27-slot chest of a chest boat or raft, with its pending
//! loot table, save data, menu and drops.

use std::mem;
use std::sync::Arc;

use glam::DVec3;
use simdnbt::ToNbtTag as _;
use simdnbt::borrow::NbtCompound as NbtCompoundView;
use simdnbt::owned::{NbtCompound, NbtList, NbtTag};
use steel_registry::RegistryExt as _;
use steel_registry::data_components::vanilla_components::SeededContainerLoot;
use steel_registry::item_stack::ItemStack;
use steel_registry::vanilla_game_events;
use steel_registry::vanilla_game_rules::ENTITY_DROPS;
use steel_utils::locks::{IntoShared as _, Shared, SyncMutex};
use steel_utils::{BlockPos, DowncastType, DowncastTypeKey};

use crate::entity::entities::mobs::hostile::piglin::PiglinAi;
use crate::entity::{
    DamageSource, Entity, LivingEntity as _, SharedEntity, entity_loot_ref, living_loot_equipment,
};
use crate::inventory::container::{Container, SimpleContainer, load_all_items};
use crate::inventory::menu::kinds::generic_9x_menu_with_kind;
use crate::inventory::prelude::*;
use crate::loot::{GeneratedLoot, LOOT_TABLES, LootContext, LootResult};
use crate::player::Player;
use crate::world::World;
use crate::world::game_event::GameEventContext;

/// Vanilla `AbstractChestBoat.CONTAINER_SIZE`: a single chest.
pub const CHEST_VEHICLE_SLOTS: usize = 27;
const CHEST_VEHICLE_ROWS: usize = 3;
/// Vanilla `isChestVehicleStillValid`: reach past the player's entity range.
const STILL_VALID_BUFFER: f64 = 4.0;

/// A chest vehicle's items and pending loot table.
pub struct ChestVehicleStorage {
    items: Shared<SimpleContainer>,
    loot_table: SyncMutex<Option<SeededContainerLoot>>,
}

impl ChestVehicleStorage {
    /// An empty chest.
    #[must_use]
    pub fn new() -> Self {
        Self {
            items: SimpleContainer::new(CHEST_VEHICLE_SLOTS).into_shared(),
            loot_table: SyncMutex::new(None),
        }
    }

    /// The chest's items.
    #[must_use]
    pub const fn items(&self) -> &Shared<SimpleContainer> {
        &self.items
    }

    /// Whether the vehicle still has ungenerated structure loot.
    pub(crate) fn has_pending_loot(&self) -> bool {
        self.loot_table.lock().is_some()
    }

    /// Vanilla `setContainerLootTable` and `setContainerLootTableSeed`.
    pub fn set_loot_table(&self, loot_table: Option<SeededContainerLoot>) {
        *self.loot_table.lock() = loot_table;
    }

    /// Vanilla `addChestVehicleSaveData`: the pending loot table, else the items.
    pub fn save(&self, nbt: &mut NbtCompound) {
        if let Some(loot) = self.loot_table.lock().as_ref() {
            nbt.insert("LootTable", loot.loot_table().to_string());
            if loot.seed() != 0 {
                nbt.insert("LootTableSeed", NbtTag::Long(loot.seed()));
            }
            return;
        }
        let items = self
            .items
            .lock()
            .items()
            .iter()
            .enumerate()
            .filter(|(_, item)| !item.is_empty())
            .filter_map(|(slot, item)| {
                let NbtTag::Compound(mut item_nbt) = item.clone().to_nbt_tag() else {
                    return None;
                };
                item_nbt.insert("Slot", slot as i8);
                Some(item_nbt)
            })
            .collect();
        nbt.insert("Items", NbtList::Compound(items));
    }

    /// Vanilla `readChestVehicleSaveData`: clears the chest, then loads a pending loot
    /// table or the saved items.
    pub fn load(&self, nbt: NbtCompoundView<'_, '_>) {
        let mut items = self.items.lock();
        items.items_mut().fill(ItemStack::empty());
        let loot_table = nbt
            .string("LootTable")
            .and_then(|key| key.to_string().parse().ok())
            .map(|key| SeededContainerLoot::new(key, nbt.long("LootTableSeed").unwrap_or(0)));
        if loot_table.is_none() {
            load_all_items(nbt, items.items_mut());
        }
        *self.loot_table.lock() = loot_table;
    }

    /// Vanilla `unpackChestVehicleLootTable`: fills the chest from its pending loot table,
    /// seen from `origin` and lucky for `player`.
    pub fn unpack_loot_table(
        &self,
        world: &Arc<World>,
        origin: DVec3,
        player: Option<&Player>,
    ) -> LootResult<()> {
        let Some(loot) = self.loot_table.lock().take() else {
            return Ok(());
        };
        let table = LOOT_TABLES.by_key(loot.loot_table());
        let equipment = player.map(living_loot_equipment);
        world.with_loot_random(table, loot.seed(), |random| {
            let mut context = LootContext::new(random)
                .with_world(world)
                .with_origin(origin);
            if let Some(player) = player {
                // TODO(advancements): vanilla `CriteriaTriggers.GENERATE_LOOT`.
                context = context
                    .with_luck(player.get_luck())
                    .with_this_entity(entity_loot_ref(player, equipment.as_ref()));
            }
            let generated = match table {
                Some(table) => table.generate_for_container(&mut context)?,
                None => GeneratedLoot::new(Vec::new(), context.rng),
            };
            generated.fill(&mut *self.items.lock());
            Ok(())
        })
    }

    /// Vanilla `Containers.dropContents(level, entity, this)`: drops and empties the chest
    /// at `position`.
    pub fn drop_contents(&self, world: &Arc<World>, position: DVec3) {
        let stacks: Vec<ItemStack> = self
            .items
            .lock()
            .items_mut()
            .iter_mut()
            .map(mem::take)
            .collect();
        let pos = BlockPos::containing(position.x, position.y, position.z);
        for stack in stacks {
            world.drop_item_stack(pos, stack);
        }
    }

    /// Vanilla `chestVehicleDestroyed`: with entity drops on, the chest spills, and a
    /// player who broke it angers piglins nearby.
    pub fn on_vehicle_destroyed(&self, world: &Arc<World>, position: DVec3, source: &DamageSource) {
        if !world.get_game_rule(&ENTITY_DROPS) {
            return;
        }
        self.drop_contents(world, position);
        if let Some(player) = source.direct_entity().and_then(|entity| entity.as_player()) {
            PiglinAi::anger_nearby_piglins(world, player, true);
        }
    }

    /// Vanilla `interactWithContainerVehicle` and `createMenu`: opens the chest to `player`,
    /// first unpacking its loot (a spectator cannot open one with loot pending).
    pub fn open_menu(&self, vehicle: &SharedEntity, player: &Player) {
        let Some(world) = vehicle.level() else {
            return;
        };
        if self.loot_table.lock().is_some() && player.is_spectator() {
            return;
        }
        if let Err(error) = self.unpack_loot_table(&world, vehicle.position(), Some(player)) {
            log::error!("could not unpack chest vehicle loot: {error}");
            return;
        }
        let container: ContainerRef = Arc::clone(&self.items).into();
        let inventory = Arc::clone(&player.inventory);
        let menu_vehicle = Arc::clone(vehicle);
        player.open_menu(vehicle.display_name(), move |context| {
            let kind = ChestVehicleMenuKind {
                container: container.clone(),
                vehicle: menu_vehicle,
            };
            generic_9x_menu_with_kind(
                inventory,
                context.container_id,
                container,
                CHEST_VEHICLE_ROWS,
                kind,
            )
        });
        vehicle.game_event_with_source_entity(&vanilla_game_events::CONTAINER_OPEN, Some(player));
        PiglinAi::anger_nearby_piglins(&world, player, true);
    }
}

impl Default for ChestVehicleStorage {
    fn default() -> Self {
        Self::new()
    }
}

/// The chest menu of a chest vehicle: valid while the vehicle stays within reach.
struct ChestVehicleMenuKind {
    container: ContainerRef,
    vehicle: SharedEntity,
}

// SAFETY: This Steel-owned key uniquely identifies the concrete menu kind.
unsafe impl DowncastType for ChestVehicleMenuKind {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:menu/chest_vehicle");
}

impl MenuKind for ChestVehicleMenuKind {
    fn opened_containers(&self) -> smallvec::SmallVec<[ContainerId; 2]> {
        smallvec::smallvec![self.container.container_id()]
    }

    /// Vanilla `isChestVehicleStillValid`.
    fn still_valid(&self, _behavior: &MenuBehavior, player: &Player) -> bool {
        !self.vehicle.is_removed()
            && player
                .is_within_entity_interaction_range(self.vehicle.bounding_box(), STILL_VALID_BUFFER)
    }

    /// Vanilla `AbstractChestBoat.stopOpen`.
    fn removed(&mut self, _behavior: &mut MenuBehavior, player: &Player) {
        let Some(world) = self.vehicle.level() else {
            return;
        };
        world.game_event_at(
            &vanilla_game_events::CONTAINER_CLOSE,
            self.vehicle.position(),
            &GameEventContext::new(Some(player), None),
        );
    }
}
