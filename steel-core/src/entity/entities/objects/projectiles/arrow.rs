//! Arrow projectile entity (`Arrow`): a plain or tipped arrow.
//!
//! Mirrors vanilla `Arrow` on the Steel `Projectile → AbstractArrow` trait stack. A
//! tipped arrow carries its potion on the pickup stack, applies it to what it hurts,
//! and loses it after lying in the ground for thirty seconds.

use std::sync::{Arc, Weak};

use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_macros::entity_behavior;
use steel_protocol::packets::game::SoundSource;
use steel_registry::data_components::PotionContents;
use steel_registry::data_components::vanilla_components::{POTION_CONTENTS, POTION_DURATION_SCALE};
use steel_registry::entity_type::EntityTypeRef;
use steel_registry::item_stack::ItemStack;
use steel_registry::mob_effect_instance::MobEffectInstance as SavedMobEffect;
use steel_registry::vanilla_entity_data::ArrowEntityData;
use steel_registry::{sound_events, vanilla_items};
use steel_utils::entity_events::EntityStatus;
use steel_utils::locks::SyncMutex;
use steel_utils::{DowncastType, DowncastTypeKey};

use crate::entity::entity::EntityEventSource as _;
use crate::entity::potion_contents::to_runtime_instance;
use crate::entity::projectile::ARROW_GRAVITY;
use crate::entity::{
    AbstractArrow, AbstractArrowSyncedData, ArrowBase, Entity, EntityBase, EntityBaseLoad,
    EntityMovementEmission, EntitySyncedData, LivingEntity, Projectile, ProjectileBase,
    SharedEntity,
};
use crate::physics::{MoveResult, MoverType};
use crate::player::Player;
use crate::world::{ClipHitResult, World};

/// Vanilla `Arrow.EXPOSED_POTION_DECAY_TIME`: a stuck tipped arrow loses its potion
/// after this many ticks in the ground.
const EXPOSED_POTION_DECAY_TIME: i32 = 600;
/// Vanilla `Arrow.NO_EFFECT_COLOR`.
const NO_EFFECT_COLOR: i32 = -1;

/// A plain or tipped arrow.
#[entity_behavior(class = "Arrow")]
pub struct ArrowEntity {
    /// Common entity fields (id, uuid, position, etc.).
    base: EntityBase,
    /// Vanilla entity type registered for this implementation.
    entity_type: EntityTypeRef,
    /// Synced flags, pierce level, in-ground state and effect color.
    entity_data: SyncMutex<ArrowEntityData>,
    /// Shared `Projectile` state (owner / left-owner / has-been-shot).
    projectile_base: ProjectileBase,
    /// Shared `AbstractArrow` state.
    arrow_base: ArrowBase,
}

// SAFETY: This key is owned by Steel and uniquely identifies `ArrowEntity`.
unsafe impl DowncastType for ArrowEntity {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity/arrow");
}

impl ArrowEntity {
    /// Creates an arrow carrying the default pickup item.
    #[must_use]
    pub fn new(entity_type: EntityTypeRef, id: i32, position: DVec3, world: Weak<World>) -> Self {
        Self::with_base(
            entity_type,
            EntityBase::new(id, position, entity_type.dimensions, world),
        )
    }

    /// Creates an arrow from saved base data.
    #[must_use]
    pub fn from_saved(entity_type: EntityTypeRef, load: EntityBaseLoad) -> Self {
        Self::with_base(
            entity_type,
            EntityBase::from_load(load, entity_type.dimensions),
        )
    }

    /// Vanilla `Arrow(level, x, y, z, pickupItemStack, firedFromWeapon)`.
    #[must_use]
    pub fn with_pickup_item(
        entity_type: EntityTypeRef,
        id: i32,
        position: DVec3,
        world: Weak<World>,
        pickup_item_stack: &ItemStack,
        fired_from_weapon: Option<&ItemStack>,
    ) -> Self {
        let arrow = Self::new(entity_type, id, position, world);
        arrow.init_arrow(pickup_item_stack, fired_from_weapon);
        arrow.update_color();
        arrow
    }

    fn with_base(entity_type: EntityTypeRef, base: EntityBase) -> Self {
        Self {
            base,
            entity_type,
            entity_data: SyncMutex::new(ArrowEntityData::new()),
            projectile_base: ProjectileBase::new(),
            arrow_base: ArrowBase::new(
                ItemStack::new(&vanilla_items::ARROW),
                &sound_events::ENTITY_ARROW_HIT,
            ),
        }
    }

