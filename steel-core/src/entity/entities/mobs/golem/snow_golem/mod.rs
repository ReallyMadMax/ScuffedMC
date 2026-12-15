//! Vanilla `SnowGolem`: a golem built from snow blocks that pelts hostile mobs with
//! snowballs and leaves a snow trail, melting in hot places.

#[cfg(test)]
mod tests;

use std::sync::{Arc, Weak};

use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_macros::entity_behavior;
use steel_math::fast_floor;
use steel_protocol::packets::game::SoundSource;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::entity_type::EntityTypeRef;
use steel_registry::item_stack::ItemStack;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_entity_data::SnowGolemEntityData;
use steel_registry::vanilla_game_rules::MOB_GRIEFING;
use steel_registry::{
    sound_events, vanilla_blocks, vanilla_damage_types, vanilla_entities, vanilla_game_events,
    vanilla_items,
};
use steel_utils::locks::SyncMutex;
use steel_utils::nbt::NbtValueInput as _;
use steel_utils::types::{InteractionHand, UpdateFlags};
use steel_utils::{BlockPos, DowncastType, DowncastTypeKey};

use super::GOLEM_AMBIENT_SOUND_INTERVAL;
use crate::behavior::{BLOCK_BEHAVIORS, InteractionResult};
use crate::enchantment_helper;
use crate::entity::ai::goal::{
    LookAtPlayerGoal, NearestAttackableTargetGoal, RandomLookAroundGoal, RangedAttackGoal,
    WaterAvoidingRandomStrollGoal,
};
use crate::entity::damage::DamageSource;
use crate::entity::entities::SnowballEntity;
use crate::entity::living_entity::shearing_loot_items;
use crate::entity::{
    Entity, EntityBase, EntityBaseLoad, EntitySyncedData, LivingEntity, LivingEntityBase, Mob,
    MobBase, PathfinderMob, Projectile, RangedAttackMob, SharedEntity, SpawnRule,
    ThrowableItemProjectile, next_entity_id, sync_dirty_mob_effects,
};
use crate::loot::vanilla_loot_tables;
use crate::physics::MoveResult;
use crate::player::Player;
use crate::world::World;
use crate::world::game_event::GameEventContext;

/// Vanilla `PUMPKIN_FLAG`: the synced bit of a golem wearing its pumpkin.
const PUMPKIN_FLAG: i8 = 16;
/// Vanilla `SnowGolem.aiStep`: damage taken each tick where snow golems melt.
const MELT_DAMAGE: f32 = 1.0;
/// Vanilla `aiStep`: the trail covers this many blocks, `TRAIL_OFFSET` either way of the
/// golem's center on both horizontal axes.
const TRAIL_BLOCKS: i32 = 4;
const TRAIL_OFFSET: f32 = 0.25;
/// Vanilla `rangedAttackUncertainty`, the same on every difficulty.
const SNOWBALL_UNCERTAINTY: f32 = 12.0;
/// Vanilla `performRangedAttack`: aims this far below the target's eyes...
const SNOWBALL_AIM_DROP: f64 = 1.1_f32 as f64;
/// ...and this much higher per block of horizontal distance.
const SNOWBALL_ARC: f64 = 0.2_f32 as f64;
const SNOWBALL_POWER: f32 = 1.6;
/// Vanilla `ThrowableItemProjectile`: thrown this far below the thrower's eyes.
const SNOWBALL_SPAWN_EYE_OFFSET: f64 = 0.1_f32 as f64;
/// Vanilla's shoot sound pitch, `0.4F / (nextFloat() * 0.4F + 0.8F)`.
const SHOOT_PITCH_NUMERATOR: f32 = 0.4;
const SHOOT_PITCH_SPREAD: f32 = 0.4;
const SHOOT_PITCH_DIVISOR_MIN: f32 = 0.8;
const SOUND_VOLUME: f32 = 1.0;
const SOUND_PITCH: f32 = 1.0;
const RANGED_ATTACK_SPEED: f64 = 1.25;
const RANGED_ATTACK_INTERVAL: i32 = 20;
const RANGED_ATTACK_RADIUS: f32 = 10.0;
const STROLL_SPEED: f64 = 1.0;
/// Vanilla `1.0000001E-5F`: the chance a stroll ignores water.
const STROLL_WATER_PROBABILITY: f32 = 1.000_000_1E-5;
const LOOK_AT_PLAYER_RANGE: f64 = 6.0;
const TARGET_INTERVAL: i32 = 10;

