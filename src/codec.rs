use bevy_color::Color;
use bevy_ecs::entity::Entity;
use bevy_math::{Quat, Vec2, Vec3, Vec4};

use crate::state::{BehaviorPolicy, BehaviorState, PhaseCompletion, PhaseStatus, PlanState};

#[inline]
pub fn align_up(value: usize, align: usize) -> usize {
    let align = align.max(1);
    let remainder = value % align;
    if remainder == 0 {
        value
    } else {
        value + (align - remainder)
    }
}

#[inline]
pub fn padding_for(value: usize, align: usize) -> usize {
    align_up(value, align) - value
}

#[inline]
pub fn push_aligned_bytes(data: &mut Vec<u8>, bytes: &[u8], align: usize) -> (u32, u32) {
    let offset = align_up(data.len(), align);
    if offset > data.len() {
        data.resize(offset, 0);
    }

    let start = data.len();
    data.extend_from_slice(bytes);
    (
        u32::try_from(start).expect("aligned byte offset exceeds u32::MAX"),
        u32::try_from(bytes.len()).expect("byte length exceeds u32::MAX"),
    )
}

pub trait BehaviorFieldCodec: Sized {
    const ALIGN: usize;

    fn encode_len(&self) -> usize;
    fn encode(&self, out: &mut [u8]);
    fn decode(bytes: &[u8], cursor: &mut usize) -> Self;

    #[inline]
    fn align() -> usize {
        Self::ALIGN
    }
}

macro_rules! impl_int_codec {
    ($($ty:ty),* $(,)?) => {
        $(
            impl BehaviorFieldCodec for $ty {
                const ALIGN: usize = core::mem::size_of::<$ty>();

                #[inline]
                fn encode_len(&self) -> usize {
                    core::mem::size_of::<$ty>()
                }

                #[inline]
                fn encode(&self, out: &mut [u8]) {
                    out[..core::mem::size_of::<$ty>()].copy_from_slice(&self.to_le_bytes());
                }

                #[inline]
                fn decode(bytes: &[u8], cursor: &mut usize) -> Self {
                    let size = core::mem::size_of::<$ty>();
                    let end = *cursor + size;
                    let mut raw = [0u8; core::mem::size_of::<$ty>()];
                    raw.copy_from_slice(&bytes[*cursor..end]);
                    *cursor = end;
                    <$ty>::from_le_bytes(raw)
                }
            }
        )*
    };
}

macro_rules! impl_float_codec {
    ($($ty:ty),* $(,)?) => {
        $(
            impl BehaviorFieldCodec for $ty {
                const ALIGN: usize = core::mem::size_of::<$ty>();

                #[inline]
                fn encode_len(&self) -> usize {
                    core::mem::size_of::<$ty>()
                }

                #[inline]
                fn encode(&self, out: &mut [u8]) {
                    out[..core::mem::size_of::<$ty>()].copy_from_slice(&self.to_le_bytes());
                }

                #[inline]
                fn decode(bytes: &[u8], cursor: &mut usize) -> Self {
                    let size = core::mem::size_of::<$ty>();
                    let end = *cursor + size;
                    let mut raw = [0u8; core::mem::size_of::<$ty>()];
                    raw.copy_from_slice(&bytes[*cursor..end]);
                    *cursor = end;
                    <$ty>::from_le_bytes(raw)
                }
            }
        )*
    };
}

impl BehaviorFieldCodec for bool {
    const ALIGN: usize = 1;

    #[inline]
    fn encode_len(&self) -> usize {
        1
    }

    #[inline]
    fn encode(&self, out: &mut [u8]) {
        out[0] = u8::from(*self);
    }

    #[inline]
    fn decode(bytes: &[u8], cursor: &mut usize) -> Self {
        let value = bytes[*cursor] != 0;
        *cursor += 1;
        value
    }
}

impl_int_codec!(u8, i8, u16, i16, u32, i32, u64, i64, u128, i128);
impl_float_codec!(f32, f64);

impl BehaviorFieldCodec for usize {
    const ALIGN: usize = core::mem::size_of::<usize>();

