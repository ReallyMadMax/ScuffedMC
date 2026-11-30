//! Vanilla `TamableAnimal`: an animal a player can tame, which then sits on command,
//! follows and teleports to its owner, and fights for it.
//!
//! VANILLA CLIENT-LOCAL: the taming hearts and smoke (entity events 7 and 6).
//!
//! TODO(teams): vanilla tamed animals share their owner's scoreboard team (`getTeam`);
//! Steel has no teams yet.
//! TODO(advancements): vanilla `tame` fires the `tame_animal` criterion.

use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::data_components::vanilla_components::FOOD;
use steel_registry::item_stack::ItemStack;
use steel_registry::vanilla_block_tags::BlockTag;
use steel_registry::vanilla_game_rules::SHOW_DEATH_MESSAGES;
use steel_utils::BlockPos;
use steel_utils::entity_events::EntityStatus;
use steel_utils::locks::SyncMutex;
use steel_utils::nbt::NbtValueInput as _;
use steel_utils::random::legacy_random::LegacyRandom;
use steel_utils::random::{Random as _, RandomSource};
use steel_utils::types::InteractionHand;
use uuid::Uuid;

use super::ai::path::{PathType, PathfindingContext};
use super::ai::walk::WalkPathEvaluator;
use super::{Animal, Entity, EntityReference, LivingEntity, Mob, OwnableEntity, SharedEntity};
use crate::physics::{WorldCollisionProvider, has_collision};
use crate::player::Player;

const TAG_OWNER: &str = "Owner";
const TAG_SITTING: &str = "Sitting";
/// Vanilla `DATA_FLAGS_ID` bits: sitting down, and tamed.
const FLAG_IN_SITTING_POSE: i8 = 1;
const FLAG_TAME: i8 = 4;
/// Vanilla `TELEPORT_WHEN_DISTANCE_IS_SQ`: an owner this far away, squared, is out of reach
/// on foot.
pub(crate) const TELEPORT_WHEN_DISTANCE_IS_SQ: f64 = 144.0;
/// Vanilla `teleportToAroundBlockPos`: this many tries to land near the owner...
const TELEPORT_ATTEMPTS: i32 = 10;
/// ...at a horizontal offset of at most this, but at least this on one axis...
const MAX_HORIZONTAL_DISTANCE_FROM_TARGET_AFTER_TELEPORTING: i32 = 3;
const MIN_HORIZONTAL_DISTANCE_FROM_TARGET_AFTER_TELEPORTING: i32 = 2;
/// ...and a vertical offset of at most this.
const MAX_VERTICAL_DISTANCE_FROM_TARGET_AFTER_TELEPORTING: i32 = 1;
/// Vanilla `maybeTeleportTo` stands the animal at the middle of the block.
const BLOCK_CENTER_OFFSET: f64 = 0.5;

/// Steel's unseeded runtime stand-in for the entity random vanilla rolls teleports and taming
/// with.
pub(crate) fn runtime_random() -> RandomSource {
    RandomSource::Legacy(LegacyRandom::from_seed(rand::random()))
}

/// Who a tamable animal belongs to, and whether it was told to sit.
struct TamableAnimalState {
    owner: Option<EntityReference>,
    ordered_to_sit: bool,
}

/// Runtime fields shared by vanilla tamable animals; the tame and sitting flags and the
/// owner's UUID are synced through each animal's own entity data.
pub struct TamableAnimalBase {
    state: SyncMutex<TamableAnimalState>,
}

impl TamableAnimalBase {
    /// An untamed animal that was not told to sit.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            state: SyncMutex::new(TamableAnimalState {
                owner: None,
                ordered_to_sit: false,
            }),
        }
    }

    /// The owner, as saved, whether or not it is loaded.
    #[must_use]
    pub fn owner_reference(&self) -> Option<EntityReference> {
        self.state.lock().owner.clone()
    }
}

impl Default for TamableAnimalBase {
    fn default() -> Self {
        Self::new()
    }
}

/// Vanilla `TamableAnimal`.
///
/// Implementors keep a [`TamableAnimalBase`] and sync its flags and owner; everything else
/// is shared. They also route vanilla's `TamableAnimal` overrides through the helpers here:
/// [`Mob::can_attack`] to [`Self::tamable_can_attack`], [`LivingEntity::die`] to
/// [`Self::tamable_die`], saving to [`Self::save_tamable_animal`] and loading to
/// [`Self::load_tamable_animal`].
pub trait TamableAnimal: Animal + OwnableEntity {
    /// The animal's owner and sitting order.
    fn tamable_base(&self) -> &TamableAnimalBase;

    /// The synced vanilla `DATA_FLAGS_ID`.
    fn tamable_flags(&self) -> i8;

    /// Sets the synced vanilla `DATA_FLAGS_ID`.
    fn set_tamable_flags(&self, flags: i8);

    /// Sets the synced vanilla `DATA_OWNERUUID_ID`.
    fn set_synced_owner(&self, owner: Option<Uuid>);

    /// Vanilla `applyTamingSideEffects`: what taming, or losing the owner, changes.
    fn apply_taming_side_effects(&self) {}

