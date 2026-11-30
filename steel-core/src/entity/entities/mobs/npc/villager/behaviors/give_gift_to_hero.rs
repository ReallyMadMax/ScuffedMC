//! Vanilla `GiveGiftToHero`.

use steel_registry::villager_profession::VillagerProfessionRef;
use steel_registry::{vanilla_mob_effects, vanilla_villager_professions};

use super::super::VillagerEntity;
use crate::entity::ai::brain::behavior::{
    Behavior, BehaviorContext, BehaviorHooks, BehaviorUtils, EntityTracker,
};
use crate::entity::ai::brain::memory::{self, LivingEntityHandle, MemoryStatus, PlayerHandle};
use crate::entity::{AgeableMob, Entity, LivingEntity};
use crate::loot::{LootTableRef, vanilla_loot_tables};

/// Vanilla `THROW_GIFT_AT_DISTANCE`, in blocks.
const THROW_GIFT_AT_DISTANCE: f64 = 5.0;
/// Vanilla `THROW_GIFT_AT_DISTANCE` as the walk's close-enough distance.
const WALK_CLOSE_ENOUGH_DISTANCE: i32 = 5;
/// Vanilla `MIN_TIME_BETWEEN_GIFTS` and `MAX_TIME_BETWEEN_GIFTS`, in ticks.
const MIN_TIME_BETWEEN_GIFTS: i32 = 600;
const MAX_TIME_BETWEEN_GIFTS: i32 = 6600;
/// Vanilla `TIME_TO_DELAY_FOR_HEAD_TO_FINISH_TURNING`, in ticks.
const TIME_TO_DELAY_FOR_HEAD_TO_FINISH_TURNING: i64 = 20;
/// Vanilla `SPEED_MODIFIER`.
const SPEED_MODIFIER: f32 = 0.5;
/// Vanilla `GIFTS`: each profession's gift loot table.
static GIFTS: [(VillagerProfessionRef, LootTableRef); 13] = [
    (
        &vanilla_villager_professions::ARMORER,
        &vanilla_loot_tables::GAMEPLAY_HERO_OF_THE_VILLAGE_ARMORER_GIFT,
    ),
    (
        &vanilla_villager_professions::BUTCHER,
        &vanilla_loot_tables::GAMEPLAY_HERO_OF_THE_VILLAGE_BUTCHER_GIFT,
    ),
    (
        &vanilla_villager_professions::CARTOGRAPHER,
        &vanilla_loot_tables::GAMEPLAY_HERO_OF_THE_VILLAGE_CARTOGRAPHER_GIFT,
    ),
    (
        &vanilla_villager_professions::CLERIC,
        &vanilla_loot_tables::GAMEPLAY_HERO_OF_THE_VILLAGE_CLERIC_GIFT,
    ),
    (
        &vanilla_villager_professions::FARMER,
        &vanilla_loot_tables::GAMEPLAY_HERO_OF_THE_VILLAGE_FARMER_GIFT,
    ),
    (
        &vanilla_villager_professions::FISHERMAN,
        &vanilla_loot_tables::GAMEPLAY_HERO_OF_THE_VILLAGE_FISHERMAN_GIFT,
    ),
    (
        &vanilla_villager_professions::FLETCHER,
        &vanilla_loot_tables::GAMEPLAY_HERO_OF_THE_VILLAGE_FLETCHER_GIFT,
    ),
    (
        &vanilla_villager_professions::LEATHERWORKER,
        &vanilla_loot_tables::GAMEPLAY_HERO_OF_THE_VILLAGE_LEATHERWORKER_GIFT,
    ),
    (
        &vanilla_villager_professions::LIBRARIAN,
        &vanilla_loot_tables::GAMEPLAY_HERO_OF_THE_VILLAGE_LIBRARIAN_GIFT,
    ),
    (
        &vanilla_villager_professions::MASON,
        &vanilla_loot_tables::GAMEPLAY_HERO_OF_THE_VILLAGE_MASON_GIFT,
    ),
    (
        &vanilla_villager_professions::SHEPHERD,
        &vanilla_loot_tables::GAMEPLAY_HERO_OF_THE_VILLAGE_SHEPHERD_GIFT,
    ),
    (
        &vanilla_villager_professions::TOOLSMITH,
        &vanilla_loot_tables::GAMEPLAY_HERO_OF_THE_VILLAGE_TOOLSMITH_GIFT,
    ),
    (
        &vanilla_villager_professions::WEAPONSMITH,
        &vanilla_loot_tables::GAMEPLAY_HERO_OF_THE_VILLAGE_WEAPONSMITH_GIFT,
    ),
];

