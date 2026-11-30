//! Vanilla `CrossbowItem` (with the `ProjectileWeaponItem` draw and shoot it uses): held
//! in use to load, then fired in one go. Pillagers charge and fire it through
//! `RangedCrossbowAttackGoal`.
//!
//! TODO(crossbow): port the player's `use` path (fire when charged, else start loading),
//! the player's ammo removal in `useAmmo`, the `shot_crossbow` trigger and the used stat.

use std::f32::consts::FRAC_PI_2;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use glam::{DVec3, Vec3};
use steel_macros::item_behavior;
use steel_protocol::packets::game::SoundSource;
use steel_registry::data_components::ChargedProjectiles;
use steel_registry::data_components::vanilla_components::{
    CHARGED_PROJECTILES, INTANGIBLE_PROJECTILE,
};
use steel_registry::item_stack::ItemStack;
use steel_registry::item_stack_template::ItemStackTemplate;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::{sound_events, vanilla_entities, vanilla_items};
use steel_utils::types::InteractionHand;

use crate::behavior::ITEM_BEHAVIORS;
use crate::behavior::items::ArrowItem;
use crate::behavior::{ItemBehavior, ItemUseAnimation};
use crate::enchantment_helper;
use crate::entity::entities::FireworkRocketEntity;
use crate::entity::{
    LivingEntity, LivingEntityRef, Projectile as _, SharedEntity, apply_on_projectile_spawned,
    next_entity_id,
};
use crate::inventory::equipment::EquipmentSlot;
use crate::world::World;

/// Vanilla `CrossbowItem.getUseDuration`.
const USE_DURATION: i32 = 72_000;
/// Vanilla `getChargeDuration`: a second and a quarter before quick charge.
const BASE_CHARGE_SECONDS: f32 = 1.25;
const TICKS_PER_SECOND: f32 = 20.0;
/// Vanilla `START_SOUND_PERCENT` and `MID_SOUND_PERCENT`.
const START_SOUND_PERCENT: f32 = 0.2;
const MID_SOUND_PERCENT: f32 = 0.5;
const LOADING_SOUND_VOLUME: f32 = 0.5;
/// Vanilla `ARROW_POWER` and `FIREWORK_POWER` for a player's shot.
const ARROW_POWER: f32 = 3.15;
const FIREWORK_POWER: f32 = 1.6;
/// Vanilla `shootProjectile`: mobs aim a third of the way up their target, with an arc.
const AIM_HEIGHT: f64 = 0.333_333_333_333_333_3;
const AIM_ARC: f64 = 0.2_f32 as f64;
/// Vanilla `createProjectile`: rockets leave from just below the eyes.
const ROCKET_EYE_OFFSET: f64 = 0.15_f32 as f64;
/// Vanilla `getRandomShotPitch` ranges for the extra multishot arrows.
const HIGH_PITCH_RANGE: f32 = 0.63;
const LOW_PITCH_RANGE: f32 = 0.43;
const SHOT_PITCH_SPREAD: f32 = 0.5;
const SHOT_PITCH_BASE: f32 = 1.8;
/// Vanilla `onUseTick`'s load end pitch: `1 / (rand * 0.5 + 1) + 0.2`.
const LOAD_END_PITCH_SPREAD: f32 = 0.5;
const LOAD_END_PITCH_OFFSET: f32 = 0.2;
/// Vanilla `getDurabilityUse`: rockets wear the crossbow three times as fast.
const ROCKET_DURABILITY_USE: i32 = 3;
/// Vanilla `rightVectorPreRot.lengthSquared() <= 1.0E-7`.
const PARALLEL_EPSILON: f32 = 1.0e-7;

/// Vanilla's `startSoundPlayed` and `midLoadSoundPlayed`, fields of the one shared item.
static START_SOUND_PLAYED: AtomicBool = AtomicBool::new(false);
static MID_LOAD_SOUND_PLAYED: AtomicBool = AtomicBool::new(false);

/// Behavior for the crossbow item.
#[item_behavior]
pub struct CrossbowItem;

/// Vanilla `CrossbowItem.DEFAULT_SOUNDS`.
struct ChargingSounds {
    start: Option<SoundEventRef>,
    mid: Option<SoundEventRef>,
    end: Option<SoundEventRef>,
}

