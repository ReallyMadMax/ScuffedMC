//! The piglin's own brain behaviors (vanilla `monster/piglin`).

use steel_registry::data_components::vanilla_components::BLOCKS_ATTACKS;
use steel_registry::vanilla_entities;

use super::PiglinEntity;
use super::ai::{PiglinAi, TIME_BETWEEN_HUNTS};
use crate::entity::ai::brain::behavior::{
    BehaviorBuilder, BehaviorContext, BehaviorControl, BehaviorUtils, absent, present, registered,
};
use crate::entity::ai::brain::memory;
use crate::entity::{LivingEntity, Mob as _};
use crate::inventory::equipment::EquipmentSlot;

/// Vanilla `RememberIfHoglinWasKilled`: a hoglin kill satisfies the hunt for a while.
pub(super) struct RememberIfHoglinWasKilled;

impl RememberIfHoglinWasKilled {
    pub(super) fn create<E: LivingEntity>() -> impl BehaviorControl<E> {
        BehaviorBuilder::create(
            (
                present(&memory::ATTACK_TARGET),
                registered(&memory::HUNTED_RECENTLY),
            ),
            |ctx: &BehaviorContext<'_, E>, (attack_target, hunted_recently)| {
                let target = attack_target.get();
                if target.entity().entity_type() == &vanilla_entities::HOGLIN
                    && target.living().is_some_and(LivingEntity::is_dead_or_dying)
                {
                    hunted_recently.set_with_expiry(
                        ctx.brain(),
                        true,
                        i64::from(BehaviorUtils::sample(TIME_BETWEEN_HUNTS)),
                    );
                }
                true
            },
        )
    }
}

/// Vanilla `StartAdmiringItemIfSeen`: a loved item in sight starts the admiring.
pub(super) struct StartAdmiringItemIfSeen;

impl StartAdmiringItemIfSeen {
    pub(super) fn create<E: LivingEntity>(admire_duration: i64) -> impl BehaviorControl<E> {
        BehaviorBuilder::create(
            (
                present(&memory::NEAREST_VISIBLE_WANTED_ITEM),
                absent(&memory::ADMIRING_ITEM),
                absent(&memory::ADMIRING_DISABLED),
                absent(&memory::DISABLE_WALK_TO_ADMIRE_ITEM),
            ),
            move |ctx: &BehaviorContext<'_, E>, (nearest_item, admiring, _, _)| {
                let Some(item) = nearest_item.get().item() else {
                    return false;
                };
                if !PiglinAi::is_loved_item(&item.get_item()) {
                    return false;
                }
                admiring.set_with_expiry(ctx.brain(), true, admire_duration);
                true
            },
        )
    }
}

/// Vanilla `StartHuntingHoglin`: hunts a hoglin unless a nearby piglin recently did.
pub(super) struct StartHuntingHoglin;

impl StartHuntingHoglin {
    pub(super) fn create() -> impl BehaviorControl<PiglinEntity> {
        BehaviorBuilder::create(
            (
                present(&memory::NEAREST_VISIBLE_HUNTABLE_HOGLIN),
                absent(&memory::ANGRY_AT),
                absent(&memory::HUNTED_RECENTLY),
                registered(&memory::NEAREST_VISIBLE_ADULT_PIGLINS),
            ),
            |ctx: &BehaviorContext<'_, PiglinEntity>, (huntable, _, _, nearest_piglins)| {
                let body = ctx.body;
                let others_hunted_recently = nearest_piglins.try_get().is_some_and(|piglins| {
                    piglins.iter().any(|piglin| {
                        piglin.living().is_some_and(|living| {
                            living
                                .living_base()
                                .brain()
                                .has_memory_value(&memory::HUNTED_RECENTLY)
                        })
                    })
                });
                if body.is_baby() || others_hunted_recently {
                    return false;
                }
                let target = huntable.get().entity();
                PiglinAi::set_anger_target(ctx.world, body, target);
                PiglinAi::dont_kill_any_more_hoglins_for_a_while(body);
                PiglinAi::broadcast_anger_target(ctx.world, body, target);
                if let Some(piglins) = nearest_piglins.try_get() {
                    for piglin in piglins.iter() {
                        if let Some(other) = piglin.entity().as_abstract_piglin() {
                            PiglinAi::dont_kill_any_more_hoglins_for_a_while(other);
                        }
                    }
                }
                true
            },
        )
    }
}