    /// Vanilla `Arrow.getPotionContents`.
    fn potion_contents(&self) -> PotionContents {
        self.pickup_item_stack_origin()
            .get_or_default(POTION_CONTENTS, PotionContents::empty())
    }

    /// Vanilla `Arrow.addEffect`: the arrow (and the item it drops) carries one more
    /// effect, as stray, bogged and parched arrows do.
    pub fn add_effect(&self, effect: SavedMobEffect) {
        let mut stack = self.pickup_item_stack_origin();
        stack.set(
            POTION_CONTENTS,
            self.potion_contents().with_effect_added(effect),
        );
        self.arrow_set_pickup_item_stack(stack);
        self.update_color();
    }

    /// Vanilla `Arrow.getPotionDurationScale`.
    fn potion_duration_scale(&self) -> f32 {
        self.pickup_item_stack_origin()
            .get_or_default(POTION_DURATION_SCALE, 1.0)
    }

    /// Vanilla `Arrow.updateColor`.
    fn update_color(&self) {
        let contents = self.potion_contents();
        let color = if contents == PotionContents::empty() {
            NO_EFFECT_COLOR
        } else {
            contents.get_color()
        };
        self.entity_data.lock().id_effect_color.set(color);
    }

    /// Vanilla `Arrow.getColor`.
    #[must_use]
    pub fn color(&self) -> i32 {
        *self.entity_data.lock().id_effect_color.get()
    }
}

impl Entity for ArrowEntity {
    fn base(&self) -> &EntityBase {
        &self.base
    }

    fn entity_type(&self) -> EntityTypeRef {
        self.entity_type
    }

    fn tick(self: Arc<Self>) {
        Arc::clone(&self).arrow_tick();
        // Vanilla `Arrow.tick` server half.
        if self.is_in_ground()
            && self.in_ground_time() != 0
            && self.potion_contents() != PotionContents::empty()
            && self.in_ground_time() >= EXPOSED_POTION_DECAY_TIME
        {
            self.broadcast_entity_event(EntityStatus::TippedArrow);
            self.set_pickup_item_stack(ItemStack::new(&vanilla_items::ARROW));
        }
    }

    fn get_default_gravity(&self) -> f64 {
        ARROW_GRAVITY
    }

    fn sound_source(&self) -> SoundSource {
        SoundSource::Neutral
    }

    fn spawn_data(&self) -> i32 {
        self.get_owner().map_or(0, |owner| owner.id())
    }

    fn restore_owner_reference(&self, owner: &SharedEntity) {
        self.cache_owner_entity(owner);
    }

    fn projectile_owner_uuid(&self) -> Option<uuid::Uuid> {
        self.owner_uuid()
    }

    fn projectile_owner(&self) -> Option<SharedEntity> {
        self.get_owner()
    }

    fn synced_data(&self) -> Option<&dyn EntitySyncedData> {
        Some(&self.entity_data)
    }

    fn player_touch(self: Arc<Self>, player: &Arc<Player>) {
        self.arrow_player_touch(player);
    }

    fn is_pushed_by_fluid(&self) -> bool {
        !self.is_in_ground()
    }

    fn push_impulse(&self, impulse: DVec3) {
        if !self.is_in_ground() {
            self.default_push_impulse(impulse);
        }
    }

    fn move_entity(self: Arc<Self>, mover_type: MoverType, delta: DVec3) -> Option<MoveResult> {
        let result = Arc::clone(&self).default_move_entity(mover_type, delta);
        if mover_type != MoverType::SelfMovement && self.should_fall() {
            self.start_falling();
        }
        result
    }

    fn attackable(&self) -> bool {
        self.arrow_attackable()
    }

    fn movement_emission(&self) -> EntityMovementEmission {
        EntityMovementEmission::None
    }

    fn on_above_bubble_column(&self, drag_down: bool, pos: steel_utils::BlockPos) {
        if !self.is_in_ground() {
            self.on_above_bubble_column_projectile(drag_down, pos);
        }
    }

    fn on_inside_bubble_column(&self, drag_down: bool) {
        if !self.is_in_ground() {
            self.on_inside_bubble_column_projectile(drag_down);
        }
    }

    fn save_additional(&self, nbt: &mut NbtCompound) {
        self.save_arrow(nbt);
    }

    fn load_additional(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.load_arrow(nbt);
    }
}

impl Projectile for ArrowEntity {
    fn projectile_base(&self) -> &ProjectileBase {
        &self.projectile_base
    }

    fn set_owner_entity(&self, owner: Option<&SharedEntity>) {
        self.set_arrow_owner(owner);
    }