fn charging_sounds(crossbow: &ItemStack) -> ChargingSounds {
    enchantment_helper::crossbow_charging_sounds(crossbow).map_or(
        ChargingSounds {
            start: Some(&sound_events::ITEM_CROSSBOW_LOADING_START),
            mid: Some(&sound_events::ITEM_CROSSBOW_LOADING_MIDDLE),
            end: Some(&sound_events::ITEM_CROSSBOW_LOADING_END),
        },
        |sounds| ChargingSounds {
            start: sounds.start,
            mid: sounds.mid,
            end: sounds.end,
        },
    )
}

/// JOML `Vector3f.rotateAxis`: rotates `v` by `angle` radians about `axis`, which vanilla
/// does not normalize.
fn rotate_axis(v: Vec3, angle: f32, axis: Vec3) -> Vec3 {
    let half = angle * 0.5;
    let sin = half.sin();
    let (qx, qy, qz) = (axis.x * sin, axis.y * sin, axis.z * sin);
    let qw = half.cos();
    let (w2, x2, y2, z2) = (qw * qw, qx * qx, qy * qy, qz * qz);
    let (zw, xy, xz, yw, yz, xw) = (qz * qw, qx * qy, qx * qz, qy * qw, qy * qz, qx * qw);
    Vec3::new(
        (w2 + x2 - z2 - y2) * v.x + (-zw + xy - zw + xy) * v.y + (yw + xz + xz + yw) * v.z,
        (xy + zw + zw + xy) * v.x + (y2 - z2 + w2 - x2) * v.y + (yz + yz - xw - xw) * v.z,
        (xz - yw + xz - yw) * v.x + (yz + yz + xw + xw) * v.y + (z2 - y2 - x2 + w2) * v.z,
    )
}

/// Vanilla `Entity.getUpVector(1.0F)` for a living entity.
fn up_vector(shooter: &dyn LivingEntity) -> DVec3 {
    shooter.calculate_view_vector(shooter.rotation().1 - 90.0, shooter.y_head_rot())
}

fn hand_slot(hand: InteractionHand) -> EquipmentSlot {
    EquipmentSlot::from(hand)
}

impl CrossbowItem {
    /// Vanilla `MOB_ARROW_POWER`.
    pub const MOB_ARROW_POWER: f32 = 1.6;

    /// Vanilla `isCharged`.
    #[must_use]
    pub fn is_charged(stack: &ItemStack) -> bool {
        stack
            .get(CHARGED_PROJECTILES)
            .is_some_and(|projectiles| !projectiles.items().is_empty())
    }

    /// Vanilla `getChargeDuration`: a second and a quarter, less with quick charge.
    #[must_use]
    pub fn charge_duration(crossbow: &ItemStack, user: &dyn LivingEntity) -> i32 {
        let seconds = enchantment_helper::modify_crossbow_charging_time(
            crossbow,
            user.entity_type(),
            BASE_CHARGE_SECONDS,
        );
        (seconds * TICKS_PER_SECOND).floor() as i32
    }

    /// Vanilla `getPowerForTime`.
    fn power_for_time(time_held: i32, crossbow: &ItemStack, holder: &dyn LivingEntity) -> f32 {
        (time_held as f32 / Self::charge_duration(crossbow, holder) as f32).min(1.0)
    }

    /// Vanilla `getShootingPower`: what a player's shot uses.
    #[must_use]
    pub fn shooting_power(projectiles: &ChargedProjectiles) -> f32 {
        if projectiles
            .items()
            .iter()
            .any(|item| item.item() == &*vanilla_items::FIREWORK_ROCKET)
        {
            FIREWORK_POWER
        } else {
            ARROW_POWER
        }
    }

    /// Vanilla `ProjectileWeaponItem.useAmmo`.
    fn use_ammo(
        weapon: &ItemStack,
        projectile: &mut ItemStack,
        holder: &dyn LivingEntity,
        force_infinite: bool,
    ) -> ItemStack {
        let ammo_to_use = if force_infinite || holder.has_infinite_materials() {
            0
        } else {
            enchantment_helper::process_ammo_use(weapon, holder.entity_type(), 1)
        };
        if ammo_to_use > projectile.count() {
            return ItemStack::empty();
        }
        if ammo_to_use == 0 {
            let mut copy = projectile.copy_with_count(1);
            copy.set(INTANGIBLE_PROJECTILE, ());
            return copy;
        }
        projectile.split(ammo_to_use)
    }