    /// Vanilla `canFlyToOwner`: whether the animal may teleport onto leaves.
    fn can_fly_to_owner(&self) -> bool {
        false
    }

    /// Vanilla `wantsToAttack`: whether the animal fights `target` for `owner`.
    fn wants_to_attack(&self, _target: &dyn LivingEntity, _owner: &dyn LivingEntity) -> bool {
        true
    }

    /// Whether the animal is tamed.
    fn is_tame(&self) -> bool {
        self.tamable_flags() & FLAG_TAME != 0
    }

    /// Vanilla `setTame`: tames or untames the animal, with the side effects when asked.
    fn set_tame(&self, tame: bool, include_side_effects: bool) {
        self.default_set_tame(tame, include_side_effects);
    }

    /// Vanilla `TamableAnimal.setTame`, for overrides of [`Self::set_tame`].
    fn default_set_tame(&self, tame: bool, include_side_effects: bool) {
        self.set_tamable_flag(FLAG_TAME, tame);
        if include_side_effects {
            self.apply_taming_side_effects();
        }
    }

    /// Whether the animal is shown sitting.
    fn is_in_sitting_pose(&self) -> bool {
        self.tamable_flags() & FLAG_IN_SITTING_POSE != 0
    }

    /// Shows the animal sitting, or not.
    fn set_in_sitting_pose(&self, sitting: bool) {
        self.set_tamable_flag(FLAG_IN_SITTING_POSE, sitting);
    }

    /// Sets or clears one bit of the synced flags.
    fn set_tamable_flag(&self, flag: i8, enabled: bool) {
        let flags = self.tamable_flags();
        self.set_tamable_flags(if enabled { flags | flag } else { flags & !flag });
    }

    /// Vanilla `setOwnerReference`.
    fn set_owner_reference(&self, owner: Option<EntityReference>) {
        self.set_synced_owner(owner.as_ref().map(EntityReference::uuid));
        self.tamable_base().state.lock().owner = owner;
    }

    /// Vanilla `setOwner`.
    fn set_owner(&self, owner: Option<&SharedEntity>) {
        self.set_owner_reference(owner.map(EntityReference::from_entity));
    }

    /// Vanilla `tame`: tames the animal for `player`.
    fn tame(&self, player: &Player) {
        self.set_tame(true, true);
        self.set_owner_reference(Some(EntityReference::from_uuid(player.uuid())));
    }

    /// The shared roll of vanilla `tryToTame`: tames the animal for `player` one time in
    /// `one_in`; returns whether it did.
    fn tame_with_chance(&self, player: &Player, one_in: i32, random: &mut RandomSource) -> bool {
        if random.next_i32_bounded(one_in) == 0 {
            self.tame(player);
            true
        } else {
            false
        }
    }

    /// Shows the taming hearts when `tamed`, else the smoke.
    fn broadcast_taming_result(&self, tamed: bool) {
        self.broadcast_entity_event(if tamed {
            EntityStatus::TamingSucceeded
        } else {
            EntityStatus::TamingFailed
        });
    }

    /// Vanilla `isOwnedBy`: `entity` is the loaded owner.
    fn is_owned_by(&self, entity: &dyn Entity) -> bool {
        self.owner().is_some_and(|owner| owner.id() == entity.id())
    }

    /// Whether the animal was told to sit.
    fn is_ordered_to_sit(&self) -> bool {
        self.tamable_base().state.lock().ordered_to_sit
    }

    /// Tells the animal to sit, or to stand up.
    fn set_ordered_to_sit(&self, ordered_to_sit: bool) {
        self.tamable_base().state.lock().ordered_to_sit = ordered_to_sit;
    }

    /// Vanilla `feed`: uses up the held food and heals by `healing_factor` times its
    /// nutrition, or by `default_heal` when it has none.
    fn feed(
        &self,
        player: &Player,
        hand: InteractionHand,
        item_stack: &ItemStack,
        healing_factor: f32,
        default_heal: f32,
    ) {
        let heal = item_stack.get(FOOD).map_or(default_heal, |food| {
            healing_factor * food.nutrition() as f32
        });
        Mob::use_player_item(self, player, hand);
        self.heal(heal);
        self.play_eating_sound();
    }

    /// Vanilla `unableToMoveToOwner`: sitting, riding, leashed, or the owner spectates.
    fn unable_to_move_to_owner(&self) -> bool {
        self.is_ordered_to_sit()
            || self.is_passenger()
            || self.may_be_leashed()
            || self.owner().is_some_and(|owner| owner.is_spectator())
    }

    /// Vanilla `shouldTryTeleportToOwner`: the owner is out of reach on foot.
    fn should_try_teleport_to_owner(&self) -> bool {
        self.owner().is_some_and(|owner| {
            self.position().distance_squared(owner.position()) >= TELEPORT_WHEN_DISTANCE_IS_SQ
        })
    }

