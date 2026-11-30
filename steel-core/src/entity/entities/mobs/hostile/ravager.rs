//! Vanilla `Ravager`: the raid beast. It tramples leaves, knocks foes flying, and when a
//! shield stuns it, recovers with a roar that throws everyone back.

use std::sync::{Arc, Weak};

use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_macros::entity_behavior;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::entity_type::EntityTypeRef;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_block_tags::BlockTag;
use steel_registry::vanilla_entity_data::RavagerEntityData;
use steel_registry::vanilla_entity_type_tags::EntityTypeTag;
use steel_registry::vanilla_game_rules::MOB_GRIEFING;
use steel_registry::{
    REGISTRY, TaggedRegistryExt as _, sound_events, vanilla_attributes, vanilla_damage_types,
    vanilla_entities, vanilla_game_events,
};
use steel_utils::entity_events::EntityStatus;
use steel_utils::locks::SyncMutex;
use steel_utils::nbt::NbtValueInput as _;
use steel_utils::{BlockPos, BlockStateId, DowncastType, DowncastTypeKey, WorldAabb};

use crate::entity::ai::goal::{
    FloatGoal, GoalControl, HurtByTargetGoal, LookAtPlayerGoal, MeleeAttackGoal,
    NearestAttackableTargetGoal, WaterAvoidingRandomStrollGoal,
};
use crate::entity::ai::path::PathType;
use crate::entity::damage::DamageSource;
use crate::entity::mob::do_hurt_target_default;
use crate::entity::raid::goals::register_raider_goals;
use crate::entity::raid::raider_entity;
use crate::entity::{
    Entity, EntityBase, EntityBaseLoad, LivingEntity, LivingEntityBase, Mob, MobBase, Monster,
    RaiderBase, SharedEntity, SpawnRule, aabb_contains_any_liquid,
};
use crate::world::{ClipBlockShape, ClipFluid, ServerLevelAccessor, World};

/// Vanilla `xpReward = 20`.
const XP_REWARD: i32 = 20;
/// Vanilla `BASE_MOVEMENT_SPEED` and `ATTACK_MOVEMENT_SPEED`, eased toward at 10% a tick.
const BASE_MOVEMENT_SPEED: f64 = 0.3;
const ATTACK_MOVEMENT_SPEED: f64 = 0.35;
const SPEED_EASING: f64 = 0.1;
/// Vanilla `ATTACK_DURATION`, `STUN_DURATION`, and the roar that ends a stun.
pub(crate) const ATTACK_DURATION: i32 = 10;
pub(crate) const STUN_DURATION: i32 = 40;
const ROAR_DURATION: i32 = 20;
/// The roar lands this many ticks before its animation ends.
const ROAR_HIT_TICK: i32 = 10;
/// Vanilla `roar`: everything within 4 blocks takes 6 damage and a shove.
const ROAR_RADIUS: f64 = 4.0;
const ROAR_DAMAGE: f32 = 6.0;
/// Vanilla `strongKnockback`: `push(xd / dd * 4, 0.2, zd / dd * 4)`.
const KNOCKBACK_STRENGTH: f64 = 4.0;
const KNOCKBACK_LIFT: f64 = 0.2;
const KNOCKBACK_MIN_DISTANCE_SQR: f64 = 0.001;
/// Vanilla `blockedByItem`: a shield stuns it half the time.
const STUN_CHANCE: f64 = 0.5;
/// Vanilla `aiStep`: leaves within 0.2 of a bumped ravager break.
const LEAF_REACH: f64 = 0.2;
const MAX_HEAD_Y_ROT: f32 = 45.0;
const STEP_VOLUME: f32 = 0.15;
/// Vanilla `getAttackBoundingBox`: `deflate(0.05, 0.0, 0.05)`.
const ATTACK_BOX_DEFLATE: f64 = 0.05;
const MELEE_SPEED: f64 = 1.0;
const STROLL_SPEED: f64 = 0.4;
const LOOK_AT_PLAYER_DISTANCE: f64 = 6.0;
const LOOK_AT_MOB_DISTANCE: f64 = 8.0;
const LOOK_AT_MOB_PROBABILITY: f32 = 0.02;