    #[inline]
    fn encode_len(&self) -> usize {
        core::mem::size_of::<usize>()
    }

    #[inline]
    fn encode(&self, out: &mut [u8]) {
        out[..core::mem::size_of::<usize>()].copy_from_slice(&self.to_le_bytes());
    }

    #[inline]
    fn decode(bytes: &[u8], cursor: &mut usize) -> Self {
        let size = core::mem::size_of::<usize>();
        let end = *cursor + size;
        let mut raw = [0u8; core::mem::size_of::<usize>()];
        raw.copy_from_slice(&bytes[*cursor..end]);
        *cursor = end;
        usize::from_le_bytes(raw)
    }
}

impl BehaviorFieldCodec for isize {
    const ALIGN: usize = core::mem::size_of::<isize>();

    #[inline]
    fn encode_len(&self) -> usize {
        core::mem::size_of::<isize>()
    }

    #[inline]
    fn encode(&self, out: &mut [u8]) {
        out[..core::mem::size_of::<isize>()].copy_from_slice(&self.to_le_bytes());
    }

    #[inline]
    fn decode(bytes: &[u8], cursor: &mut usize) -> Self {
        let size = core::mem::size_of::<isize>();
        let end = *cursor + size;
        let mut raw = [0u8; core::mem::size_of::<isize>()];
        raw.copy_from_slice(&bytes[*cursor..end]);
        *cursor = end;
        isize::from_le_bytes(raw)
    }
}

impl BehaviorFieldCodec for Entity {
    const ALIGN: usize = core::mem::size_of::<u64>();

    #[inline]
    fn encode_len(&self) -> usize {
        8
    }

    #[inline]
    fn encode(&self, out: &mut [u8]) {
        out[..8].copy_from_slice(&self.to_bits().to_le_bytes());
    }

    #[inline]
    fn decode(bytes: &[u8], cursor: &mut usize) -> Self {
        let end = *cursor + 8;
        let mut raw = [0u8; 8];
        raw.copy_from_slice(&bytes[*cursor..end]);
        *cursor = end;
        Entity::from_bits(u64::from_le_bytes(raw))
    }
}

impl BehaviorFieldCodec for Vec2 {
    const ALIGN: usize = 4;

    #[inline]
    fn encode_len(&self) -> usize {
        8
    }

    #[inline]
    fn encode(&self, out: &mut [u8]) {
        let array = self.to_array();
        out[..4].copy_from_slice(&array[0].to_le_bytes());
        out[4..8].copy_from_slice(&array[1].to_le_bytes());
    }

    #[inline]
    fn decode(bytes: &[u8], cursor: &mut usize) -> Self {
        let mut raw = [[0u8; 4]; 2];
        raw[0].copy_from_slice(&bytes[*cursor..*cursor + 4]);
        raw[1].copy_from_slice(&bytes[*cursor + 4..*cursor + 8]);
        *cursor += 8;
        Vec2::from_array([f32::from_le_bytes(raw[0]), f32::from_le_bytes(raw[1])])
    }
}

impl BehaviorFieldCodec for Vec3 {
    const ALIGN: usize = 4;

    #[inline]
    fn encode_len(&self) -> usize {
        12
    }

    #[inline]
    fn encode(&self, out: &mut [u8]) {
        let array = self.to_array();
        out[..4].copy_from_slice(&array[0].to_le_bytes());
        out[4..8].copy_from_slice(&array[1].to_le_bytes());
        out[8..12].copy_from_slice(&array[2].to_le_bytes());
    }

    #[inline]
    fn decode(bytes: &[u8], cursor: &mut usize) -> Self {
        let mut raw = [[0u8; 4]; 3];
        raw[0].copy_from_slice(&bytes[*cursor..*cursor + 4]);
        raw[1].copy_from_slice(&bytes[*cursor + 4..*cursor + 8]);
        raw[2].copy_from_slice(&bytes[*cursor + 8..*cursor + 12]);
        *cursor += 12;
        Vec3::from_array([
            f32::from_le_bytes(raw[0]),
            f32::from_le_bytes(raw[1]),
            f32::from_le_bytes(raw[2]),
        ])
    }
}