    /// Vanilla `ProjectileWeaponItem.draw`: the projectiles one load takes, multishot
    /// copies free.
    fn draw(
        weapon: &ItemStack,
        projectile: &ItemStack,
        shooter: &dyn LivingEntity,
    ) -> Vec<ItemStack> {
        if projectile.is_empty() {
            return Vec::new();
        }
        let count = enchantment_helper::process_projectile_count(weapon, shooter.entity_type(), 1);
        let mut first = projectile.clone();
        let mut copy = projectile.clone();
        (0..count)
            .map(|i| {
                if i == 0 {
                    Self::use_ammo(weapon, &mut first, shooter, false)
                } else {
                    Self::use_ammo(weapon, &mut copy, shooter, true)
                }
            })
            .filter(|drawn| !drawn.is_empty())
            .collect()
    }

    /// Vanilla `tryLoadProjectiles`: loads the shooter's ammo into `crossbow`.
    fn try_load_projectiles(shooter: &dyn LivingEntity, crossbow: &mut ItemStack) -> bool {
        let projectile = shooter.get_projectile(crossbow);
        let drawn = Self::draw(crossbow, &projectile, shooter);
        if drawn.is_empty() {
            return false;
        }
        let templates = drawn
            .iter()
            .filter_map(|stack| ItemStackTemplate::from_stack(stack).ok())
            .collect();
        match ChargedProjectiles::new(templates) {
            Ok(charged) => {
                crossbow.set(CHARGED_PROJECTILES, charged);
                true
            }
            Err(_) => false,
        }
    }

    /// Vanilla `getShotPitch`.
    fn shot_pitch(index: usize) -> f32 {
        if index == 0 {
            return 1.0;
        }
        let range = if index & 1 == 1 {
            HIGH_PITCH_RANGE
        } else {
            LOW_PITCH_RANGE
        };
        1.0 / (rand::random::<f32>() * SHOT_PITCH_SPREAD + SHOT_PITCH_BASE) + range
    }

    /// Vanilla `getProjectileShotVector`: the aim at the target, turned `angle` degrees
    /// about the aim's up.
    fn projectile_shot_vector(shooter: &dyn LivingEntity, aim: DVec3, angle: f32) -> Vec3 {
        let view = aim.as_vec3().normalize_or_zero();
        let mut right = view.cross(Vec3::Y);
        if right.length_squared() <= PARALLEL_EPSILON {
            right = view.cross(up_vector(shooter).as_vec3());
        }
        let up = rotate_axis(view, FRAC_PI_2, right);
        rotate_axis(view, angle.to_radians(), up)
    }

    /// Vanilla `createProjectile`: a rocket, or the ammo's arrow that hits with the
    /// crossbow sound.
    fn create_projectile(
        world: &Arc<World>,
        shooter: &SharedEntity,
        weapon: &ItemStack,
        projectile: &ItemStack,
        is_crit: bool,
    ) -> SharedEntity {
        if projectile.is(&vanilla_items::FIREWORK_ROCKET) {
            let position = shooter.position();
            let rocket = FireworkRocketEntity::launched(
                &vanilla_entities::FIREWORK_ROCKET,
                next_entity_id(),
                DVec3::new(
                    position.x,
                    shooter.get_eye_y() - ROCKET_EYE_OFFSET,
                    position.z,
                ),
                Arc::downgrade(world),
                projectile.clone(),
            );
            rocket.set_owner_entity(Some(shooter));
            rocket.set_shot_at_angle(true);
            return Arc::new(rocket);
        }
        let behavior = ITEM_BEHAVIORS.get_behavior(projectile.item());
        let arrow_item = behavior.as_arrow_item().unwrap_or(&ArrowItem);
        let arrow = arrow_item.create_arrow(world, projectile, shooter, Some(weapon));
        if let Some(arrow) = arrow.as_abstract_arrow() {
            if is_crit {
                arrow.set_crit_arrow(true);
            }
            arrow.set_sound_event(&sound_events::ITEM_CROSSBOW_HIT);
        }
        arrow
    }