/// Walks to a visible Hero of the Village and throws them a gift from the profession's
/// loot table (vanilla `GiveGiftToHero`).
pub struct GiveGiftToHero {
    time_until_next_gift: i32,
    gift_given_during_this_run: bool,
    time_since_start: i64,
}

impl GiveGiftToHero {
    /// The behavior, which runs at most `time_to_run` ticks.
    #[must_use]
    pub fn new(time_to_run: i32) -> Behavior<Self> {
        Behavior::with_duration(
            vec![
                (memory::WALK_TARGET.key(), MemoryStatus::Registered),
                (memory::LOOK_TARGET.key(), MemoryStatus::Registered),
                (memory::INTERACTION_TARGET.key(), MemoryStatus::Registered),
                (
                    memory::NEAREST_VISIBLE_PLAYER.key(),
                    MemoryStatus::ValuePresent,
                ),
            ],
            time_to_run,
            Self {
                time_until_next_gift: MIN_TIME_BETWEEN_GIFTS,
                gift_given_during_this_run: false,
                time_since_start: 0,
            },
        )
    }

    fn throw_gift(villager: &VillagerEntity, target: &dyn Entity) {
        let target_position = target.position();
        villager.drop_from_gift_loot_table(
            Self::loot_table_to_throw(villager),
            &mut |_world, item_stack| {
                BehaviorUtils::throw_item(villager, item_stack, target_position);
            },
        );
    }

    fn loot_table_to_throw(villager: &VillagerEntity) -> LootTableRef {
        if AgeableMob::is_baby(villager) {
            return &vanilla_loot_tables::GAMEPLAY_HERO_OF_THE_VILLAGE_BABY_GIFT;
        }
        let profession = villager.villager_data().profession();
        GIFTS
            .iter()
            .find(|(gift_profession, _)| gift_profession.key == profession.key)
            .map_or(
                &vanilla_loot_tables::GAMEPLAY_HERO_OF_THE_VILLAGE_UNEMPLOYED_GIFT,
                |(_, loot_table)| *loot_table,
            )
    }

    fn is_hero_visible(body: &VillagerEntity) -> bool {
        Self::nearest_targetable_hero(body).is_some()
    }

    fn nearest_targetable_hero(body: &VillagerEntity) -> Option<PlayerHandle> {
        body.living_base()
            .brain()
            .get_memory(&memory::NEAREST_VISIBLE_PLAYER)
            .filter(Self::is_hero)
    }

    fn is_hero(player: &PlayerHandle) -> bool {
        player.has_mob_effect(vanilla_mob_effects::HERO_OF_THE_VILLAGE)
    }

    fn is_within_throwing_distance(villager: &VillagerEntity, player: &PlayerHandle) -> bool {
        villager
            .block_position()
            .closer_than(player.block_position(), THROW_GIFT_AT_DISTANCE)
    }

    fn calculate_time_until_next_gift() -> i32 {
        MIN_TIME_BETWEEN_GIFTS
            + rand::random_range(0..=MAX_TIME_BETWEEN_GIFTS - MIN_TIME_BETWEEN_GIFTS)
    }
}

impl BehaviorHooks<VillagerEntity> for GiveGiftToHero {
    fn check_extra_start_conditions(&mut self, ctx: &BehaviorContext<'_, VillagerEntity>) -> bool {
        if !Self::is_hero_visible(ctx.body) {
            return false;
        }
        if self.time_until_next_gift > 0 {
            self.time_until_next_gift -= 1;
            return false;
        }
        true
    }