impl BehaviorFieldCodec for Vec4 {
    const ALIGN: usize = 4;

    #[inline]
    fn encode_len(&self) -> usize {
        16
    }

    #[inline]
    fn encode(&self, out: &mut [u8]) {
        let array = self.to_array();
        out[..4].copy_from_slice(&array[0].to_le_bytes());
        out[4..8].copy_from_slice(&array[1].to_le_bytes());
        out[8..12].copy_from_slice(&array[2].to_le_bytes());
        out[12..16].copy_from_slice(&array[3].to_le_bytes());
    }

    #[inline]
    fn decode(bytes: &[u8], cursor: &mut usize) -> Self {
        let mut raw = [[0u8; 4]; 4];
        raw[0].copy_from_slice(&bytes[*cursor..*cursor + 4]);
        raw[1].copy_from_slice(&bytes[*cursor + 4..*cursor + 8]);
        raw[2].copy_from_slice(&bytes[*cursor + 8..*cursor + 12]);
        raw[3].copy_from_slice(&bytes[*cursor + 12..*cursor + 16]);
        *cursor += 16;
        Vec4::from_array([
            f32::from_le_bytes(raw[0]),
            f32::from_le_bytes(raw[1]),
            f32::from_le_bytes(raw[2]),
            f32::from_le_bytes(raw[3]),
        ])
    }
}

impl BehaviorFieldCodec for Quat {
    const ALIGN: usize = 4;

    #[inline]
    fn encode_len(&self) -> usize {
        16
    }

    #[inline]
    fn encode(&self, out: &mut [u8]) {
        let array = self.to_array();
        out[..4].copy_from_slice(&array[0].to_le_bytes());
        out[4..8].copy_from_slice(&array[1].to_le_bytes());
        out[8..12].copy_from_slice(&array[2].to_le_bytes());
        out[12..16].copy_from_slice(&array[3].to_le_bytes());
    }

    #[inline]
    fn decode(bytes: &[u8], cursor: &mut usize) -> Self {
        let mut raw = [[0u8; 4]; 4];
        raw[0].copy_from_slice(&bytes[*cursor..*cursor + 4]);
        raw[1].copy_from_slice(&bytes[*cursor + 4..*cursor + 8]);
        raw[2].copy_from_slice(&bytes[*cursor + 8..*cursor + 12]);
        raw[3].copy_from_slice(&bytes[*cursor + 12..*cursor + 16]);
        *cursor += 16;
        Quat::from_array([
            f32::from_le_bytes(raw[0]),
            f32::from_le_bytes(raw[1]),
            f32::from_le_bytes(raw[2]),
            f32::from_le_bytes(raw[3]),
        ])
    }
}

impl BehaviorFieldCodec for Color {
    const ALIGN: usize = 4;

    #[inline]
    fn encode_len(&self) -> usize {
        16
    }

    #[inline]
    fn encode(&self, out: &mut [u8]) {
        let linear = self.to_linear();
        out[..4].copy_from_slice(&linear.red.to_le_bytes());
        out[4..8].copy_from_slice(&linear.green.to_le_bytes());
        out[8..12].copy_from_slice(&linear.blue.to_le_bytes());
        out[12..16].copy_from_slice(&linear.alpha.to_le_bytes());
    }

    #[inline]
    fn decode(bytes: &[u8], cursor: &mut usize) -> Self {
        let mut r = [0u8; 4];
        let mut g = [0u8; 4];
        let mut b = [0u8; 4];
        let mut a = [0u8; 4];
        let start = *cursor;
        r.copy_from_slice(&bytes[start..start + 4]);
        g.copy_from_slice(&bytes[start + 4..start + 8]);
        b.copy_from_slice(&bytes[start + 8..start + 12]);
        a.copy_from_slice(&bytes[start + 12..start + 16]);
        *cursor += 16;
        Color::linear_rgba(
            f32::from_le_bytes(r),
            f32::from_le_bytes(g),
            f32::from_le_bytes(b),
            f32::from_le_bytes(a),
        )
    }
}

