//! Vanilla `Bogged`: the mossy swamp skeleton. Its arrows poison, it shoots slower, and
//! shears take the mushrooms off its head.

use std::sync::{Arc, Weak};

use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_macros::entity_behavior;
use steel_protocol::packets::game::SoundSource;
use steel_registry::entity_type::EntityTypeRef;
use steel_registry::item_stack::ItemStack;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_entity_data::BoggedEntityData;
use steel_registry::{sound_events, vanilla_game_events, vanilla_items, vanilla_mob_effects};
use steel_utils::locks::SyncMutex;
use steel_utils::nbt::NbtValueInput as _;
use steel_utils::types::InteractionHand;
use steel_utils::{DowncastType, DowncastTypeKey};

use crate::behavior::InteractionResult;
use crate::entity::damage::DamageSource;
use crate::entity::living_entity::shearing_loot_items;
use crate::entity::skeleton::{
    INCREASED_HARD_ATTACK_INTERVAL, INCREASED_NORMAL_ATTACK_INTERVAL, abstract_skeleton_entity,
    add_arrow_effect,
};
use crate::entity::{
    Entity as _, EntityBase, EntityBaseLoad, LivingEntityBase, Mob as _, MobBase, Monster,
    SharedEntity, SkeletonBase, SpawnRule, get_mob_arrow,
};
use crate::loot::vanilla_loot_tables;
use crate::player::Player;
use crate::world::World;

/// Vanilla `new MobEffectInstance(MobEffects.POISON, 100)`.
const ARROW_POISON_TICKS: i32 = 100;
const TAG_SHEARED: &str = "sheared";

/// Vanilla `Bogged`.
#[entity_behavior(class = "Bogged", spawn_rule)]
pub struct BoggedEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    skeleton_base: SkeletonBase,
    entity_data: SyncMutex<BoggedEntityData>,
}

// SAFETY: The owner-scoped type key uniquely identifies BoggedEntity.
unsafe impl DowncastType for BoggedEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/bogged");
}

impl BoggedEntity {
    pub(crate) const SPAWN_RULE: SpawnRule = <Self as Monster>::check_monster_spawn_rules;

    /// Creates a new bogged.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Loads a saved bogged.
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
        let mut entity_data = BoggedEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);
        SkeletonBase::register_goals(&mob_base);
        let skeleton_base = SkeletonBase::new(&mob_base);
        let bogged = Self {
            base,
            entity_type,
            living_base,
            mob_base,
            skeleton_base,
            entity_data: SyncMutex::new(entity_data),
        };
        bogged.set_xp_reward(bogged.default_xp_reward_monster());
        bogged
    }

    /// Vanilla `isSheared`.
    pub fn is_sheared(&self) -> bool {
        *self.entity_data.lock().sheared.get()
    }

    /// Vanilla `setSheared`.
    pub fn set_sheared(&self, sheared: bool) {
        self.entity_data.lock().sheared.set(sheared);
    }

    /// Vanilla `readyForShearing`: the mushrooms are still on.
    #[must_use]
    pub fn ready_for_shearing(&self) -> bool {
        !self.is_sheared()
    }

    /// Vanilla `shear`: the mushrooms drop from the top of its head.
    pub fn shear(&self, world: &World, sound_source: SoundSource, tool: &ItemStack) {
        world.play_sound_at(
            &sound_events::ENTITY_BOGGED_SHEAR,
            sound_source,
            self.position(),
            1.0,
            1.0,
            None,
        );
        for drop in shearing_loot_items(self, &vanilla_loot_tables::SHEARING_BOGGED, world, tool) {
            let _ = self.spawn_at_location(drop, f64::from(self.base.dimensions().height));
        }
        self.set_sheared(true);
    }

    /// Vanilla `Bogged.mobInteract`: shears take the mushrooms.
    fn interact_bogged(&self, player: &Player, hand: InteractionHand) -> InteractionResult {
        let item_stack = player.inventory.lock().get_item_in_hand(hand).clone();
        if !item_stack.is(&vanilla_items::SHEARS) || !self.ready_for_shearing() {
            return InteractionResult::Pass;
        }
        if let Some(world) = self.level() {
            self.shear(&world, SoundSource::Players, &item_stack);
            self.game_event_with_source_entity(&vanilla_game_events::SHEAR, Some(player));
            let has_infinite_materials = player.has_infinite_materials();
            player.inventory.lock().hurt_item_in_hand(
                hand,
                1,
                has_infinite_materials || player.arcane_flood(),
            );
        }
        InteractionResult::Success
    }
}

abstract_skeleton_entity! {
    BoggedEntity;
    entity {}
    living {
        fn hurt_sound(&self, _source: &DamageSource) -> Option<SoundEventRef> {
            Some(&sound_events::ENTITY_BOGGED_HURT)
        }

        fn death_sound(&self) -> Option<SoundEventRef> {
            Some(&sound_events::ENTITY_BOGGED_DEATH)
        }
    }
    mob {
        fn ambient_sound(&self) -> Option<SoundEventRef> {
            Some(&sound_events::ENTITY_BOGGED_AMBIENT)
        }

        fn mob_interact(&self, player: &Player, hand: InteractionHand) -> InteractionResult {
            self.interact_bogged(player, hand)
        }
    }
    skeleton {
        fn skeleton_step_sound(&self) -> SoundEventRef {
            &sound_events::ENTITY_BOGGED_STEP
        }

        fn hard_attack_interval(&self) -> i32 {
            INCREASED_HARD_ATTACK_INTERVAL
        }

        fn attack_interval(&self) -> i32 {
            INCREASED_NORMAL_ATTACK_INTERVAL
        }

        fn skeleton_get_arrow(
            &self,
            world: &Arc<World>,
            entity: &SharedEntity,
            projectile: &ItemStack,
            power: f32,
            fired_from_weapon: &ItemStack,
        ) -> SharedEntity {
            let arrow = get_mob_arrow(world, entity, projectile, power, Some(fired_from_weapon));
            add_arrow_effect(&arrow, vanilla_mob_effects::POISON, ARROW_POISON_TICKS);
            arrow
        }

        fn save_skeleton_extra(&self, nbt: &mut NbtCompound) {
            nbt.insert(TAG_SHEARED, self.is_sheared());
        }

        fn load_skeleton_extra(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
            self.set_sheared(nbt.byte_value(TAG_SHEARED).is_some_and(|value| value != 0));
        }
    }
}
