use steel_registry::data_components::vanilla_components::ItemEnchantments;
use steel_registry::{
    REGISTRY, RegistryExt, TaggedRegistryExt, equipment::EquipmentSlot, item_stack::ItemStack,
};
use steel_utils::Identifier;

use super::{DamageSourceInfo, EntityRef};
use crate::entity::Entity;

pub(super) fn damage_has_tag(source: DamageSourceInfo<'_>, tag: &Identifier) -> bool {
    if let Some(kind) = source
        .damage_type
        .and_then(|key| REGISTRY.damage_types.by_key(key))
    {
        return REGISTRY.damage_types.is_in_tag(kind, tag);
    }
    source.tags.contains(tag)
}

/// Vanilla `EnchantmentPredicate.containedIn` for a predicate naming enchantments:
/// one of them is on the item at a level within the inclusive bounds.
pub(super) fn enchantments_contain(
    enchantments: &ItemEnchantments,
    key: &Identifier,
    tag: bool,
    min: i32,
    max: i32,
) -> bool {
    let matches_level = |level: u32| level > 0 && (min..=max).contains(&(level as i32));
    if !tag {
        return matches_level(enchantments.get_level(key));
    }
    enchantments.iter().any(|(key_id, level)| {
        matches_level(*level)
            && REGISTRY
                .enchantments
                .by_key(key_id)
                .is_some_and(|enchantment| REGISTRY.enchantments.is_in_tag(enchantment, key))
    })
}

pub(super) fn equipment_matches(
    entity: EntityRef<'_>,
    slot: EquipmentSlot,
    predicate: impl Fn(&ItemStack) -> bool,
) -> bool {
    if let Some(equipment) = entity.equipment {
        return predicate(equipment.get(slot));
    }
    let Some(living) = entity.entity.and_then(Entity::as_living_entity) else {
        return false;
    };
    let mut matches = false;
    living.with_equipment_slot(slot, &mut |item| matches = predicate(item));
    matches
}

/// Vanilla `CubeMobPredicate`: a cube mob whose size is within the inclusive bounds;
/// every other entity fails, whatever the bounds.
/// Vanilla `RaiderPredicate.matches`: a raider whose raid and captaincy match.
pub(super) fn raider_matches(entity: EntityRef<'_>, has_raid: bool, is_captain: bool) -> bool {
    entity
        .entity
        .and_then(Entity::as_raider)
        .is_some_and(|raider| raider.has_raid() == has_raid && raider.is_captain() == is_captain)
}

pub(super) fn cube_mob_size_matches(
    entity: EntityRef<'_>,
    min: Option<i32>,
    max: Option<i32>,
) -> bool {
    entity
        .entity
        .and_then(Entity::as_cube_mob)
        .is_some_and(|cube_mob| {
            let size = cube_mob.size();
            min.is_none_or(|min| size >= min) && max.is_none_or(|max| size <= max)
        })
}

#[cfg(test)]
mod raider_tests {
    use std::sync::Arc;

    use glam::DVec3;
    use steel_registry::{init_vanilla_registry, vanilla_entities};
    use steel_utils::ChunkPos;

    use super::raider_matches;
    use crate::behavior::init_behaviors;
    use crate::entity::entities::PillagerEntity;
    use crate::entity::raid::ominous_banner;
    use crate::entity::{
        LivingEntity as _, Raider as _, entity_loot_ref, init_entities, next_entity_id,
    };
    use crate::inventory::equipment::EquipmentSlot;
    use crate::test_support::{fresh_test_world, insert_ready_full_chunk};

    #[test]
    fn only_a_bannered_patrol_leader_is_a_captain() {
        init_vanilla_registry();
        init_behaviors();
        init_entities();
        let fixture = fresh_test_world("loot_raider_captain");
        let world = &fixture.world;
        insert_ready_full_chunk(world, ChunkPos::new(0, 0));
        let pillager = Arc::new(PillagerEntity::new(
            &vanilla_entities::PILLAGER,
            next_entity_id(),
            DVec3::new(8.5, 64.0, 8.5),
            Arc::downgrade(world),
        ));
        world
            .try_add_entity(Arc::<PillagerEntity>::clone(&pillager))
            .expect("the pillager attaches");
        assert!(raider_matches(
            entity_loot_ref(pillager.as_ref(), None),
            false,
            false
        ));

        pillager.set_patrol_leader(true);
        assert!(
            !raider_matches(entity_loot_ref(pillager.as_ref(), None), false, true),
            "a leader needs the banner"
        );
        pillager
            .living_base()
            .equipment()
            .lock()
            .set(EquipmentSlot::Head, ominous_banner());
        assert!(raider_matches(
            entity_loot_ref(pillager.as_ref(), None),
            false,
            true
        ));
    }
}