    /// Vanilla `shootProjectile`: aims the projectile and plays the shot.
    #[expect(
        clippy::too_many_arguments,
        reason = "mirrors vanilla's shootProjectile parameters"
    )]
    fn shoot_projectile(
        world: &World,
        shooter: &dyn LivingEntity,
        projectile: &SharedEntity,
        index: usize,
        power: f32,
        uncertainty: f32,
        angle: f32,
        target: Option<&SharedEntity>,
    ) {
        let shot = if let Some(target) = target {
            let shooter_pos = shooter.position();
            let target_pos = target.position();
            let xd = target_pos.x - shooter_pos.x;
            let zd = target_pos.z - shooter_pos.z;
            let distance = (xd * xd + zd * zd).sqrt();
            let target_y = target_pos.y + f64::from(target.base().dimensions().height) * AIM_HEIGHT;
            let yd = target_y - projectile.position().y + distance * AIM_ARC;
            Self::projectile_shot_vector(shooter, DVec3::new(xd, yd, zd), angle)
        } else {
            let up = up_vector(shooter).as_vec3();
            let view = shooter
                .calculate_view_vector(shooter.rotation().1, shooter.y_head_rot())
                .as_vec3();
            rotate_axis(view, angle.to_radians(), up)
        };
        if let Some(projectile) = projectile.as_projectile() {
            projectile.shoot(shot.as_dvec3(), power, uncertainty);
        }
        world.play_sound_at(
            &sound_events::ITEM_CROSSBOW_SHOOT,
            shooter.sound_source(),
            shooter.position(),
            1.0,
            Self::shot_pitch(index),
            None,
        );
    }

    /// Vanilla `ProjectileWeaponItem.shoot`: fires each loaded projectile, fanned out by
    /// multishot, wearing the weapon in `hand` down as it goes.
    #[expect(
        clippy::too_many_arguments,
        reason = "mirrors vanilla's ProjectileWeaponItem.shoot parameters"
    )]
    fn shoot(
        world: &Arc<World>,
        shooter: &SharedEntity,
        living: &dyn LivingEntity,
        hand: InteractionHand,
        weapon: &ItemStack,
        projectiles: &[ItemStack],
        power: f32,
        uncertainty: f32,
        is_crit: bool,
        target: Option<&SharedEntity>,
    ) {
        let max_angle =
            enchantment_helper::process_projectile_spread(weapon, living.entity_type(), 0.0);
        let angle_step = if projectiles.len() == 1 {
            0.0
        } else {
            2.0 * max_angle / (projectiles.len() - 1) as f32
        };
        let angle_offset = ((projectiles.len() - 1) % 2) as f32 * angle_step / 2.0;
        let mut direction = 1.0;
        let slot = hand_slot(hand);
        for (index, projectile) in projectiles.iter().enumerate() {
            if projectile.is_empty() {
                continue;
            }
            let angle = angle_offset + direction * index.div_ceil(2) as f32 * angle_step;
            direction = -direction;
            let entity = Self::create_projectile(world, shooter, weapon, projectile, is_crit);
            Self::shoot_projectile(
                world,
                living,
                &entity,
                index,
                power,
                uncertainty,
                angle,
                target,
            );
            // Vanilla `Projectile.spawnProjectile`.
            if let Err(error) = world.try_add_entity(Arc::clone(&entity)) {
                log::debug!("failed to add a crossbow projectile: {error}");
            }
            apply_on_projectile_spawned(world, &entity, projectile, Some(shooter));

            let durability_use = if projectile.is(&vanilla_items::FIREWORK_ROCKET) {
                ROCKET_DURABILITY_USE
            } else {
                1
            };
            let infinite = living.has_infinite_materials();
            let mut broke = false;
            let mut emptied = false;
            living.with_equipment_slot_mut(slot, &mut |stack| {
                broke = stack.hurt_and_break(durability_use, infinite);
                emptied = stack.is_empty();
            });
            if broke {
                living.on_equipped_item_broken(&vanilla_items::CROSSBOW, slot);
            }
            if emptied || broke {
                break;
            }
        }
    }

    /// Vanilla `performShooting`: fires what the crossbow in `hand` holds, unloading it.
    pub fn perform_shooting(
        world: &Arc<World>,
        shooter: &SharedEntity,
        hand: InteractionHand,
        power: f32,
        uncertainty: f32,
        target: Option<&SharedEntity>,
    ) {
        let Some(living) = shooter.as_living_entity() else {
            return;
        };
        let slot = hand_slot(hand);
        let mut weapon = ItemStack::empty();
        let mut charged = None;
        living.with_equipment_slot_mut(slot, &mut |stack| {
            charged = stack.get(CHARGED_PROJECTILES).cloned();
            stack.set(CHARGED_PROJECTILES, ChargedProjectiles::empty());
            weapon = stack.clone();
        });
        let Some(charged) = charged.filter(|charged| !charged.items().is_empty()) else {
            return;
        };
        let projectiles: Vec<ItemStack> = charged
            .items()
            .iter()
            .map(ItemStackTemplate::create)
            .collect();
        let is_crit = shooter.as_player().is_some();
        Self::shoot(
            world,
            shooter,
            living,
            hand,
            &weapon,
            &projectiles,
            power,
            uncertainty,
            is_crit,
            target,
        );
        // TODO(advancements): vanilla `CriteriaTriggers.SHOT_CROSSBOW` and the used stat
        // for players.
    }
}