    fn start(&mut self, ctx: &BehaviorContext<'_, VillagerEntity>) {
        self.gift_given_during_this_run = false;
        self.time_since_start = ctx.game_time;
        let Some(player) = Self::nearest_targetable_hero(ctx.body) else {
            return;
        };
        let player_entity = player.entity();
        ctx.brain().set_memory(
            &memory::INTERACTION_TARGET,
            LivingEntityHandle::from(player),
        );
        BehaviorUtils::look_at_entity(ctx.body, &player_entity);
    }

    fn can_still_use(&mut self, ctx: &BehaviorContext<'_, VillagerEntity>) -> bool {
        Self::is_hero_visible(ctx.body) && !self.gift_given_during_this_run
    }

    fn tick(&mut self, ctx: &BehaviorContext<'_, VillagerEntity>) {
        let Some(player) = Self::nearest_targetable_hero(ctx.body) else {
            return;
        };
        let player_entity = player.entity();
        BehaviorUtils::look_at_entity(ctx.body, &player_entity);
        if !Self::is_within_throwing_distance(ctx.body, &player) {
            BehaviorUtils::set_walk_and_look_target_memories(
                ctx.body,
                EntityTracker::new(player_entity, true).into(),
                SPEED_MODIFIER,
                WALK_CLOSE_ENOUGH_DISTANCE,
            );
            return;
        }
        if ctx.game_time - self.time_since_start > TIME_TO_DELAY_FOR_HEAD_TO_FINISH_TURNING {
            Self::throw_gift(ctx.body, player_entity.as_ref());
            self.gift_given_during_this_run = true;
        }
    }