    fn shoot(&self, direction: DVec3, power: f32, uncertainty: f32) {
        self.arrow_shoot(direction, power, uncertainty);
    }

    fn can_hit_entity(&self, entity: &dyn Entity) -> bool {
        self.arrow_can_hit_entity(entity)
    }

    fn should_bounce_on_world_border(&self) -> bool {
        true
    }

    fn on_hit_entity(self: Arc<Self>, entity: &SharedEntity, _location: DVec3) {
        self.arrow_on_hit_entity(entity);
    }

    fn on_hit_block(self: Arc<Self>, hit: &ClipHitResult) {
        self.arrow_on_hit_block(hit);
    }
}

impl AbstractArrow for ArrowEntity {
    fn arrow_base(&self) -> &ArrowBase {
        &self.arrow_base
    }

    fn arrow_synced_data(&self) -> &dyn AbstractArrowSyncedData {
        &self.entity_data
    }

    fn get_default_pickup_item(&self) -> ItemStack {
        ItemStack::new(&vanilla_items::ARROW)
    }

    fn set_pickup_item_stack(&self, stack: ItemStack) {
        self.arrow_set_pickup_item_stack(stack);
        self.update_color();
    }

    fn do_post_hurt_effects(&self, mob: &dyn LivingEntity) {
        let owner = self.get_owner();
        let effect_source = owner
            .as_deref()
            .unwrap_or_else(|| self.as_entity_event_source());
        let duration_scale = self.potion_duration_scale();
        for effect in self.potion_contents().all_effects() {
            let scaled = effect.with_scaled_duration(duration_scale);
            mob.add_mob_effect_with_source(
                to_runtime_instance(&scaled, scaled.duration()),
                Some(effect_source),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use simdnbt::borrow::read_compound;
    use steel_registry::items::ItemRef;
    use steel_registry::{
        init_vanilla_registry, vanilla_blocks, vanilla_damage_types, vanilla_entities,
        vanilla_mob_effects, vanilla_potions,
    };
    use steel_utils::types::UpdateFlags;
    use steel_utils::{BlockPos, ChunkPos};

    use super::*;
    use crate::behavior::init_behaviors;
    use crate::entity::entities::PigEntity;
    use crate::entity::projectile::{DESPAWN_LIFE, SHAKE_TIME};
    use crate::entity::{ArrowPickup, next_entity_id};
    use crate::test_support::{
        TestPlayerBuilder, TestWorld, fresh_test_world, insert_ready_full_chunk,
    };

    const WALL: BlockPos = BlockPos::new(8, 65, 8);
    const ARROW_START: DVec3 = DVec3::new(4.5, 65.5, 8.5);
    const MAX_FLIGHT_TICKS: usize = 20;

    fn world_with_wall(name: &'static str) -> TestWorld {
        init_vanilla_registry();
        init_behaviors();
        let fixture = fresh_test_world(name);
        insert_ready_full_chunk(&fixture.world, ChunkPos::new(0, 0));
        assert!(fixture.world.set_block(
            WALL,
            vanilla_blocks::STONE.default_state(),
            UpdateFlags::UPDATE_NONE
        ));
        fixture
    }

    fn arrow_in(world: &Arc<World>, position: DVec3, pickup_item: &ItemStack) -> Arc<ArrowEntity> {
        let arrow = Arc::new(ArrowEntity::with_pickup_item(
            &vanilla_entities::ARROW,
            next_entity_id(),
            position,
            Arc::downgrade(world),
            pickup_item,
            None,
        ));
        world
            .try_add_entity(Arc::<ArrowEntity>::clone(&arrow))
            .expect("arrow should attach to the loaded chunk");
        arrow
    }

    fn fly_into_wall(world: &Arc<World>) -> Arc<ArrowEntity> {
        let arrow = arrow_in(world, ARROW_START, &ItemStack::new(&vanilla_items::ARROW));
        arrow.set_velocity(DVec3::new(1.0, 0.0, 0.0));
        for _ in 0..MAX_FLIGHT_TICKS {
            if arrow.is_in_ground() {
                break;
            }
            Arc::clone(&arrow).tick();
        }
        assert!(arrow.is_in_ground(), "the arrow should stick in the wall");
        arrow
    }

    fn arrows_held(player: &Player, item: ItemRef) -> i32 {
        player
            .inventory
            .lock()
            .get_items()
            .iter()
            .filter(|stack| stack.is(item))
            .map(ItemStack::count)
            .sum()
    }

    #[test]
    fn an_arrow_sticks_just_short_of_the_block_it_hits() {
        let fixture = world_with_wall("arrow_sticks_in_wall");
        let arrow = fly_into_wall(&fixture.world);

        assert_eq!(arrow.velocity(), DVec3::ZERO);
        let x = arrow.position().x;
        assert!(
            x < f64::from(WALL.x()) && x > f64::from(WALL.x()) - 0.1,
            "stuck at x = {x}"
        );
        assert_eq!(arrow.shake_time(), SHAKE_TIME);
        assert!(!arrow.is_crit_arrow());
    }

    #[test]
    fn a_stuck_arrow_only_comes_free_once_it_stops_shaking() {
        let fixture = world_with_wall("arrow_pickup_after_shake");
        let world = &fixture.world;
        let arrow = fly_into_wall(world);
        arrow.set_pickup(ArrowPickup::Allowed);
        let player = TestPlayerBuilder::new(Arc::clone(world), "Archer", next_entity_id()).build();

        Arc::clone(&arrow).player_touch(&player);
        assert!(!arrow.is_removed(), "still shaking");

        for _ in 0..SHAKE_TIME {
            Arc::clone(&arrow).tick();
        }
        Arc::clone(&arrow).player_touch(&player);

        assert!(arrow.is_removed());
        assert_eq!(arrows_held(&player, &vanilla_items::ARROW), 1);
    }

    #[test]
    fn disallowed_and_creative_only_arrows_stay_out_of_survival_inventories() {
        let fixture = world_with_wall("arrow_pickup_rules");
        let world = &fixture.world;
        let player = TestPlayerBuilder::new(Arc::clone(world), "Archer", next_entity_id()).build();
        for pickup in [ArrowPickup::Disallowed, ArrowPickup::CreativeOnly] {
            let arrow = fly_into_wall(world);
            arrow.set_pickup(pickup);
            for _ in 0..SHAKE_TIME {
                Arc::clone(&arrow).tick();
            }

            Arc::clone(&arrow).player_touch(&player);

            assert!(!arrow.is_removed(), "{pickup:?} arrow stays");
        }
        assert_eq!(arrows_held(&player, &vanilla_items::ARROW), 0);
    }

    #[test]
    fn a_player_owner_makes_an_arrow_pickable() {
        let fixture = world_with_wall("arrow_player_owner");
        let world = &fixture.world;
        let arrow = arrow_in(world, ARROW_START, &ItemStack::new(&vanilla_items::ARROW));
        let player: SharedEntity =
            TestPlayerBuilder::new(Arc::clone(world), "Archer", next_entity_id()).build();

        arrow.set_owner_entity(Some(&player));

        assert_eq!(arrow.pickup(), ArrowPickup::Allowed);
    }

    #[test]
    fn an_arrow_hurts_for_its_speed_times_its_base_damage() {
        let fixture = world_with_wall("arrow_hits_pig");
        let world = &fixture.world;
        let pig = Arc::new(PigEntity::new(
            &vanilla_entities::PIG,
            next_entity_id(),
            DVec3::new(6.5, 65.0, 8.5),
            Arc::downgrade(world),
        ));
        world
            .try_add_entity(Arc::<PigEntity>::clone(&pig))
            .expect("pig should attach to the loaded chunk");
        let arrow = arrow_in(world, ARROW_START, &ItemStack::new(&vanilla_items::ARROW));
        arrow.set_velocity(DVec3::new(3.0, 0.0, 0.0));

        Arc::clone(&arrow).tick();

        // ceil(3.0 * 2.0) = 6 of the pig's 10 health.
        assert_eq!(pig.get_health(), 4.0);
        assert_eq!(pig.arrow_count(), 1);
        assert!(arrow.is_removed());
        let source = pig.last_damage_source().expect("the pig was shot");
        assert_eq!(source.damage_type.key, vanilla_damage_types::ARROW.key);
        assert_eq!(
            source.causing_entity().map(|cause| cause.uuid()),
            Some(arrow.uuid()),
            "an ownerless arrow credits itself"
        );
    }

    #[test]
    fn stuck_arrows_work_out_of_a_mob_over_time() {
        init_vanilla_registry();
        let fixture = fresh_test_world("arrow_count_decay");
        let world = &fixture.world;
        insert_ready_full_chunk(world, ChunkPos::new(0, 0));
        let pig = Arc::new(PigEntity::new(
            &vanilla_entities::PIG,
            next_entity_id(),
            DVec3::new(6.5, 65.0, 8.5),
            Arc::downgrade(world),
        ));
        pig.set_arrow_count(1);

        // Vanilla `20 * (30 - 1)` ticks.
        for _ in 0..579 {
            pig.living_base().tick_arrows();
        }
        assert_eq!(pig.living_base().arrow_count(), 1);
        assert_eq!(pig.living_base().tick_arrows(), Some(0));
    }

    #[test]
    fn stuck_arrows_despawn_after_a_minute() {
        let fixture = world_with_wall("arrow_despawns");
        let arrow = fly_into_wall(&fixture.world);

        for _ in 1..DESPAWN_LIFE {
            Arc::clone(&arrow).tick();
        }
        assert!(!arrow.is_removed());
        Arc::clone(&arrow).tick();

        assert!(arrow.is_removed());
    }

    #[test]
    fn a_stuck_arrow_falls_when_its_block_is_removed() {
        let fixture = world_with_wall("arrow_falls");
        let world = &fixture.world;
        let arrow = fly_into_wall(world);
        assert!(world.set_block(
            WALL,
            vanilla_blocks::AIR.default_state(),
            UpdateFlags::UPDATE_NONE
        ));

        Arc::clone(&arrow).tick();

        assert!(!arrow.is_in_ground());
        assert_eq!(arrow.life(), 0);
    }

    #[test]
    fn tipped_arrows_show_and_apply_their_potion() {
        let fixture = world_with_wall("tipped_arrow_hits_pig");
        let world = &fixture.world;
        let pig = Arc::new(PigEntity::new(
            &vanilla_entities::PIG,
            next_entity_id(),
            DVec3::new(6.5, 65.0, 8.5),
            Arc::downgrade(world),
        ));
        world
            .try_add_entity(Arc::<PigEntity>::clone(&pig))
            .expect("pig should attach to the loaded chunk");
        let tipped = PotionContents::create_item_stack(
            &vanilla_items::TIPPED_ARROW,
            &vanilla_potions::POISON,
        );
        let arrow = arrow_in(world, ARROW_START, &tipped);
        assert_eq!(
            arrow.color(),
            PotionContents::of(&vanilla_potions::POISON).get_color()
        );
        arrow.set_velocity(DVec3::new(1.0, 0.0, 0.0));

        for _ in 0..MAX_FLIGHT_TICKS {
            if arrow.is_removed() {
                break;
            }
            Arc::clone(&arrow).tick();
        }

        assert!(pig.has_mob_effect(vanilla_mob_effects::POISON));
    }

    #[test]
    fn a_stuck_tipped_arrow_loses_its_potion_after_thirty_seconds() {
        let fixture = world_with_wall("tipped_arrow_decays");
        let world = &fixture.world;
        let tipped = PotionContents::create_item_stack(
            &vanilla_items::TIPPED_ARROW,
            &vanilla_potions::POISON,
        );
        let arrow = arrow_in(world, ARROW_START, &tipped);
        arrow.set_velocity(DVec3::new(1.0, 0.0, 0.0));
        while !arrow.is_in_ground() {
            Arc::clone(&arrow).tick();
        }

        for _ in 0..EXPOSED_POTION_DECAY_TIME {
            Arc::clone(&arrow).tick();
        }

        assert!(arrow.pickup_item_stack_origin().is(&vanilla_items::ARROW));
        assert_eq!(arrow.color(), NO_EFFECT_COLOR);
    }

    #[test]
    fn arrows_save_and_load_their_state() {
        let fixture = world_with_wall("arrow_save_load");
        let world = &fixture.world;
        let arrow = fly_into_wall(world);
        arrow.set_pickup(ArrowPickup::CreativeOnly);
        arrow.set_base_damage(5.5);
        let mut nbt = NbtCompound::new();
        arrow.save_additional(&mut nbt);

        let loaded = ArrowEntity::new(
            &vanilla_entities::ARROW,
            next_entity_id(),
            DVec3::ZERO,
            Arc::downgrade(world),
        );
        let mut bytes = Vec::new();
        nbt.write(&mut bytes);
        let borrowed = read_compound(&mut Cursor::new(&bytes))
            .unwrap_or_else(|error| panic!("saved arrow NBT should reborrow: {error}"));
        loaded.load_additional((&borrowed).into());

        assert!(loaded.is_in_ground());
        assert_eq!(loaded.pickup(), ArrowPickup::CreativeOnly);
        assert_eq!(loaded.base_damage(), 5.5);
        assert_eq!(loaded.shake_time(), arrow.shake_time());
        assert!(loaded.pickup_item_stack_origin().is(&vanilla_items::ARROW));
    }
}
