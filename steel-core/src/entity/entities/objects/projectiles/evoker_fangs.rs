//! Vanilla `EvokerFangs`: the jaws an evoker raises from the ground. After their warmup
//! they snap once, biting what stands on them, then sink away.

use std::mem;
use std::sync::{Arc, Weak};

use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_macros::entity_behavior;
use steel_registry::entity_type::EntityTypeRef;
use steel_registry::vanilla_damage_types;
use steel_registry::vanilla_entity_data::EvokerFangsEntityData;
use steel_utils::entity_events::EntityStatus;
use steel_utils::locks::SyncMutex;
use steel_utils::nbt::NbtValueInput as _;
use steel_utils::{DowncastType, DowncastTypeKey};

use crate::enchantment_helper::{self, EnchantmentPostAttackContext};
use crate::entity::damage::DamageSource;
use crate::entity::{
    Entity, EntityBase, EntityBaseLoad, EntityReference, EntitySyncedData, LivingEntity,
    RemovalReason, SharedEntity,
};
use crate::world::World;

/// Vanilla `lifeTicks = 22`: `ATTACK_DURATION` plus `LIFE_OFFSET`.
const LIFE_TICKS: i32 = 22;
/// Vanilla's bite lands eight ticks after the warmup ends.
const BITE_TICK: i32 = -8;
const BITE_DAMAGE: f32 = 6.0;
/// Vanilla `getBoundingBox().inflate(0.2, 0.0, 0.2)`.
const BITE_REACH: f64 = 0.2;
const TAG_WARMUP: &str = "Warmup";
const TAG_OWNER: &str = "Owner";

#[derive(Debug)]
struct FangsState {
    warmup_delay_ticks: i32,
    sent_spike_event: bool,
    life_ticks: i32,
    owner: Option<EntityReference>,
}

/// Vanilla `EvokerFangs`.
#[entity_behavior(class = "EvokerFangs")]
pub struct EvokerFangsEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    entity_data: SyncMutex<EvokerFangsEntityData>,
    state: SyncMutex<FangsState>,
}

// SAFETY: The owner-scoped type key uniquely identifies EvokerFangsEntity.
unsafe impl DowncastType for EvokerFangsEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/evoker_fangs");
}

impl EvokerFangsEntity {
    /// Creates idle fangs.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Loads saved fangs.
    #[must_use]
    pub fn from_saved(entity_type: EntityTypeRef, load: EntityBaseLoad) -> Self {
        Self::new_with_base(
            EntityBase::from_load(load, entity_type.dimensions),
            entity_type,
        )
    }

    fn new_with_base(base: EntityBase, entity_type: EntityTypeRef) -> Self {
        Self {
            base,
            entity_type,
            entity_data: SyncMutex::new(EvokerFangsEntityData::new()),
            state: SyncMutex::new(FangsState {
                warmup_delay_ticks: 0,
                sent_spike_event: false,
                life_ticks: LIFE_TICKS,
                owner: None,
            }),
        }
    }

    /// Vanilla's casting constructor: fangs facing `rotation_radians` that bite after
    /// `warmup_delay_ticks`, cast by `owner`.
    pub fn cast(&self, rotation_radians: f32, warmup_delay_ticks: i32, owner: &SharedEntity) {
        let mut state = self.state.lock();
        state.warmup_delay_ticks = warmup_delay_ticks;
        state.owner = Some(EntityReference::from_entity(owner));
        drop(state);
        self.set_rotation((rotation_radians.to_degrees(), self.rotation().1));
    }

    /// Vanilla `getOwner`.
    fn owner(&self) -> Option<SharedEntity> {
        let owner = self.state.lock().owner.clone()?;
        owner
            .resolve(self.level().as_deref())
            .filter(|owner| owner.as_living_entity().is_some())
    }

    /// Vanilla `dealDamageTo`: a magic bite, which spares the caster and its allies.
    fn deal_damage_to(&self, world: &World, entity: &SharedEntity, this: &SharedEntity) {
        let Some(living) = entity.as_living_entity() else {
            return;
        };
        if !LivingEntity::is_alive(living) || entity.is_invulnerable() {
            return;
        }
        let owner = self.owner();
        if owner
            .as_ref()
            .is_some_and(|owner| owner.id() == entity.id())
        {
            return;
        }
        match owner {
            None => {
                let _ = entity.hurt(
                    world,
                    &DamageSource::environment(&vanilla_damage_types::MAGIC),
                    BITE_DAMAGE,
                );
            }
            Some(owner) => {
                if owner.is_allied_to(entity.as_ref()) {
                    return;
                }
                let source = DamageSource::environment(&vanilla_damage_types::INDIRECT_MAGIC)
                    .with_direct_entity(Arc::clone(this))
                    .with_causing_entity(owner);
                if living.hurt_server(world, &source, BITE_DAMAGE) {
                    let context = EnchantmentPostAttackContext::new(entity, &source);
                    enchantment_helper::do_post_attack_effects(world, entity.as_ref(), &context);
                }
            }
        }
    }

