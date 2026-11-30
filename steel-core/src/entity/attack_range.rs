//! Reach and hit scans shared by piercing (spear jab) and kinetic (spear charge)
//! weapons: vanilla `AttackRange`, `ProjectileUtil.getHitEntitiesAlong` and
//! `PiercingWeapon.canHitEntity`.

use glam::DVec3;
use steel_registry::data_components::components::AttackRange;
use steel_registry::item_stack::ItemStack;
use steel_registry::vanilla_attributes;
use steel_registry::vanilla_entities;
use steel_registry::vanilla_entity_type_tags::EntityTypeTag;
use steel_registry::{REGISTRY, TaggedRegistryExt as _};
use steel_utils::WorldAabb;
use steel_utils::types::GameType;

use crate::entity::projectile::{
    EntityHitResult, ManyEntityHitScan, get_many_entity_hit_result_with,
};
use crate::entity::{Entity, LivingEntity};
use crate::inventory::equipment::EquipmentSlot;
use crate::world::{ClipBlockShape, ClipFluid, World};

/// Vanilla `AttackRange.effectiveMinRange`: players use their game mode's reach, mobs
/// scale the survival reach by `mob_factor`.
#[must_use]
pub(crate) fn effective_min_range(range: &AttackRange, attacker: &dyn Entity) -> f32 {
    match attacker.as_player() {
        Some(player) if player.game_mode() == GameType::Creative => range.min_creative_reach,
        Some(_) => range.min_reach,
        None => range.min_reach * range.mob_factor,
    }
}

/// Vanilla `AttackRange.effectiveMaxRange`.
#[must_use]
pub(crate) fn effective_max_range(range: &AttackRange, attacker: &dyn Entity) -> f32 {
    match attacker.as_player() {
        Some(player) if player.game_mode() == GameType::Creative => range.max_creative_reach,
        Some(_) => range.max_reach,
        None => range.max_reach * range.mob_factor,
    }
}

/// Vanilla `LivingEntity.getAttackRangeWith`: the item's `attack_range`, else
/// `AttackRange.defaultFor` (no margin, the entity-interaction range as reach).
///
/// Vanilla throws when the attacker has no `entity_interaction_range` attribute (only
/// players have one); Steel falls back to the attribute's default value instead.
#[must_use]
pub(crate) fn attack_range_with(user: &dyn LivingEntity, weapon: &ItemStack) -> AttackRange {
    if let Some(range) = weapon.get_attack_range() {
        return range.clone();
    }
    let interaction_range =
        user.attributes()
            .lock()
            .get_value(vanilla_attributes::ENTITY_INTERACTION_RANGE)
            .unwrap_or(vanilla_attributes::ENTITY_INTERACTION_RANGE.default_value) as f32;
    AttackRange {
        min_reach: 0.0,
        max_reach: interaction_range,
        min_creative_reach: 0.0,
        max_creative_reach: interaction_range,
        hitbox_margin: 0.0,
        mob_factor: 1.0,
    }
}

/// Vanilla `ProjectileUtil.getHitEntitiesAlong`: every entity matching `matching`
/// along the attacker's head look between its effective reaches, extended by its
/// forward movement. Empty when a block cuts the line before the minimum reach.
pub(crate) fn get_hit_entities_along(
    world: &World,
    attacker: &dyn LivingEntity,
    range: &AttackRange,
    clip: ClipBlockShape,
    matching: impl Fn(&dyn Entity) -> bool,
) -> Vec<EntityHitResult> {
    let look = attacker.calculate_view_vector(attacker.rotation().1, attacker.y_head_rot());
    let position = attacker.position();
    let eye_position = DVec3::new(position.x, attacker.get_eye_y(), position.z);
    let from = eye_position + look * f64::from(effective_min_range(range, attacker));
    let movement_component = attacker.known_movement().dot(look);
    let mut to = eye_position
        + look * (f64::from(effective_max_range(range, attacker)) + movement_component.max(0.0));

    let block_hit = world.clip_including_border(eye_position, to, clip, ClipFluid::None);
    if !block_hit.is_miss() {
        to = block_hit.location;
        if eye_position.distance_squared(to) < eye_position.distance_squared(from) {
            return Vec::new();
        }
    }

    let margin = f64::from(range.hitbox_margin);
    let search_box = WorldAabb::of_size(from, margin, margin, margin)
        .expand_towards(to - from)
        .inflate(1.0);
    let attacker_id = attacker.id();
    get_many_entity_hit_result_with(
        world,
        ManyEntityHitScan {
            from,
            to,
            search_box,
            margin,
            clip,
            include_from_entity: true,
            project_surface_hit_location: true,
        },
        |entity| entity.id() != attacker_id && matching(entity),
    )
}

/// Vanilla `PiercingWeapon.canHitEntity`: whether a spear wielded by `jabber` may hit
/// `target`, by jab or charge.
#[must_use]
pub(crate) fn piercing_can_hit_entity(jabber: &dyn Entity, target: &dyn Entity) -> bool {
    if is_invulnerable_to_piercing_weapon(target) || !target.is_alive() {
        return false;
    }
    if target.entity_type() == &vanilla_entities::INTERACTION {
        return true;
    }
    if !target.can_be_hit_by_projectile() {
        return false;
    }
    if let (Some(target_player), Some(jabbing_player)) = (target.as_player(), jabber.as_player())
        && !jabbing_player.can_harm_player(target_player)
    {
        return false;
    }
    !jabber.is_passenger_of_same_vehicle(target)
}

/// Vanilla `Entity.isInvulnerableToPiercingWeapon`: `isInvulnerable`, which counts the
/// permanent flag and any remaining hurt invulnerability.
// TODO(sulfur cube): vanilla sulfur cubes are only invulnerable while not primed.
fn is_invulnerable_to_piercing_weapon(target: &dyn Entity) -> bool {
    target.is_invulnerable()
        || target
            .as_living_entity()
            .is_some_and(|living| living.invulnerable_time() > 0)
}

/// Vanilla passes `0.4F` as the fixed push of every knocking-back stab, before the
/// weapon's own knockback.
pub(crate) const STAB_KNOCKBACK: f64 = 0.4_f32 as f64;

/// One vanilla `LivingEntity.stabAttack` hit: which weapon, how hard, and its effects.
#[derive(Clone, Copy, Debug)]
pub struct StabAttack {
    /// The slot holding the weapon.
    pub slot: EquipmentSlot,
    /// Damage before enchantments (and, for players, attack strength).
    pub base_damage: f32,
    /// Whether the hit tries to hurt the target.
    pub deals_damage: bool,
    /// Whether the hit knocks the target back.
    pub deals_knockback: bool,
    /// Whether the hit knocks the target off its vehicle.
    pub dismounts: bool,
}

/// Whether a stab may knock `target` off its vehicle (vanilla excludes the
/// `cannot_be_dismounted_by_item_usage` tag).
#[must_use]
pub(crate) fn can_be_dismounted_by_item_usage(target: &dyn Entity) -> bool {
    !REGISTRY.entity_types.is_in_tag(
        target.entity_type(),
        &EntityTypeTag::CANNOT_BE_DISMOUNTED_BY_ITEM_USAGE,
    )
}