const TAG_ATTACK_TICK: &str = "AttackTick";
const TAG_STUN_TICK: &str = "StunTick";
const TAG_ROAR_TICK: &str = "RoarTick";

#[derive(Debug, Default)]
struct RavagerState {
    attack_tick: i32,
    stunned_tick: i32,
    roar_tick: i32,
}

/// Vanilla `Ravager`.
#[entity_behavior(class = "Ravager", spawn_rule)]
pub struct RavagerEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    living_base: LivingEntityBase,
    mob_base: MobBase,
    raider_base: RaiderBase,
    entity_data: SyncMutex<RavagerEntityData>,
    state: SyncMutex<RavagerState>,
}

// SAFETY: The owner-scoped type key uniquely identifies RavagerEntity.
unsafe impl DowncastType for RavagerEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/ravager");
}

impl RavagerEntity {
    pub(crate) const SPAWN_RULE: SpawnRule = <Self as Monster>::check_monster_spawn_rules;

    /// Creates a new ravager.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::new_with_base(
            EntityBase::new(id, position, entity_type.dimensions, world),
            entity_type,
        )
    }

    /// Loads a saved ravager.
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
        let mut entity_data = RavagerEntityData::new();
        living_base.initialize_synced_data(&mut entity_data);
        register_raider_goals(&mob_base);
        {
            let mut goals = mob_base.goal_selector().lock();
            goals.add_goal(0, FloatGoal::new(&mob_base));
            goals.add_goal(4, MeleeAttackGoal::new(MELEE_SPEED, true));
            goals.add_goal(5, WaterAvoidingRandomStrollGoal::new(STROLL_SPEED));
            goals.add_goal(6, LookAtPlayerGoal::new(LOOK_AT_PLAYER_DISTANCE));
            goals.add_goal(
                10,
                LookAtPlayerGoal::new_for_living_entities(
                    LOOK_AT_MOB_DISTANCE,
                    LOOK_AT_MOB_PROBABILITY,
                    |living, _| living.as_mob().is_some(),
                ),
            );
        }
        {
            let mut targets = mob_base.target_selector().lock();
            targets.add_goal(
                2,
                HurtByTargetGoal::new()
                    .with_ignored_raiders()
                    .set_alert_others([]),
            );
            targets.add_goal(
                3,
                NearestAttackableTargetGoal::new_for_players(true, |_, _| true),
            );
            // Vanilla `AbstractVillager`; every Steel merchant is one.
            targets.add_goal(
                4,
                NearestAttackableTargetGoal::new(true, |target, _| {
                    target.as_merchant().is_some() && !target.is_baby()
                }),
            );
            targets.add_goal(
                4,
                NearestAttackableTargetGoal::new(true, |target, _| {
                    target.entity_type() == &vanilla_entities::IRON_GOLEM
                }),
            );
        }
        let ravager = Self {
            base,
            entity_type,
            living_base,
            mob_base,
            raider_base: RaiderBase::new(),
            entity_data: SyncMutex::new(entity_data),
            state: SyncMutex::new(RavagerState::default()),
        };
        ravager.set_xp_reward(XP_REWARD);
        ravager.set_pathfinding_malus(PathType::Leaves, 0.0);
        ravager
    }

    /// Vanilla `getAttackTick`.
    #[must_use]
    pub fn attack_tick(&self) -> i32 {
        self.state.lock().attack_tick
    }

    /// Vanilla `getStunnedTick`.
    #[must_use]
    pub fn stunned_tick(&self) -> i32 {
        self.state.lock().stunned_tick
    }

    /// Vanilla `getRoarTick`.
    #[must_use]
    pub fn roar_tick(&self) -> i32 {
        self.state.lock().roar_tick
    }

    fn is_busy(&self) -> bool {
        let state = self.state.lock();
        state.attack_tick > 0 || state.stunned_tick > 0 || state.roar_tick > 0
    }

    /// Vanilla `strongKnockback`: throws `entity` away from the ravager.
    fn strong_knockback(&self, entity: &dyn Entity) {
        let position = self.position();
        let target = entity.position();
        let xd = target.x - position.x;
        let zd = target.z - position.z;
        let dd = (xd * xd + zd * zd).max(KNOCKBACK_MIN_DISTANCE_SQR);
        entity.push_impulse(DVec3::new(
            xd / dd * KNOCKBACK_STRENGTH,
            KNOCKBACK_LIFT,
            zd / dd * KNOCKBACK_STRENGTH,
        ));
    }

    /// Vanilla `roar`: hurts and throws back everything around but other ravagers (and,
    /// without mob griefing, armor stands). Illagers are spared the damage and players the
    /// shove.
    fn roar(&self, world: &Arc<World>) {
        if !LivingEntity::is_alive(self) {
            return;
        }
        let Some(this) = world.get_entity_by_id(self.id()) else {
            return;
        };
        let griefing = world.get_game_rule(&MOB_GRIEFING);
        let targets = world.get_entities_in_aabb_matching(
            &self.bounding_box().inflate(ROAR_RADIUS),
            |entity| {
                entity
                    .as_living_entity()
                    .is_some_and(LivingEntity::is_alive)
                    && entity.downcast_type_key() != Self::TYPE_KEY
                    && (griefing || entity.entity_type() != &vanilla_entities::ARMOR_STAND)
            },
        );
        for target in targets {
            let Some(living) = target.as_living_entity() else {
                continue;
            };
            let is_illager = REGISTRY
                .entity_types
                .is_in_tag(target.entity_type(), &EntityTypeTag::ILLAGER);
            if !is_illager {
                let _ = living.hurt_server(
                    world,
                    &DamageSource::direct(&vanilla_damage_types::MOB_ATTACK, Arc::clone(&this)),
                    ROAR_DAMAGE,
                );
            }
            if target.as_player().is_none() {
                self.strong_knockback(target.as_ref());
            }
        }
        self.game_event_with_source_entity(&vanilla_game_events::ENTITY_ACTION, Some(self));
        self.broadcast_entity_event(EntityStatus::RavagerRoared);
    }

    /// The ravager part of vanilla `aiStep`, after the raider's: speed easing, leaf
    /// trampling and the attack, stun and roar timers.
    fn tick_ravager(&self) {
        let Some(world) = self.level() else {
            return;
        };
        if !LivingEntity::is_alive(self) {
            return;
        }
        {
            let max_speed = if self.target().is_some() {
                ATTACK_MOVEMENT_SPEED
            } else {
                BASE_MOVEMENT_SPEED
            };
            let immobile = self.is_immobile();
            let mut attributes = self.attributes().lock();
            if immobile {
                attributes.set_base_value(vanilla_attributes::MOVEMENT_SPEED, 0.0);
            } else {
                let base = attributes
                    .get_base_value(vanilla_attributes::MOVEMENT_SPEED)
                    .unwrap_or(BASE_MOVEMENT_SPEED);
                attributes.set_base_value(
                    vanilla_attributes::MOVEMENT_SPEED,
                    base + SPEED_EASING * (max_speed - base),
                );
            }
        }

        if self.horizontal_collision() && world.get_game_rule(&MOB_GRIEFING) {
            self.trample_leaves(&world);
        }

        let roar_now = {
            let mut state = self.state.lock();
            let mut roar_now = false;
            if state.roar_tick > 0 {
                state.roar_tick -= 1;
                roar_now = state.roar_tick == ROAR_HIT_TICK;
            }
            if state.attack_tick > 0 {
                state.attack_tick -= 1;
            }
            roar_now
        };
        if roar_now {
            self.roar(&world);
        }
        let stun_ended = {
            let mut state = self.state.lock();
            if state.stunned_tick > 0 {
                state.stunned_tick -= 1;
                // Vanilla `stunEffect` only adds client-side particles here.
                state.stunned_tick == 0
            } else {
                false
            }
        };
        if stun_ended {
            self.play_sound(&sound_events::ENTITY_RAVAGER_ROAR, 1.0, 1.0);
            self.state.lock().roar_tick = ROAR_DURATION;
        }
    }

    /// Vanilla's bumped-into-leaves branch of `aiStep`: breaks them, or hops when there
    /// were none.
    fn trample_leaves(&self, world: &Arc<World>) {
        let bb = self.bounding_box().inflate(LEAF_REACH);
        let mut destroyed = false;
        for pos in BlockPos::between_closed_coords(
            bb.min_x().floor() as i32,
            bb.min_y().floor() as i32,
            bb.min_z().floor() as i32,
            bb.max_x().floor() as i32,
            bb.max_y().floor() as i32,
            bb.max_z().floor() as i32,
        ) {
            let state = world.get_block_state(pos);
            if state.get_block().has_tag(&BlockTag::LEAVES) {
                destroyed = world.destroy_block_by_entity(pos, true, self) || destroyed;
            }
        }
        if !destroyed && self.on_ground() {
            self.jump_from_ground();
        }
    }
}