impl BehaviorFieldCodec for BehaviorState {
    const ALIGN: usize = 1;

    #[inline]
    fn encode_len(&self) -> usize {
        1
    }

    #[inline]
    fn encode(&self, out: &mut [u8]) {
        out[0] = *self as u8;
    }

    #[inline]
    fn decode(bytes: &[u8], cursor: &mut usize) -> Self {
        let value = bytes[*cursor];
        *cursor += 1;
        match value {
            0 => Self::Inactive,
            1 => Self::Start,
            2 => Self::Running,
            3 => Self::Success,
            4 => Self::Cancelled,
            5 => Self::Error,
            _ => panic!("invalid BehaviorState discriminant {value}"),
        }
    }
}

impl BehaviorFieldCodec for PhaseStatus {
    const ALIGN: usize = 1;

    #[inline]
    fn encode_len(&self) -> usize {
        1
    }

    #[inline]
    fn encode(&self, out: &mut [u8]) {
        out[0] = *self as u8;
    }

    #[inline]
    fn decode(bytes: &[u8], cursor: &mut usize) -> Self {
        let value = bytes[*cursor];
        *cursor += 1;
        match value {
            0 => Self::Inactive,
            1 => Self::Start,
            2 => Self::Running,
            3 => Self::Success,
            4 => Self::Cancelled,
            5 => Self::Error,
            _ => panic!("invalid PhaseStatus discriminant {value}"),
        }
    }
}

impl BehaviorFieldCodec for PlanState {
    const ALIGN: usize = 1;

    #[inline]
    fn encode_len(&self) -> usize {
        1
    }

    #[inline]
    fn encode(&self, out: &mut [u8]) {
        out[0] = *self as u8;
    }

    #[inline]
    fn decode(bytes: &[u8], cursor: &mut usize) -> Self {
        let value = bytes[*cursor];
        *cursor += 1;
        match value {
            0 => Self::Inactive,
            1 => Self::Start,
            2 => Self::Running,
            3 => Self::Success,
            4 => Self::Cancelled,
            5 => Self::Error,
            _ => panic!("invalid PlanState discriminant {value}"),
        }
    }
}

impl BehaviorFieldCodec for PhaseCompletion {
    const ALIGN: usize = 1;

    #[inline]
    fn encode_len(&self) -> usize {
        1
    }

    #[inline]
    fn encode(&self, out: &mut [u8]) {
        out[0] = *self as u8;
    }

    #[inline]
    fn decode(bytes: &[u8], cursor: &mut usize) -> Self {
        let value = bytes[*cursor];
        *cursor += 1;
        match value {
            0 => Self::AllSuccess,
            1 => Self::AnySuccess,
            2 => Self::AllTerminal,
            3 => Self::Manual,
            _ => panic!("invalid PhaseCompletion discriminant {value}"),
        }
    }
}

impl BehaviorFieldCodec for BehaviorPolicy {
    const ALIGN: usize = 1;

    #[inline]
    fn encode_len(&self) -> usize {
        1
    }

    #[inline]
    fn encode(&self, out: &mut [u8]) {
        out[0] = *self as u8;
    }

    #[inline]
    fn decode(bytes: &[u8], cursor: &mut usize) -> Self {
        let value = bytes[*cursor];
        *cursor += 1;
        match value {
            0 => Self::StateBased,
            1 => Self::CompositionBased,
            _ => panic!("invalid BehaviorPolicy discriminant {value}"),
        }
    }
}

impl<T> BehaviorFieldCodec for Option<T>
where
    T: BehaviorFieldCodec,
{
    const ALIGN: usize = T::ALIGN;

    #[inline]
    fn encode_len(&self) -> usize {
        match self {
            None => 1,
            Some(value) => {
                let payload_offset = align_up(1, T::ALIGN);
                payload_offset + value.encode_len()
            }
        }
    }

    #[inline]
    fn encode(&self, out: &mut [u8]) {
        match self {
            None => {
                out[0] = 0;
            }
            Some(value) => {
                out[0] = 1;
                let payload_offset = align_up(1, T::ALIGN);
                out[1..payload_offset].fill(0);
                let len = value.encode_len();
                value.encode(&mut out[payload_offset..payload_offset + len]);
            }
        }
    }

    #[inline]
    fn decode(bytes: &[u8], cursor: &mut usize) -> Self {
        let tag = bytes[*cursor];
        *cursor += 1;
        match tag {
            0 => None,
            1 => {
                *cursor = align_up(*cursor, T::ALIGN);
                Some(T::decode(bytes, cursor))
            }
            other => panic!("invalid Option tag {other}"),
        }
    }
}