/// Vanilla `StopAdmiringIfItemTooFarAway`.
pub(super) struct StopAdmiringIfItemTooFarAway;

impl StopAdmiringIfItemTooFarAway {
    pub(super) fn create<E: LivingEntity>(max_distance_to_item: i32) -> impl BehaviorControl<E> {
        BehaviorBuilder::create(
            (
                present(&memory::ADMIRING_ITEM),
                registered(&memory::NEAREST_VISIBLE_WANTED_ITEM),
            ),
            move |ctx: &BehaviorContext<'_, E>, (admiring, nearest)| {
                let body = ctx.body;
                if !body
                    .living_base()
                    .equipment()
                    .lock()
                    .get_ref(EquipmentSlot::OffHand)
                    .is_empty()
                {
                    return false;
                }
                let distance = f64::from(max_distance_to_item);
                if nearest.try_get().is_some_and(|item| {
                    item.entity().position().distance_squared(body.position()) < distance * distance
                }) {
                    return false;
                }
                admiring.erase(ctx.brain());
                true
            },
        )
    }
}

/// Vanilla `StopAdmiringIfTiredOfTryingToReachItem`.
pub(super) struct StopAdmiringIfTiredOfTryingToReachItem;

impl StopAdmiringIfTiredOfTryingToReachItem {
    pub(super) fn create<E: LivingEntity>(
        max_time_to_reach_item: i32,
        disable_time: i64,
    ) -> impl BehaviorControl<E> {
        BehaviorBuilder::create(
            (
                present(&memory::ADMIRING_ITEM),
                present(&memory::NEAREST_VISIBLE_WANTED_ITEM),
                registered(&memory::TIME_TRYING_TO_REACH_ADMIRE_ITEM),
                registered(&memory::DISABLE_WALK_TO_ADMIRE_ITEM),
            ),
            move |ctx: &BehaviorContext<'_, E>, (admiring, _, time, disable_walk)| {
                if !ctx
                    .body
                    .living_base()
                    .equipment()
                    .lock()
                    .get_ref(EquipmentSlot::OffHand)
                    .is_empty()
                {
                    return false;
                }
                let brain = ctx.brain();
                match time.try_get().copied() {
                    None => time.set(brain, 0),
                    Some(time_trying) if time_trying > max_time_to_reach_item => {
                        admiring.erase(brain);
                        time.erase(brain);
                        disable_walk.set_with_expiry(brain, true, disable_time);
                    }
                    Some(time_trying) => time.set(brain, time_trying + 1),
                }
                true
            },
        )
    }
}

/// Vanilla `StopHoldingItemIfNoLongerAdmiring`: done admiring, it deals with the item.
pub(super) struct StopHoldingItemIfNoLongerAdmiring;

impl StopHoldingItemIfNoLongerAdmiring {
    pub(super) fn create() -> impl BehaviorControl<PiglinEntity> {
        BehaviorBuilder::create(
            (absent(&memory::ADMIRING_ITEM),),
            |ctx: &BehaviorContext<'_, PiglinEntity>, (_,)| {
                let off_hand = ctx.body.equipment_in_slot(EquipmentSlot::OffHand);
                if off_hand.is_empty() || off_hand.get(BLOCKS_ATTACKS).is_some() {
                    return false;
                }
                PiglinAi::stop_holding_off_hand_item(ctx.world, ctx.body, true);
                true
            },
        )
    }
}
