//! How a cube's size scales its stats and dimensions.

use std::sync::Weak;

use glam::DVec3;
use steel_registry::attribute::AttributeRef;
use steel_registry::{init_vanilla_registry, vanilla_attributes, vanilla_entities};

use super::super::{MagmaCubeEntity, SlimeEntity};
use crate::entity::cube_mob::{MAX_SIZE, MIN_SIZE};
use crate::entity::{AbstractCubeMob, Entity, LivingEntity, Mob};

/// Vanilla's slime and magma cube type size: 0.52 wide and tall, eyes at 0.325.
const TYPE_WIDTH: f32 = 0.52;
const TYPE_EYE_HEIGHT: f32 = 0.325;
const SCALE: f64 = 2.0;

fn attribute(cube: &dyn LivingEntity, attribute: AttributeRef) -> f64 {
    cube.attributes().lock().required_value(attribute)
}

#[test]
fn size_scales_health_speed_attack_experience_and_dimensions() {
    init_vanilla_registry();
    for size in [1, 2, 4] {
        let slime = SlimeEntity::new(&vanilla_entities::SLIME, 1, DVec3::ZERO, Weak::new());
        slime.set_size(size, true);

        let health = (size * size) as f32;
        assert_eq!(slime.size(), size);
        assert_eq!(slime.get_max_health(), health, "size {size}");
        assert_eq!(slime.get_health(), health, "size {size} heals to full");
        assert_eq!(
            attribute(&slime, vanilla_attributes::MOVEMENT_SPEED),
            f64::from(0.2_f32 + 0.1_f32 * size as f32),
            "size {size}"
        );
        assert_eq!(
            attribute(&slime, vanilla_attributes::ATTACK_DAMAGE),
            f64::from(size)
        );
        assert_eq!(slime.attack_damage(), size as f32);
        assert_eq!(slime.xp_reward(), size);

        let dimensions = slime.base().dimensions();
        assert_eq!(dimensions.width, TYPE_WIDTH * size as f32, "size {size}");
        assert_eq!(dimensions.height, TYPE_WIDTH * size as f32, "size {size}");
        assert_eq!(dimensions.eye_height, TYPE_EYE_HEIGHT * size as f32);
        let bounding_box = slime.bounding_box();
        assert!(
            ((bounding_box.max_y() - bounding_box.min_y()) - f64::from(dimensions.height)).abs()
                < 1.0e-6,
            "the box follows the size"
        );
    }
}

#[test]
fn size_is_clamped_and_resizing_without_update_keeps_health() {
    init_vanilla_registry();
    let slime = SlimeEntity::new(&vanilla_entities::SLIME, 1, DVec3::ZERO, Weak::new());
    slime.set_size(0, true);
    assert_eq!(slime.size(), MIN_SIZE);
    slime.set_size(MAX_SIZE + 1, true);
    assert_eq!(slime.size(), MAX_SIZE);

    slime.set_size(4, true);
    slime.set_health(5.0);
    slime.set_size(2, false);
    assert_eq!(slime.get_max_health(), 4.0);
    assert_eq!(slime.get_health(), 5.0, "only an updating resize heals");
}

#[test]
fn the_scale_attribute_multiplies_the_sized_dimensions() {
    init_vanilla_registry();
    let slime = SlimeEntity::new(&vanilla_entities::SLIME, 1, DVec3::ZERO, Weak::new());
    slime.set_size(2, true);
    slime
        .attributes()
        .lock()
        .set_base_value(vanilla_attributes::SCALE, SCALE);
    slime.refresh_dimensions();
    assert_eq!(
        slime.base().dimensions().width,
        TYPE_WIDTH * 2.0 * SCALE as f32
    );
}

#[test]
fn magma_cubes_also_gain_armor_and_hit_harder() {
    init_vanilla_registry();
    let magma_cube =
        MagmaCubeEntity::new(&vanilla_entities::MAGMA_CUBE, 1, DVec3::ZERO, Weak::new());
    magma_cube.set_size(4, true);
    assert_eq!(magma_cube.get_max_health(), 16.0);
    assert_eq!(attribute(&magma_cube, vanilla_attributes::ARMOR), 12.0);
    assert_eq!(
        attribute(&magma_cube, vanilla_attributes::ATTACK_DAMAGE),
        4.0
    );
    assert_eq!(magma_cube.attack_damage(), 6.0, "two over the attribute");
    assert_eq!(magma_cube.xp_reward(), 4);
    assert_eq!(magma_cube.base().dimensions().width, TYPE_WIDTH * 4.0);
}