    /// The server half of vanilla `tick`.
    fn server_tick(&self, world: &World, this: &SharedEntity) {
        let warmup = {
            let mut state = self.state.lock();
            state.warmup_delay_ticks -= 1;
            state.warmup_delay_ticks
        };
        if warmup >= 0 {
            return;
        }
        if warmup == BITE_TICK {
            let victims = world.get_entities_in_aabb_matching(
                &self.bounding_box().inflate_xyz(BITE_REACH, 0.0, BITE_REACH),
                |entity| entity.as_living_entity().is_some(),
            );
            for victim in victims {
                self.deal_damage_to(world, &victim, this);
            }
        }
        let send_spike = !mem::replace(&mut self.state.lock().sent_spike_event, true);
        if send_spike {
            self.broadcast_entity_event(EntityStatus::StartAttacking);
        }
        let expired = {
            let mut state = self.state.lock();
            state.life_ticks -= 1;
            state.life_ticks < 0
        };
        if expired {
            self.set_removed(RemovalReason::Discarded);
        }
    }
}

impl Entity for EvokerFangsEntity {
    fn base(&self) -> &EntityBase {
        &self.base
    }

    fn entity_type(&self) -> EntityTypeRef {
        self.entity_type
    }

    fn synced_data(&self) -> Option<&dyn EntitySyncedData> {
        Some(&self.entity_data)
    }

    fn tick(self: Arc<Self>) {
        self.default_tick();
        if let Some(world) = self.level() {
            let this: SharedEntity = Arc::clone(&self) as SharedEntity;
            self.server_tick(&world, &this);
        }
    }

    /// Vanilla `EvokerFangs.hurtServer`: fangs cannot be hurt.
    fn hurt(&self, _world: &World, _source: &DamageSource, _amount: f32) -> bool {
        false
    }

    fn save_additional(&self, nbt: &mut NbtCompound) {
        let state = self.state.lock();
        nbt.insert(TAG_WARMUP, state.warmup_delay_ticks);
        if let Some(owner) = &state.owner {
            owner.store(nbt, TAG_OWNER);
        }
    }

    fn load_additional(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        let mut state = self.state.lock();
        state.warmup_delay_ticks = nbt.int_value(TAG_WARMUP).unwrap_or(0);
        state.owner = EntityReference::read(&nbt, TAG_OWNER);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use glam::DVec3;
    use steel_registry::{init_vanilla_registry, vanilla_entities};
    use steel_utils::ChunkPos;
    use steel_utils::types::Difficulty;

    use super::EvokerFangsEntity;
    use crate::behavior::init_behaviors;
    use crate::entity::entities::ZombieEntity;
    use crate::entity::{Entity, LivingEntity, SharedEntity, init_entities, next_entity_id};
    use crate::test_support::{fresh_test_world, insert_ready_full_chunk};

    const POS: DVec3 = DVec3::new(8.5, 64.0, 8.5);

    #[test]
    fn fangs_bite_once_after_their_warmup_then_sink() {
        init_vanilla_registry();
        init_behaviors();
        init_entities();
        let fixture = fresh_test_world("evoker_fangs_bite");
        let world = &fixture.world;
        insert_ready_full_chunk(world, ChunkPos::new(0, 0));
        world.set_difficulty(Difficulty::Normal);
        let zombie = Arc::new(ZombieEntity::new(
            &vanilla_entities::ZOMBIE,
            next_entity_id(),
            POS,
            Arc::downgrade(world),
        ));
        world
            .try_add_entity(Arc::<ZombieEntity>::clone(&zombie))
            .expect("the zombie attaches");
        let fangs = Arc::new(EvokerFangsEntity::new(
            &vanilla_entities::EVOKER_FANGS,
            next_entity_id(),
            POS,
            Arc::downgrade(world),
        ));
        world
            .try_add_entity(Arc::<EvokerFangsEntity>::clone(&fangs))
            .expect("the fangs attach");
        let this: SharedEntity = Arc::<EvokerFangsEntity>::clone(&fangs);
        let health = zombie.get_health();

        for _ in 0..7 {
            fangs.server_tick(world, &this);
        }
        assert!(
            (zombie.get_health() - health).abs() < f32::EPSILON,
            "no bite yet"
        );
        fangs.server_tick(world, &this);
        assert!(zombie.get_health() < health, "the bite lands at -8");

        for _ in 0..30 {
            fangs.server_tick(world, &this);
        }
        assert!(fangs.is_removed());
    }
}