raider_entity! {
    RavagerEntity;
    sounds {
        ambient: &sound_events::ENTITY_RAVAGER_AMBIENT,
        hurt: &sound_events::ENTITY_RAVAGER_HURT,
        death: &sound_events::ENTITY_RAVAGER_DEATH,
    }
    raider {
        fn apply_raid_buffs(&self, _world: &Arc<World>, _wave: i32, _is_captain: bool) {}

        fn celebrate_sound(&self) -> SoundEventRef {
            &sound_events::ENTITY_RAVAGER_CELEBRATE
        }

        fn can_be_leader(&self) -> bool {
            false
        }

        fn raider_post_ai_step(&self, _entity: &SharedEntity) {
            self.tick_ravager();
        }

        fn save_raider_extra(&self, nbt: &mut NbtCompound) {
            let state = self.state.lock();
            nbt.insert(TAG_ATTACK_TICK, state.attack_tick);
            nbt.insert(TAG_STUN_TICK, state.stunned_tick);
            nbt.insert(TAG_ROAR_TICK, state.roar_tick);
        }

        fn load_raider_extra(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
            let mut state = self.state.lock();
            state.attack_tick = nbt.int_value(TAG_ATTACK_TICK).unwrap_or(0);
            state.stunned_tick = nbt.int_value(TAG_STUN_TICK).unwrap_or(0);
            state.roar_tick = nbt.int_value(TAG_ROAR_TICK).unwrap_or(0);
        }
    }
    entity {
        fn play_step_sound(&self, _pos: BlockPos, _block_state: BlockStateId) {
            self.play_sound(&sound_events::ENTITY_RAVAGER_STEP, STEP_VOLUME, 1.0);
        }
    }
    living {
        /// Vanilla `isImmobile`: still while attacking, stunned or roaring.
        fn is_immobile(&self) -> bool {
            self.default_is_immobile() || self.is_busy()
        }

        /// Vanilla `hasLineOfSight`: blind while stunned or roaring.
        fn has_line_of_sight(&self, target: &dyn Entity) -> bool {
            let blinded = {
                let state = self.state.lock();
                state.stunned_tick > 0 || state.roar_tick > 0
            };
            !blinded
                && self.has_line_of_sight_with(
                    target,
                    ClipBlockShape::Collider,
                    ClipFluid::None,
                    target.get_eye_y(),
                )
        }

        /// Vanilla `blockedByItem`: a shield stuns it half the time, else it shoves the
        /// defender away; not while it roars.
        fn blocked_by_item(
            &self,
            defender: &dyn LivingEntity,
            _source: &DamageSource,
            _damage: f32,
            _fully_blocked: bool,
        ) {
            if self.state.lock().roar_tick != 0 {
                return;
            }
            if rand::random::<f64>() < STUN_CHANCE {
                self.state.lock().stunned_tick = STUN_DURATION;
                self.play_sound(&sound_events::ENTITY_RAVAGER_STUNNED, 1.0, 1.0);
                self.broadcast_entity_event(EntityStatus::RavagerStunned);
                defender.push_entity(self);
            } else {
                self.strong_knockback(defender);
            }
            defender.mark_velocity_sync();
        }
    }
    mob {
        /// Vanilla `updateControlFlags`: only a raider rider leaves the ravager its own
        /// mind.
        fn update_control_flags(&self) {
            let no_controller = self.controlling_passenger().is_none_or(|passenger| {
                !passenger.is_mob()
                    || REGISTRY
                        .entity_types
                        .is_in_tag(passenger.entity_type(), &EntityTypeTag::RAIDERS)
            });
            let not_in_boat = self
                .vehicle()
                .is_none_or(|vehicle| !vehicle.entity_type().is_abstract_boat);
            let mut selector = self.mob_base.goal_selector().lock();
            selector.set_control(GoalControl::Move, no_controller);
            selector.set_control(GoalControl::Jump, no_controller && not_in_boat);
            selector.set_control(GoalControl::Look, no_controller);
            selector.set_control(GoalControl::Target, no_controller);
        }

        fn max_head_y_rot(&self) -> f32 {
            MAX_HEAD_Y_ROT
        }

        /// Vanilla `doHurtTarget`: the bite starts the attack animation.
        fn do_hurt_target(&self, entity: &SharedEntity, world: &World, target: &SharedEntity) -> bool {
            self.state.lock().attack_tick = ATTACK_DURATION;
            self.broadcast_entity_event(EntityStatus::StartAttacking);
            self.play_sound(&sound_events::ENTITY_RAVAGER_ATTACK, 1.0, 1.0);
            do_hurt_target_default(self, entity, world, target)
        }

        /// Vanilla `getAttackBoundingBox`: a little narrower than the default.
        fn attack_bounding_box(&self, horizontal_expansion: f64) -> WorldAabb {
            let default = self.mob_attack_bounding_box(horizontal_expansion);
            WorldAabb::new(
                default.min_x() + ATTACK_BOX_DEFLATE,
                default.min_y(),
                default.min_z() + ATTACK_BOX_DEFLATE,
                default.max_x() - ATTACK_BOX_DEFLATE,
                default.max_y(),
                default.max_z() - ATTACK_BOX_DEFLATE,
            )
        }

        /// Vanilla `checkSpawnObstruction`: no liquid in its box.
        fn check_spawn_obstruction(&self, level: &dyn ServerLevelAccessor) -> bool {
            !aabb_contains_any_liquid(level, self.bounding_box())
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;
    use std::sync::Arc;

    use glam::DVec3;
    use simdnbt::borrow::read_compound;
    use simdnbt::owned::NbtCompound;
    use steel_registry::{init_vanilla_registry, vanilla_entities};
    use steel_utils::ChunkPos;
    use steel_utils::types::Difficulty;

    use super::{ATTACK_DURATION, RavagerEntity, STUN_DURATION};
    use crate::behavior::init_behaviors;
    use crate::entity::entities::{PillagerEntity, ZombieEntity};
    use crate::entity::{Entity, LivingEntity, init_entities, next_entity_id};
    use crate::test_support::{TestWorld, fresh_test_world, insert_ready_full_chunk};
    use crate::world::World;

    const RAVAGER_POS: DVec3 = DVec3::new(8.5, 64.0, 8.5);

    fn world(key: &'static str) -> TestWorld {
        init_vanilla_registry();
        init_behaviors();
        init_entities();
        let fixture = fresh_test_world(key);
        insert_ready_full_chunk(&fixture.world, ChunkPos::new(0, 0));
        fixture.world.set_difficulty(Difficulty::Normal);
        fixture
    }

    fn add<E: Entity + 'static>(world: &Arc<World>, entity: E) -> Arc<E> {
        let entity = Arc::new(entity);
        world
            .try_add_entity(Arc::<E>::clone(&entity))
            .expect("the entity attaches to the loaded chunk");
        entity
    }

    fn ravager(world: &Arc<World>) -> Arc<RavagerEntity> {
        add(
            world,
            RavagerEntity::new(
                &vanilla_entities::RAVAGER,
                next_entity_id(),
                RAVAGER_POS,
                Arc::downgrade(world),
            ),
        )
    }

    #[test]
    fn the_roar_hurts_and_throws_back_all_but_illagers() {
        let fixture = world("ravager_roar");
        let world = &fixture.world;
        let ravager = ravager(world);
        let zombie = add(
            world,
            ZombieEntity::new(
                &vanilla_entities::ZOMBIE,
                next_entity_id(),
                RAVAGER_POS + DVec3::new(2.0, 0.0, 0.0),
                Arc::downgrade(world),
            ),
        );
        let pillager = add(
            world,
            PillagerEntity::new(
                &vanilla_entities::PILLAGER,
                next_entity_id(),
                RAVAGER_POS + DVec3::new(-2.0, 0.0, 0.0),
                Arc::downgrade(world),
            ),
        );
        let zombie_health = zombie.get_health();
        let pillager_health = pillager.get_health();

        ravager.roar(world);

        assert!(zombie.get_health() < zombie_health, "the zombie is hurt");
        assert!(
            zombie.velocity().x > 0.0,
            "and thrown away from the ravager"
        );
        assert!((pillager.get_health() - pillager_health).abs() < f32::EPSILON);
        assert!(pillager.velocity().x < 0.0, "illagers are only shoved");
    }

    #[test]
    fn a_stun_ends_in_a_roar() {
        let fixture = world("ravager_stun");
        let world = &fixture.world;
        let ravager = ravager(world);
        ravager.state.lock().stunned_tick = 1;
        ravager.tick_ravager();
        assert_eq!(ravager.stunned_tick(), 0);
        assert_eq!(ravager.roar_tick(), 20, "the stun ends with a roar");
        assert!(ravager.is_immobile());
    }

    #[test]
    fn a_stunned_ravager_is_blind_and_still() {
        let fixture = world("ravager_blind");
        let world = &fixture.world;
        let ravager = ravager(world);
        let zombie = add(
            world,
            ZombieEntity::new(
                &vanilla_entities::ZOMBIE,
                next_entity_id(),
                RAVAGER_POS + DVec3::new(3.0, 0.0, 0.0),
                Arc::downgrade(world),
            ),
        );
        assert!(ravager.has_line_of_sight(zombie.as_ref()));
        assert!(!ravager.is_immobile());
        ravager.state.lock().stunned_tick = STUN_DURATION;
        assert!(!ravager.has_line_of_sight(zombie.as_ref()));
        assert!(ravager.is_immobile());
    }

    #[test]
    fn its_timers_round_trip_through_nbt() {
        let fixture = world("ravager_nbt");
        let world = &fixture.world;
        let ravager = ravager(world);
        {
            let mut state = ravager.state.lock();
            state.attack_tick = ATTACK_DURATION;
            state.stunned_tick = 7;
            state.roar_tick = 3;
        }
        let mut nbt = NbtCompound::new();
        ravager.save_additional(&mut nbt);
        let mut bytes = Vec::new();
        nbt.write(&mut bytes);
        let borrowed = read_compound(&mut Cursor::new(bytes.as_slice()))
            .expect("the saved ravager reads back");
        let loaded = self::ravager(world);
        loaded.load_additional((&borrowed).into());
        assert_eq!(loaded.attack_tick(), ATTACK_DURATION);
        assert_eq!(loaded.stunned_tick(), 7);
        assert_eq!(loaded.roar_tick(), 3);
    }
}