/// A snow golem.
#[entity_behavior(class = "SnowGolem", spawn_rule)]
pub struct SnowGolemEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    entity_data: SyncMutex<SnowGolemEntityData>,
}

// SAFETY: The owner-scoped type key uniquely identifies SnowGolemEntity.
unsafe impl DowncastType for SnowGolemEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/snow_golem");
}

impl SnowGolemEntity {
    /// Vanilla `SpawnPlacements` predicate: `Mob.checkMobSpawnRules`.
    pub(crate) const SPAWN_RULE: SpawnRule = |entity_type, level, spawn_reason, pos, _random| {
        <Self as Mob>::check_mob_spawn_rules(entity_type, level, spawn_reason, pos)
    };

    /// Creates a snow golem.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Loads a saved snow golem.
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
        let mut entity_data = SnowGolemEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);

        {
            let mut goal_selector = mob_base.goal_selector().lock();
            goal_selector.add_goal(
                1,
                RangedAttackGoal::new(
                    RANGED_ATTACK_SPEED,
                    RANGED_ATTACK_INTERVAL,
                    RANGED_ATTACK_RADIUS,
                ),
            );
            goal_selector.add_goal(
                2,
                WaterAvoidingRandomStrollGoal::with_probability(
                    STROLL_SPEED,
                    STROLL_WATER_PROBABILITY,
                ),
            );
            goal_selector.add_goal(3, LookAtPlayerGoal::new(LOOK_AT_PLAYER_RANGE));
            goal_selector.add_goal(4, RandomLookAroundGoal::new());
        }
        mob_base.target_selector().lock().add_goal(
            1,
            NearestAttackableTargetGoal::new_with_interval(
                TARGET_INTERVAL,
                true,
                false,
                |target, _| target.is_enemy(),
            ),
        );

        Self {
            base,
            entity_type,
            living_base,
            mob_base,
            entity_data: SyncMutex::new(entity_data),
        }
    }

    /// Whether the golem still wears its carved pumpkin.
    #[must_use]
    pub fn has_pumpkin(&self) -> bool {
        *self.entity_data.lock().pumpkin.get() & PUMPKIN_FLAG != 0
    }

    /// Puts the pumpkin on, or takes it off.
    pub fn set_pumpkin(&self, pumpkin: bool) {
        let mut entity_data = self.entity_data.lock();
        let flags = *entity_data.pumpkin.get();
        entity_data.pumpkin.set(if pumpkin {
            flags | PUMPKIN_FLAG
        } else {
            flags & !PUMPKIN_FLAG
        });
    }

    /// Vanilla `readyForShearing`: the pumpkin is still on.
    #[must_use]
    pub fn ready_for_shearing(&self) -> bool {
        self.has_pumpkin()
    }

    /// Vanilla `shear`: takes the pumpkin off and drops the shearing loot from the eyes.
    pub fn shear(&self, world: &World, sound_source: SoundSource, tool: &ItemStack) {
        world.play_sound_at(
            &sound_events::ENTITY_SNOW_GOLEM_SHEAR,
            sound_source,
            self.position(),
            SOUND_VOLUME,
            SOUND_PITCH,
            None,
        );
        self.set_pumpkin(false);
        for drop in
            shearing_loot_items(self, &vanilla_loot_tables::SHEARING_SNOW_GOLEM, world, tool)
        {
            let _ = self.spawn_at_location(drop, f64::from(self.base.dimensions().eye_height));
        }
    }

    /// Vanilla `aiStep`'s trail: snow on the air blocks around the golem's feet that can
    /// hold it.
    fn place_snow_trail(&self, world: &Arc<World>) {
        let snow = vanilla_blocks::SNOW.default_state();
        let snow_behavior = BLOCK_BEHAVIORS.get_behavior(&vanilla_blocks::SNOW);
        let position = self.position();
        for i in 0..TRAIL_BLOCKS {
            let x_side = (i % 2 * 2 - 1) as f32 * TRAIL_OFFSET;
            let z_side = (i / 2 % 2 * 2 - 1) as f32 * TRAIL_OFFSET;
            let snow_pos = BlockPos::new(
                fast_floor(position.x + f64::from(x_side)),
                fast_floor(position.y),
                fast_floor(position.z + f64::from(z_side)),
            );
            if world.get_block_state(snow_pos).is_air()
                && snow_behavior.can_survive(snow, world.as_ref(), snow_pos)
            {
                world.set_block(snow_pos, snow, UpdateFlags::UPDATE_ALL);
                world.game_event(
                    &vanilla_game_events::BLOCK_PLACE,
                    snow_pos,
                    &GameEventContext::new(Some(self), Some(snow)),
                );
            }
        }
    }
}