impl ItemBehavior for CrossbowItem {
    fn get_use_animation(&self, _stack: &ItemStack) -> ItemUseAnimation {
        ItemUseAnimation::Crossbow
    }

    fn get_use_duration(&self, _stack: &ItemStack, _user: &dyn LivingEntity) -> i32 {
        USE_DURATION
    }

    fn use_on_release(&self, stack: &ItemStack) -> bool {
        stack.is(&vanilla_items::CROSSBOW)
    }

    /// Vanilla `onUseTick`: the loading sounds, then the load itself once fully drawn.
    fn on_use_tick(
        &self,
        world: &Arc<World>,
        user: LivingEntityRef<'_>,
        stack: &mut ItemStack,
        ticks_remaining: i32,
    ) {
        let living = user.living();
        let sounds = charging_sounds(stack);
        let progress = (self.get_use_duration(stack, living) - ticks_remaining) as f32
            / Self::charge_duration(stack, living) as f32;
        if progress < START_SOUND_PERCENT {
            START_SOUND_PLAYED.store(false, Ordering::Relaxed);
            MID_LOAD_SOUND_PLAYED.store(false, Ordering::Relaxed);
        }
        let position = living.position();
        let play_loading = |sound: Option<SoundEventRef>| {
            if let Some(sound) = sound {
                world.play_sound_at(
                    sound,
                    SoundSource::Players,
                    position,
                    LOADING_SOUND_VOLUME,
                    1.0,
                    None,
                );
            }
        };
        if progress >= START_SOUND_PERCENT && !START_SOUND_PLAYED.swap(true, Ordering::Relaxed) {
            play_loading(sounds.start);
        }
        if progress >= MID_SOUND_PERCENT && !MID_LOAD_SOUND_PLAYED.swap(true, Ordering::Relaxed) {
            play_loading(sounds.mid);
        }
        if progress >= 1.0
            && !Self::is_charged(stack)
            && Self::try_load_projectiles(living, stack)
            && let Some(end) = sounds.end
        {
            world.play_sound_at(
                end,
                living.sound_source(),
                position,
                1.0,
                1.0 / (rand::random::<f32>() * LOAD_END_PITCH_SPREAD + 1.0) + LOAD_END_PITCH_OFFSET,
                None,
            );
        }
    }

    /// Vanilla `releaseUsing`: whether the crossbow ended up fully charged.
    fn release_using(
        &self,
        stack: &mut ItemStack,
        _world: &Arc<World>,
        user: &dyn LivingEntity,
        time_left: i32,
    ) -> bool {
        let time_held = self.get_use_duration(stack, user) - time_left;
        Self::power_for_time(time_held, stack, user) >= 1.0 && Self::is_charged(stack)
    }
}