    fn stop(&mut self, ctx: &BehaviorContext<'_, VillagerEntity>) {
        self.time_until_next_gift = Self::calculate_time_until_next_gift();
        let brain = ctx.brain();
        brain.erase_memory(&memory::INTERACTION_TARGET);
        brain.erase_memory(&memory::WALK_TARGET);
        brain.erase_memory(&memory::LOOK_TARGET);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use steel_registry::{vanilla_items, vanilla_mob_effects, vanilla_villager_professions};

    use super::super::test_fixture::{Fixture, TestVillager, on_floor};
    use super::GiveGiftToHero;
    use crate::entity::ai::brain::behavior::{BehaviorControl as _, BehaviorStatus};
    use crate::entity::ai::brain::memory::{self, PlayerHandle};
    use crate::entity::{AgeableMob as _, Entity as _, LivingEntity as _, MobEffectInstance};
    use crate::loot::vanilla_loot_tables;
    use crate::player::Player;

    const TIME_TO_RUN: i32 = 100;
    /// Vanilla `GiveGiftToHero.timeUntilNextGift` before the first gift.
    const FIRST_GIFT_DELAY: i64 = 600;
    const HERO_TICKS: i32 = 20_000;

    fn hero_nearby(key: &'static str) -> (Fixture, TestVillager, Arc<Player>) {
        let fixture = Fixture::new(key);
        let villager = fixture.spawn_villager(on_floor(4.5, 8.5));
        let player = fixture.spawn_player(on_floor(7.5, 8.5));
        villager.brain().set_memory(
            &memory::NEAREST_VISIBLE_PLAYER,
            PlayerHandle::new(Arc::clone(&player)),
        );
        (fixture, villager, player)
    }

    fn crown(player: &Player) {
        assert!(player.add_mob_effect(MobEffectInstance::with_duration(
            vanilla_mob_effects::HERO_OF_THE_VILLAGE,
            HERO_TICKS,
            0,
        )));
    }

    #[test]
    fn the_first_gift_waits_thirty_seconds_of_seeing_the_hero() {
        let (fixture, villager, player) = hero_nearby("give_gift_first_delay");
        let mut behavior = GiveGiftToHero::new(TIME_TO_RUN);
        for _ in 0..FIRST_GIFT_DELAY * 2 {
            assert!(
                !fixture.try_start(&villager, &mut behavior),
                "only heroes get gifts"
            );
        }

        crown(&player);
        let attempts = (1..=FIRST_GIFT_DELAY + 1)
            .find(|_| fixture.try_start(&villager, &mut behavior))
            .expect("the gift run starts");

        assert_eq!(attempts, FIRST_GIFT_DELAY + 1);
        assert!(
            villager
                .brain()
                .is_memory_value(&memory::INTERACTION_TARGET, |target| {
                    target.is(&*player)
                })
        );
    }

    #[test]
    fn a_close_hero_gets_one_gift_a_second_after_the_villager_turns_to_them() {
        let (fixture, villager, player) = hero_nearby("give_gift_throw");
        crown(&player);
        let mut behavior = GiveGiftToHero::new(TIME_TO_RUN);
        fixture.run_until_started(&villager, &mut behavior);

        for _ in 0..20 {
            fixture.tick(&villager, &mut behavior);
        }
        assert!(
            fixture.dropped_items().is_empty(),
            "the head is still turning"
        );
        fixture.tick(&villager, &mut behavior);
        let gifts = fixture.dropped_items();
        assert_eq!(gifts.len(), 1);
        assert!(
            gifts[0].is(&vanilla_items::WHEAT_SEEDS),
            "the jobless villager's gift"
        );

        fixture.tick(&villager, &mut behavior);
        assert_eq!(behavior.status(), BehaviorStatus::Stopped);
        assert!((600..=6600).contains(&behavior.hooks().time_until_next_gift));
        for forgotten in [
            memory::INTERACTION_TARGET.key(),
            memory::WALK_TARGET.key(),
            memory::LOOK_TARGET.key(),
        ] {
            assert!(!villager.brain().has_memory_value(forgotten));
        }
    }

    #[test]
    fn a_far_hero_is_walked_to() {
        let (fixture, villager, player) = hero_nearby("give_gift_walk");
        crown(&player);
        assert!(player.try_set_position(on_floor(12.5, 8.5)).is_ok());
        let mut behavior = GiveGiftToHero::new(TIME_TO_RUN);
        fixture.run_until_started(&villager, &mut behavior);

        fixture.tick(&villager, &mut behavior);

        let walk_target = villager
            .brain()
            .get_memory(&memory::WALK_TARGET)
            .expect("the villager walks over");
        assert_eq!(walk_target.close_enough_dist(), 5);
    }

    #[test]
    fn babies_give_the_baby_gift_and_professions_their_own() {
        let fixture = Fixture::new("give_gift_tables");
        let villager = fixture.spawn_villager(on_floor(4.5, 8.5));
        let gift = |villager: &TestVillager| {
            GiveGiftToHero::loot_table_to_throw(&villager.villager)
                .key
                .clone()
        };
        assert_eq!(
            gift(&villager),
            vanilla_loot_tables::GAMEPLAY_HERO_OF_THE_VILLAGE_UNEMPLOYED_GIFT.key
        );

        let data = villager.villager.villager_data();
        villager
            .villager
            .set_villager_data(data.with_profession(&vanilla_villager_professions::NITWIT));
        assert_eq!(
            gift(&villager),
            vanilla_loot_tables::GAMEPLAY_HERO_OF_THE_VILLAGE_UNEMPLOYED_GIFT.key
        );
        villager
            .villager
            .set_villager_data(data.with_profession(&vanilla_villager_professions::LIBRARIAN));
        assert_eq!(
            gift(&villager),
            vanilla_loot_tables::GAMEPLAY_HERO_OF_THE_VILLAGE_LIBRARIAN_GIFT.key
        );

        villager
            .villager
            .set_age(villager.villager.get_baby_start_age());
        assert_eq!(
            gift(&villager),
            vanilla_loot_tables::GAMEPLAY_HERO_OF_THE_VILLAGE_BABY_GIFT.key
        );
    }
}