    /// Vanilla `tryToTeleportToOwner`: lands near the owner's block if there is room.
    fn try_to_teleport_to_owner(&self, random: &mut RandomSource) {
        let Some(owner) = self.owner() else {
            return;
        };
        let target = owner.block_position();
        for _ in 0..TELEPORT_ATTEMPTS {
            let dx = random.next_i32_between(
                -MAX_HORIZONTAL_DISTANCE_FROM_TARGET_AFTER_TELEPORTING,
                MAX_HORIZONTAL_DISTANCE_FROM_TARGET_AFTER_TELEPORTING,
            );
            let dz = random.next_i32_between(
                -MAX_HORIZONTAL_DISTANCE_FROM_TARGET_AFTER_TELEPORTING,
                MAX_HORIZONTAL_DISTANCE_FROM_TARGET_AFTER_TELEPORTING,
            );
            if dx.abs() < MIN_HORIZONTAL_DISTANCE_FROM_TARGET_AFTER_TELEPORTING
                && dz.abs() < MIN_HORIZONTAL_DISTANCE_FROM_TARGET_AFTER_TELEPORTING
            {
                continue;
            }
            let dy = random.next_i32_between(
                -MAX_VERTICAL_DISTANCE_FROM_TARGET_AFTER_TELEPORTING,
                MAX_VERTICAL_DISTANCE_FROM_TARGET_AFTER_TELEPORTING,
            );
            if self.maybe_teleport_to(target.offset(dx, dy, dz)) {
                return;
            }
        }
    }

    /// Vanilla `maybeTeleportTo`: stands on `pos` when [`Self::can_teleport_to`] it.
    fn maybe_teleport_to(&self, pos: BlockPos) -> bool {
        if !self.can_teleport_to(pos) {
            return false;
        }
        let (yaw, pitch) = self.rotation();
        let destination = glam::DVec3::new(
            f64::from(pos.x()) + BLOCK_CENTER_OFFSET,
            f64::from(pos.y()),
            f64::from(pos.z()) + BLOCK_CENTER_OFFSET,
        );
        if self.try_set_position(destination).is_err() {
            return false;
        }
        self.set_rotation((yaw, pitch));
        self.set_old_position_to_current();
        self.mob_base().navigation().lock().stop();
        true
    }

    /// Vanilla `canTeleportTo`: walkable, not onto leaves unless the animal flies, and room
    /// for its box.
    fn can_teleport_to(&self, pos: BlockPos) -> bool {
        let Some(world) = self.level() else {
            return false;
        };
        let mut context = PathfindingContext::new(world.as_ref(), self.block_position());
        if WalkPathEvaluator::path_type_static(&mut context, pos) != PathType::Walkable {
            return false;
        }
        if !self.can_fly_to_owner()
            && world
                .get_block_state(pos.below())
                .get_block()
                .has_tag(&BlockTag::LEAVES)
        {
            return false;
        }
        let from = self.block_position();
        let moved = self.bounding_box().translate(glam::DVec3::new(
            f64::from(pos.x() - from.x()),
            f64::from(pos.y() - from.y()),
            f64::from(pos.z() - from.z()),
        ));
        !has_collision(
            &WorldCollisionProvider::for_entity(&world, self.as_entity_event_source()),
            moved,
        )
    }

    /// Vanilla `TamableAnimal.canAttack`: never the owner.
    fn tamable_can_attack(&self, target: &dyn LivingEntity) -> bool {
        !self.is_owned_by(target) && self.mob_can_attack(target)
    }

    /// Vanilla `TamableAnimal.considersEntityAsAlly`: a tamed animal stands with its root
    /// owner and the owner's allies.
    fn tamable_considers_entity_as_ally(&self, other: &dyn Entity) -> bool {
        if !self.is_tame() {
            return false;
        }
        let Some(owner) = self.root_owner() else {
            return false;
        };
        owner.id() == other.id() || owner.considers_entity_as_ally(other)
    }

    /// Vanilla `TamableAnimal.die`: tells a player owner how the animal died, when death
    /// messages show.
    fn tamable_die(&self, source: &super::damage::DamageSource) {
        if let Some(world) = self.level()
            && world.get_game_rule(&SHOW_DEATH_MESSAGES)
            && let Some(owner) = self.owner()
            && let Some(player) = owner.as_player()
        {
            player.send_message(&self.get_death_message());
        }
        self.default_die(source);
    }

    /// Saves the owner and the sitting order.
    fn save_tamable_animal(&self, nbt: &mut NbtCompound) {
        if let Some(owner) = self.owner_reference() {
            owner.store(nbt, TAG_OWNER);
        }
        nbt.insert(TAG_SITTING, i8::from(self.is_ordered_to_sit()));
    }

    /// Vanilla `readAdditionalSaveData`: an owner makes the animal tame, quietly; none
    /// untames it with the side effects. A sitting order also sits it down.
    ///
    /// Vanilla also converts the player names old saves stored; Steel reads UUIDs only.
    fn load_tamable_animal(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        let owner = EntityReference::read(&nbt, TAG_OWNER);
        let tame = owner.is_some();
        self.set_owner_reference(owner);
        self.set_tame(tame, !tame);
        let ordered_to_sit = nbt.byte_value(TAG_SITTING).is_some_and(|value| value != 0);
        self.set_ordered_to_sit(ordered_to_sit);
        self.set_in_sitting_pose(ordered_to_sit);
    }
}
