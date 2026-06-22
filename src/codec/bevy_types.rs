use bevy_color::Color;
use bevy_ecs::entity::Entity;
use bevy_math::{Quat, Vec2, Vec3, Vec4};

use crate::error::BehaviorError;

use super::{read_array, require_len, BehaviorFieldCodec};

impl BehaviorFieldCodec for Entity {
    const ALIGN: usize = core::mem::size_of::<u64>();

    #[inline]
    fn encode_len(&self) -> usize {
        8
    }

    #[inline]
    fn encode(&self, out: &mut [u8]) -> Result<(), BehaviorError> {
        require_len(out.len(), 8, "encoding an entity")?;
        out[..8].copy_from_slice(&self.to_bits().to_le_bytes());
        Ok(())
    }

    #[inline]
    fn decode(bytes: &[u8], cursor: &mut usize) -> Result<Self, BehaviorError> {
        Ok(Entity::from_bits(u64::from_le_bytes(read_array(
            bytes,
            cursor,
            "decoding an entity",
        )?)))
    }
}

impl BehaviorFieldCodec for Vec2 {
    const ALIGN: usize = 4;

    #[inline]
    fn encode_len(&self) -> usize {
        8
    }

    #[inline]
    fn encode(&self, out: &mut [u8]) -> Result<(), BehaviorError> {
        require_len(out.len(), 8, "encoding Vec2")?;
        let array = self.to_array();
        out[..4].copy_from_slice(&array[0].to_le_bytes());
        out[4..8].copy_from_slice(&array[1].to_le_bytes());
        Ok(())
    }

    #[inline]
    fn decode(bytes: &[u8], cursor: &mut usize) -> Result<Self, BehaviorError> {
        let raw = read_array::<8>(bytes, cursor, "decoding Vec2")?;
        Ok(Vec2::from_array([
            f32::from_le_bytes(raw[0..4].try_into().expect("slice length is fixed")),
            f32::from_le_bytes(raw[4..8].try_into().expect("slice length is fixed")),
        ]))
    }
}

impl BehaviorFieldCodec for Vec3 {
    const ALIGN: usize = 4;

    #[inline]
    fn encode_len(&self) -> usize {
        12
    }

    #[inline]
    fn encode(&self, out: &mut [u8]) -> Result<(), BehaviorError> {
        require_len(out.len(), 12, "encoding Vec3")?;
        let array = self.to_array();
        out[..4].copy_from_slice(&array[0].to_le_bytes());
        out[4..8].copy_from_slice(&array[1].to_le_bytes());
        out[8..12].copy_from_slice(&array[2].to_le_bytes());
        Ok(())
    }

    #[inline]
    fn decode(bytes: &[u8], cursor: &mut usize) -> Result<Self, BehaviorError> {
        let raw = read_array::<12>(bytes, cursor, "decoding Vec3")?;
        Ok(Vec3::from_array([
            f32::from_le_bytes(raw[0..4].try_into().expect("slice length is fixed")),
            f32::from_le_bytes(raw[4..8].try_into().expect("slice length is fixed")),
            f32::from_le_bytes(raw[8..12].try_into().expect("slice length is fixed")),
        ]))
    }
}

impl BehaviorFieldCodec for Vec4 {
    const ALIGN: usize = 4;

    #[inline]
    fn encode_len(&self) -> usize {
        16
    }

    #[inline]
    fn encode(&self, out: &mut [u8]) -> Result<(), BehaviorError> {
        require_len(out.len(), 16, "encoding Vec4")?;
        let array = self.to_array();
        out[..4].copy_from_slice(&array[0].to_le_bytes());
        out[4..8].copy_from_slice(&array[1].to_le_bytes());
        out[8..12].copy_from_slice(&array[2].to_le_bytes());
        out[12..16].copy_from_slice(&array[3].to_le_bytes());
        Ok(())
    }

    #[inline]
    fn decode(bytes: &[u8], cursor: &mut usize) -> Result<Self, BehaviorError> {
        let raw = read_array::<16>(bytes, cursor, "decoding Vec4")?;
        Ok(Vec4::from_array([
            f32::from_le_bytes(raw[0..4].try_into().expect("slice length is fixed")),
            f32::from_le_bytes(raw[4..8].try_into().expect("slice length is fixed")),
            f32::from_le_bytes(raw[8..12].try_into().expect("slice length is fixed")),
            f32::from_le_bytes(raw[12..16].try_into().expect("slice length is fixed")),
        ]))
    }
}

impl BehaviorFieldCodec for Quat {
    const ALIGN: usize = 4;

    #[inline]
    fn encode_len(&self) -> usize {
        16
    }

    #[inline]
    fn encode(&self, out: &mut [u8]) -> Result<(), BehaviorError> {
        require_len(out.len(), 16, "encoding Quat")?;
        let array = self.to_array();
        out[..4].copy_from_slice(&array[0].to_le_bytes());
        out[4..8].copy_from_slice(&array[1].to_le_bytes());
        out[8..12].copy_from_slice(&array[2].to_le_bytes());
        out[12..16].copy_from_slice(&array[3].to_le_bytes());
        Ok(())
    }

    #[inline]
    fn decode(bytes: &[u8], cursor: &mut usize) -> Result<Self, BehaviorError> {
        let raw = read_array::<16>(bytes, cursor, "decoding Quat")?;
        Ok(Quat::from_array([
            f32::from_le_bytes(raw[0..4].try_into().expect("slice length is fixed")),
            f32::from_le_bytes(raw[4..8].try_into().expect("slice length is fixed")),
            f32::from_le_bytes(raw[8..12].try_into().expect("slice length is fixed")),
            f32::from_le_bytes(raw[12..16].try_into().expect("slice length is fixed")),
        ]))
    }
}

impl BehaviorFieldCodec for Color {
    const ALIGN: usize = 4;

    #[inline]
    fn encode_len(&self) -> usize {
        16
    }

    #[inline]
    fn encode(&self, out: &mut [u8]) -> Result<(), BehaviorError> {
        require_len(out.len(), 16, "encoding Color")?;
        let linear = self.to_linear();
        out[..4].copy_from_slice(&linear.red.to_le_bytes());
        out[4..8].copy_from_slice(&linear.green.to_le_bytes());
        out[8..12].copy_from_slice(&linear.blue.to_le_bytes());
        out[12..16].copy_from_slice(&linear.alpha.to_le_bytes());
        Ok(())
    }

    #[inline]
    fn decode(bytes: &[u8], cursor: &mut usize) -> Result<Self, BehaviorError> {
        let raw = read_array::<16>(bytes, cursor, "decoding Color")?;
        Ok(Color::linear_rgba(
            f32::from_le_bytes(raw[0..4].try_into().expect("slice length is fixed")),
            f32::from_le_bytes(raw[4..8].try_into().expect("slice length is fixed")),
            f32::from_le_bytes(raw[8..12].try_into().expect("slice length is fixed")),
            f32::from_le_bytes(raw[12..16].try_into().expect("slice length is fixed")),
        ))
    }
}