impl Entity for SnowGolemEntity {
    fn is_hard_collision_relevant(&self) -> bool {
        false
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
        nbt.insert("Pumpkin", i8::from(self.has_pumpkin()));
    }

    fn load_additional(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.load_mob(nbt);
        self.set_pumpkin(nbt.byte_value("Pumpkin").is_none_or(|value| value != 0));
    }
}

impl LivingEntity for SnowGolemEntity {
    fn living_base(&self) -> &LivingEntityBase {
        &self.living_base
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

    fn hurt_sound(&self, _source: &DamageSource) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_SNOW_GOLEM_HURT)
    }

    fn death_sound(&self) -> Option<SoundEventRef> {
        Some(&sound_events::ENTITY_SNOW_GOLEM_DEATH)
    }

    fn server_ai_step(&self, entity: &SharedEntity) {
        Mob::mob_server_ai_step(self, entity);
    }

    fn ai_step(&self, entity: &SharedEntity) -> Option<MoveResult> {
        let result = Mob::mob_ai_step(self, entity);
        if let Some(world) = self.level() {
            if world.snow_golem_melts(self.position()) {
                self.hurt_server(
                    &world,
                    &DamageSource::environment(&vanilla_damage_types::ON_FIRE),
                    MELT_DAMAGE,
                );
            }
            if world.get_game_rule(&MOB_GRIEFING) {
                self.place_snow_trail(&world);
            }
        }
        result
    }
}

impl Mob for SnowGolemEntity {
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
        Some(&sound_events::ENTITY_SNOW_GOLEM_AMBIENT)
    }

    fn ambient_sound_interval(&self) -> i32 {
        GOLEM_AMBIENT_SOUND_INTERVAL
    }

    fn remove_when_far_away(&self, _dist_sqr: f64) -> bool {
        false
    }

    /// Vanilla `SnowGolem.mobInteract`: shears take the pumpkin off.
    fn mob_interact(&self, player: &Player, hand: InteractionHand) -> InteractionResult {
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

impl RangedAttackMob for SnowGolemEntity {
    /// Vanilla `SnowGolem.performRangedAttack`: a snowball lobbed at the target's chest.
    fn perform_ranged_attack(&self, entity: &SharedEntity, target: &SharedEntity, _power: f32) {
        let position = self.position();
        let target_position = target.position();
        let xd = target_position.x - position.x;
        let yd = target.get_eye_y() - SNOWBALL_AIM_DROP;
        let zd = target_position.z - position.z;
        let yo = (xd * xd + zd * zd).sqrt() * SNOWBALL_ARC;
        if let Some(world) = self.level() {
            let mut item_stack = ItemStack::new(&vanilla_items::SNOWBALL);
            let snowball = SnowballEntity::new(
                &vanilla_entities::SNOWBALL,
                next_entity_id(),
                DVec3::new(
                    position.x,
                    self.get_eye_y() - SNOWBALL_SPAWN_EYE_OFFSET,
                    position.z,
                ),
                Arc::downgrade(&world),
            );
            snowball.set_item_clamped(item_stack.clone());
            snowball.set_owner_entity(Some(entity));
            let snowball_y = snowball.position().y;
            snowball.shoot(
                DVec3::new(xd, yd + yo - snowball_y, zd),
                SNOWBALL_POWER,
                self.ranged_attack_uncertainty(&world),
            );
            let snowball: SharedEntity = Arc::new(snowball);
            match world.try_add_entity(Arc::clone(&snowball)) {
                Ok(()) => enchantment_helper::on_projectile_spawned(
                    &world,
                    &mut item_stack,
                    snowball.as_ref(),
                    Some(entity),
                ),
                Err(error) => log::debug!("failed to add a snow golem's snowball: {error}"),
            }
        }

        let pitch = SHOOT_PITCH_NUMERATOR
            / (rand::random::<f32>() * SHOOT_PITCH_SPREAD + SHOOT_PITCH_DIVISOR_MIN);
        self.play_sound(&sound_events::ENTITY_SNOW_GOLEM_SHOOT, SOUND_VOLUME, pitch);
    }

    fn ranged_attack_uncertainty(&self, _world: &World) -> f32 {
        SNOWBALL_UNCERTAINTY
    }
}

impl PathfinderMob for SnowGolemEntity {}
