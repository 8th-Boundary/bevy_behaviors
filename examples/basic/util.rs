use bevy::math::EulerRot;
use bevy::prelude::*;

pub(crate) fn fmt_vec3(value: Vec3) -> String {
    format!("({:>5.2}, {:>5.2}, {:>5.2})", value.x, value.y, value.z)
}

pub(crate) fn fmt_color(color: Color) -> String {
    let srgba = color.to_srgba();
    format!(
        "rgba({:>4.2}, {:>4.2}, {:>4.2}, {:>4.2})",
        srgba.red, srgba.green, srgba.blue, srgba.alpha
    )
}

pub(crate) fn fmt_yaw_deg(rotation: Quat) -> String {
    let (_, yaw, _) = rotation.to_euler(EulerRot::YXZ);
    let degrees = yaw.to_degrees().rem_euclid(360.0);
    format!("{:>6.1} deg", degrees)
}