impl<T, const N: usize> BehaviorFieldCodec for [T; N]
where
    T: BehaviorFieldCodec,
{
    const ALIGN: usize = T::ALIGN;

    #[inline]
    fn encode_len(&self) -> usize {
        let mut cursor = 0usize;
        for value in self {
            cursor = align_up(cursor, T::ALIGN);
            cursor += value.encode_len();
        }
        cursor
    }

    #[inline]
    fn encode(&self, out: &mut [u8]) {
        let mut cursor = 0usize;
        for value in self {
            let aligned = align_up(cursor, T::ALIGN);
            out[cursor..aligned].fill(0);
            cursor = aligned;
            let len = value.encode_len();
            value.encode(&mut out[cursor..cursor + len]);
            cursor += len;
        }
    }

    #[inline]
    fn decode(bytes: &[u8], cursor: &mut usize) -> Self {
        core::array::from_fn(|_| {
            *cursor = align_up(*cursor, T::ALIGN);
            T::decode(bytes, cursor)
        })
    }
}

impl<T> BehaviorFieldCodec for Vec<T>
where
    T: BehaviorFieldCodec,
{
    const ALIGN: usize = if T::ALIGN > 4 { T::ALIGN } else { 4 };

    #[inline]
    fn encode_len(&self) -> usize {
        let mut cursor = 4usize;
        for value in self {
            cursor = align_up(cursor, T::ALIGN);
            cursor += value.encode_len();
        }
        cursor
    }

    #[inline]
    fn encode(&self, out: &mut [u8]) {
        let len = u32::try_from(self.len()).expect("vector length exceeds u32::MAX");
        out[..4].copy_from_slice(&len.to_le_bytes());
        let mut cursor = 4usize;
        for value in self {
            let aligned = align_up(cursor, T::ALIGN);
            out[cursor..aligned].fill(0);
            cursor = aligned;
            let value_len = value.encode_len();
            value.encode(&mut out[cursor..cursor + value_len]);
            cursor += value_len;
        }
    }

    #[inline]
    fn decode(bytes: &[u8], cursor: &mut usize) -> Self {
        let mut raw = [0u8; 4];
        raw.copy_from_slice(&bytes[*cursor..*cursor + 4]);
        let len = u32::from_le_bytes(raw) as usize;
        *cursor += 4;

        let mut values = Vec::with_capacity(len);
        for _ in 0..len {
            *cursor = align_up(*cursor, T::ALIGN);
            values.push(T::decode(bytes, cursor));
        }
        values
    }
}

impl BehaviorFieldCodec for String {
    const ALIGN: usize = 1;

    #[inline]
    fn encode_len(&self) -> usize {
        4 + self.len()
    }

    #[inline]
    fn encode(&self, out: &mut [u8]) {
        let len = u32::try_from(self.len()).expect("string length exceeds u32::MAX");
        out[..4].copy_from_slice(&len.to_le_bytes());
        out[4..4 + self.len()].copy_from_slice(self.as_bytes());
    }

    #[inline]
    fn decode(bytes: &[u8], cursor: &mut usize) -> Self {
        let mut raw = [0u8; 4];
        raw.copy_from_slice(&bytes[*cursor..*cursor + 4]);
        let len = u32::from_le_bytes(raw) as usize;
        *cursor += 4;
        let end = *cursor + len;
        let value = String::from_utf8(bytes[*cursor..end].to_vec())
            .expect("encoded behavior string is not valid UTF-8");
        *cursor = end;
        value
    }
}
