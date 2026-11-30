//! MC `Vec3` operations for `DVec3`.
//!
//! Axis rotations use Steel trig lookup table X and Z rotate in the opposite direction from `glam`'s built-in methods.

use std::f32::consts::PI;

use glam::DVec3;

use crate::{DEG_TO_RAD, trig};

/// length below which mc normalization returns zero
pub const NORMALIZE_EPSILON: f64 = 1.0e-5_f32 as f64;

/// normalizes a vec with minecraft cutoff and componentwise division
#[inline]
#[must_use]
pub fn normalize(vector: DVec3) -> DVec3 {
    let length = vector.length();
    if length < NORMALIZE_EPSILON {
        DVec3::ZERO
    } else {
        vector / length
    }
}

/// Returns the table-backed cosine and sine vanilla's rotations index.
fn cos_sin(radians: f32) -> (f64, f64) {
    let angle = f64::from(radians);
    (f64::from(trig::cos(angle)), f64::from(trig::sin(angle)))
}

/// Rotates the vector around the X axis and positive angles rotate +Y toward -Z
#[inline]
#[must_use]
pub fn x_rot(vector: DVec3, radians: f32) -> DVec3 {
    let (cos, sin) = cos_sin(radians);
    DVec3::new(
        vector.x,
        vector.y * cos + vector.z * sin,
        vector.z * cos - vector.y * sin,
    )
}

/// Rotates the vector around the Y axis and positive angles rotate +X toward -Z
#[inline]
#[must_use]
pub fn y_rot(vector: DVec3, radians: f32) -> DVec3 {
    let (cos, sin) = cos_sin(radians);
    DVec3::new(
        vector.x * cos + vector.z * sin,
        vector.y,
        vector.z * cos - vector.x * sin,
    )
}

/// Rotates the vector around the Z axis and positive angles rotate +X toward -Y
#[inline]
#[must_use]
pub fn z_rot(vector: DVec3, radians: f32) -> DVec3 {
    let (cos, sin) = cos_sin(radians);
    DVec3::new(
        vector.x * cos + vector.y * sin,
        vector.y * cos - vector.x * sin,
        vector.z,
    )
}

/// The unit vector pointing along pitch `rot_x` and yaw `rot_y`, both in degrees
/// (vanilla `Vec3.directionFromRotation`).
#[must_use]
pub fn direction_from_rotation(rot_x: f32, rot_y: f32) -> DVec3 {
    let y_cos = trig::cos(-rot_y * DEG_TO_RAD - PI);
    let y_sin = trig::sin(-rot_y * DEG_TO_RAD - PI);
    let x_cos = -trig::cos(-rot_x * DEG_TO_RAD);
    let x_sin = trig::sin(-rot_x * DEG_TO_RAD);
    DVec3::new(
        f64::from(y_sin * x_cos),
        f64::from(x_sin),
        f64::from(y_cos * x_cos),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::FRAC_PI_2;

    /// The sine table steps by 2π / 65536, bounding the error on a unit vector.
    const TABLE_EPSILON: f64 = 1e-4;

    fn assert_close(actual: DVec3, expected: DVec3) {
        assert!(
            (actual - expected).length() < TABLE_EPSILON,
            "expected {expected:?}, got {actual:?}"
        );
    }

    #[test]
    fn rotating_by_zero_returns_the_input() {
        let vector = DVec3::new(1.0, 2.0, 3.0);

        assert_eq!(x_rot(vector, 0.0).to_array(), vector.to_array());
        assert_eq!(y_rot(vector, 0.0).to_array(), vector.to_array());
        assert_eq!(z_rot(vector, 0.0).to_array(), vector.to_array());
    }

    #[test]
    fn quarter_turns_match_vanilla_axis_mapping() {
        assert_close(x_rot(DVec3::Y, FRAC_PI_2), DVec3::new(0.0, 0.0, -1.0));
        assert_close(y_rot(DVec3::X, FRAC_PI_2), DVec3::new(0.0, 0.0, -1.0));
        assert_close(z_rot(DVec3::X, FRAC_PI_2), DVec3::new(0.0, -1.0, 0.0));
    }

    /// Pins the sign convention that reaching for `DVec3::rotate_x` breaks.
    #[test]
    fn x_rot_opposes_glam_rotate_x_while_y_rot_agrees() {
        let down = DVec3::new(0.0, -1.0, 0.0);
        let radians = 30.0_f32.to_radians();

        assert_close(x_rot(down, radians), DVec3::new(0.0, -0.866_025, 0.5));
        assert_close(
            down.rotate_x(f64::from(radians)),
            DVec3::new(0.0, -0.866_025, -0.5),
        );

        let vector = DVec3::new(1.0, 0.0, 0.5);
        assert_close(y_rot(vector, radians), vector.rotate_y(f64::from(radians)));
    }

    /// Yaw 0 faces south (+Z), yaw 90 west (-X), and negative pitch looks up.
    #[test]
    fn direction_from_rotation_follows_vanilla_facing() {
        assert_close(direction_from_rotation(0.0, 0.0), DVec3::Z);
        assert_close(direction_from_rotation(0.0, 90.0), DVec3::NEG_X);
        assert_close(direction_from_rotation(-90.0, 0.0), DVec3::Y);
    }
}
