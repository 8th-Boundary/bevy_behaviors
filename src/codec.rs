use bevy_color::Color;
use bevy_ecs::entity::Entity;
use bevy_math::{Quat, Vec2, Vec3, Vec4};

use crate::error::BehaviorError;
use crate::state::{BehaviorPolicy, BehaviorState, PhaseStatus, PlanState};

/// Round `value` up to the next multiple of `align`.
///
/// An alignment of zero is treated as one. Arithmetic overflow saturates at
/// `usize::MAX`; fallible callers should use APIs such as
/// [`push_aligned_bytes`] that report overflow explicitly.
#[inline]
pub fn align_up(value: usize, align: usize) -> usize {
    checked_align_up(value, align).unwrap_or(usize::MAX)
}

/// Return the padding required to align `value` to `align`.
#[inline]
pub fn padding_for(value: usize, align: usize) -> usize {
    align_up(value, align) - value
}

/// Append bytes at an aligned offset and return `(offset, length)`.
///
/// This returns an error if the resulting storage cannot be represented by the
/// plan's 32-bit offsets.
#[inline]
pub fn push_aligned_bytes(
    data: &mut Vec<u8>,
    bytes: &[u8],
    align: usize,
) -> Result<(u32, u32), BehaviorError> {
    let offset = checked_align_up(data.len(), align).ok_or(BehaviorError::ArithmeticOverflow {
        operation: "aligning behavior bytes",
    })?;
    let end = offset
        .checked_add(bytes.len())
        .ok_or(BehaviorError::ArithmeticOverflow {
            operation: "appending behavior bytes",
        })?;
    let offset_u32 =
        u32::try_from(offset).map_err(|_| BehaviorError::PlanTooLarge { len: offset })?;
    let len_u32 =
        u32::try_from(bytes.len()).map_err(|_| BehaviorError::PlanTooLarge { len: bytes.len() })?;
    u32::try_from(end).map_err(|_| BehaviorError::PlanTooLarge { len: end })?;

    if offset > data.len() {
        data.resize(offset, 0);
    }
    data.reserve(end - data.len());
    data.extend_from_slice(bytes);
    Ok((offset_u32, len_u32))
}

/// Binary codec used by the derive macro for behavior fields.
pub trait BehaviorFieldCodec: Sized {
    /// Required alignment of this field in a behavior payload.
    const ALIGN: usize;

    /// Number of bytes required to encode this value.
    fn encode_len(&self) -> usize;

    /// Encode this value into `out`.
    fn encode(&self, out: &mut [u8]) -> Result<(), BehaviorError>;

    /// Decode this value from `bytes`, advancing `cursor`.
    fn decode(bytes: &[u8], cursor: &mut usize) -> Result<Self, BehaviorError>;

    /// Return [`BehaviorFieldCodec::ALIGN`].
    #[inline]
    fn align() -> usize {
        Self::ALIGN
    }
}

#[inline]
pub(crate) fn checked_align_up(value: usize, align: usize) -> Option<usize> {
    let align = align.max(1);
    let remainder = value % align;
    if remainder == 0 {
        Some(value)
    } else {
        value.checked_add(align - remainder)
    }
}

#[inline]
fn require_len(
    available: usize,
    needed: usize,
    operation: &'static str,
) -> Result<(), BehaviorError> {
    if available < needed {
        Err(BehaviorError::CodecBufferTooSmall {
            operation,
            needed,
            available,
        })
    } else {
        Ok(())
    }
}

#[inline]
fn read_array<const N: usize>(
    bytes: &[u8],
    cursor: &mut usize,
    operation: &'static str,
) -> Result<[u8; N], BehaviorError> {
    let available = bytes.len().saturating_sub(*cursor);
    require_len(available, N, operation)?;
    let end = cursor
        .checked_add(N)
        .ok_or(BehaviorError::ArithmeticOverflow { operation })?;
    let mut raw = [0u8; N];
    raw.copy_from_slice(&bytes[*cursor..end]);
    *cursor = end;
    Ok(raw)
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
                fn encode(&self, out: &mut [u8]) -> Result<(), BehaviorError> {
                    require_len(out.len(), core::mem::size_of::<$ty>(), "encoding an integer")?;
                    out[..core::mem::size_of::<$ty>()].copy_from_slice(&self.to_le_bytes());
                    Ok(())
                }

                #[inline]
                fn decode(bytes: &[u8], cursor: &mut usize) -> Result<Self, BehaviorError> {
                    Ok(<$ty>::from_le_bytes(read_array(
                        bytes,
                        cursor,
                        "decoding an integer",
                    )?))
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
                fn encode(&self, out: &mut [u8]) -> Result<(), BehaviorError> {
                    require_len(out.len(), core::mem::size_of::<$ty>(), "encoding a float")?;
                    out[..core::mem::size_of::<$ty>()].copy_from_slice(&self.to_le_bytes());
                    Ok(())
                }

                #[inline]
                fn decode(bytes: &[u8], cursor: &mut usize) -> Result<Self, BehaviorError> {
                    Ok(<$ty>::from_le_bytes(read_array(
                        bytes,
                        cursor,
                        "decoding a float",
                    )?))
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
    fn encode(&self, out: &mut [u8]) -> Result<(), BehaviorError> {
        require_len(out.len(), 1, "encoding a bool")?;
        out[0] = u8::from(*self);
        Ok(())
    }

    #[inline]
    fn decode(bytes: &[u8], cursor: &mut usize) -> Result<Self, BehaviorError> {
        let value = read_array::<1>(bytes, cursor, "decoding a bool")?[0];
        match value {
            0 => Ok(false),
            1 => Ok(true),
            value => Err(BehaviorError::InvalidCodecValue {
                type_name: "bool",
                value: u64::from(value),
            }),
        }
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
    fn encode(&self, out: &mut [u8]) -> Result<(), BehaviorError> {
        require_len(out.len(), core::mem::size_of::<usize>(), "encoding usize")?;
        out[..core::mem::size_of::<usize>()].copy_from_slice(&self.to_le_bytes());
        Ok(())
    }

    #[inline]
    fn decode(bytes: &[u8], cursor: &mut usize) -> Result<Self, BehaviorError> {
        Ok(usize::from_le_bytes(read_array(
            bytes,
            cursor,
            "decoding usize",
        )?))
    }
}

impl BehaviorFieldCodec for isize {
    const ALIGN: usize = core::mem::size_of::<isize>();

    #[inline]
    fn encode_len(&self) -> usize {
        core::mem::size_of::<isize>()
    }

    #[inline]
    fn encode(&self, out: &mut [u8]) -> Result<(), BehaviorError> {
        require_len(out.len(), core::mem::size_of::<isize>(), "encoding isize")?;
        out[..core::mem::size_of::<isize>()].copy_from_slice(&self.to_le_bytes());
        Ok(())
    }

    #[inline]
    fn decode(bytes: &[u8], cursor: &mut usize) -> Result<Self, BehaviorError> {
        Ok(isize::from_le_bytes(read_array(
            bytes,
            cursor,
            "decoding isize",
        )?))
    }
}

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

impl BehaviorFieldCodec for BehaviorState {
    const ALIGN: usize = 1;

    #[inline]
    fn encode_len(&self) -> usize {
        1
    }

    #[inline]
    fn encode(&self, out: &mut [u8]) -> Result<(), BehaviorError> {
        require_len(out.len(), 1, "encoding BehaviorState")?;
        out[0] = *self as u8;
        Ok(())
    }

    #[inline]
    fn decode(bytes: &[u8], cursor: &mut usize) -> Result<Self, BehaviorError> {
        let value = read_array::<1>(bytes, cursor, "decoding BehaviorState")?[0];
        match value {
            0 => Ok(Self::Inactive),
            1 => Ok(Self::Start),
            2 => Ok(Self::Running),
            3 => Ok(Self::Success),
            4 => Ok(Self::Cancelled),
            5 => Ok(Self::Error),
            value => Err(BehaviorError::InvalidCodecValue {
                type_name: "BehaviorState",
                value: u64::from(value),
            }),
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
    fn encode(&self, out: &mut [u8]) -> Result<(), BehaviorError> {
        require_len(out.len(), 1, "encoding PhaseStatus")?;
        out[0] = *self as u8;
        Ok(())
    }

    #[inline]
    fn decode(bytes: &[u8], cursor: &mut usize) -> Result<Self, BehaviorError> {
        let value = read_array::<1>(bytes, cursor, "decoding PhaseStatus")?[0];
        match value {
            0 => Ok(Self::Inactive),
            1 => Ok(Self::Start),
            2 => Ok(Self::Running),
            3 => Ok(Self::Success),
            4 => Ok(Self::Cancelled),
            5 => Ok(Self::Error),
            value => Err(BehaviorError::InvalidCodecValue {
                type_name: "PhaseStatus",
                value: u64::from(value),
            }),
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
    fn encode(&self, out: &mut [u8]) -> Result<(), BehaviorError> {
        require_len(out.len(), 1, "encoding PlanState")?;
        out[0] = *self as u8;
        Ok(())
    }

    #[inline]
    fn decode(bytes: &[u8], cursor: &mut usize) -> Result<Self, BehaviorError> {
        let value = read_array::<1>(bytes, cursor, "decoding PlanState")?[0];
        match value {
            0 => Ok(Self::Inactive),
            1 => Ok(Self::Start),
            2 => Ok(Self::Running),
            3 => Ok(Self::Success),
            4 => Ok(Self::Cancelled),
            5 => Ok(Self::Error),
            value => Err(BehaviorError::InvalidCodecValue {
                type_name: "PlanState",
                value: u64::from(value),
            }),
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
    fn encode(&self, out: &mut [u8]) -> Result<(), BehaviorError> {
        require_len(out.len(), 1, "encoding BehaviorPolicy")?;
        out[0] = *self as u8;
        Ok(())
    }

    #[inline]
    fn decode(bytes: &[u8], cursor: &mut usize) -> Result<Self, BehaviorError> {
        let value = read_array::<1>(bytes, cursor, "decoding BehaviorPolicy")?[0];
        match value {
            0 => Ok(Self::StateBased),
            1 => Ok(Self::CompositionBased),
            value => Err(BehaviorError::InvalidCodecValue {
                type_name: "BehaviorPolicy",
                value: u64::from(value),
            }),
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
                payload_offset.saturating_add(value.encode_len())
            }
        }
    }

    #[inline]
    fn encode(&self, out: &mut [u8]) -> Result<(), BehaviorError> {
        require_len(out.len(), self.encode_len(), "encoding Option")?;
        match self {
            None => {
                out[0] = 0;
            }
            Some(value) => {
                out[0] = 1;
                let payload_offset = align_up(1, T::ALIGN);
                out[1..payload_offset].fill(0);
                let len = value.encode_len();
                value.encode(&mut out[payload_offset..payload_offset + len])?;
            }
        }
        Ok(())
    }

    #[inline]
    fn decode(bytes: &[u8], cursor: &mut usize) -> Result<Self, BehaviorError> {
        let tag = read_array::<1>(bytes, cursor, "decoding Option")?[0];
        match tag {
            0 => Ok(None),
            1 => {
                *cursor = checked_align_up(*cursor, T::ALIGN).ok_or(
                    BehaviorError::ArithmeticOverflow {
                        operation: "aligning an optional behavior field",
                    },
                )?;
                Ok(Some(T::decode(bytes, cursor)?))
            }
            value => Err(BehaviorError::InvalidCodecValue {
                type_name: "Option",
                value: u64::from(value),
            }),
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
            cursor = cursor.saturating_add(value.encode_len());
        }
        cursor
    }

    #[inline]
    fn encode(&self, out: &mut [u8]) -> Result<(), BehaviorError> {
        require_len(out.len(), self.encode_len(), "encoding an array")?;
        let mut cursor = 0usize;
        for value in self {
            let aligned = align_up(cursor, T::ALIGN);
            out[cursor..aligned].fill(0);
            cursor = aligned;
            let len = value.encode_len();
            value.encode(&mut out[cursor..cursor + len])?;
            cursor += len;
        }
        Ok(())
    }

    #[inline]
    fn decode(bytes: &[u8], cursor: &mut usize) -> Result<Self, BehaviorError> {
        let mut values = Vec::with_capacity(N);
        for _ in 0..N {
            *cursor =
                checked_align_up(*cursor, T::ALIGN).ok_or(BehaviorError::ArithmeticOverflow {
                    operation: "aligning an array behavior field",
                })?;
            values.push(T::decode(bytes, cursor)?);
        }
        values
            .try_into()
            .map_err(|_| BehaviorError::ArithmeticOverflow {
                operation: "constructing a decoded behavior array",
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
            cursor = cursor.saturating_add(value.encode_len());
        }
        cursor
    }

    #[inline]
    fn encode(&self, out: &mut [u8]) -> Result<(), BehaviorError> {
        require_len(out.len(), self.encode_len(), "encoding a vector")?;
        let len = u32::try_from(self.len()).map_err(|_| BehaviorError::CollectionTooLarge {
            type_name: "Vec",
            len: self.len(),
        })?;
        out[..4].copy_from_slice(&len.to_le_bytes());
        let mut cursor = 4usize;
        for value in self {
            let aligned = align_up(cursor, T::ALIGN);
            out[cursor..aligned].fill(0);
            cursor = aligned;
            let value_len = value.encode_len();
            value.encode(&mut out[cursor..cursor + value_len])?;
            cursor += value_len;
        }
        Ok(())
    }

    #[inline]
    fn decode(bytes: &[u8], cursor: &mut usize) -> Result<Self, BehaviorError> {
        let len =
            u32::from_le_bytes(read_array(bytes, cursor, "decoding a vector length")?) as usize;

        let mut values = Vec::new();
        for _ in 0..len {
            *cursor =
                checked_align_up(*cursor, T::ALIGN).ok_or(BehaviorError::ArithmeticOverflow {
                    operation: "aligning a vector behavior field",
                })?;
            values.push(T::decode(bytes, cursor)?);
        }
        Ok(values)
    }
}

impl BehaviorFieldCodec for String {
    const ALIGN: usize = 1;

    #[inline]
    fn encode_len(&self) -> usize {
        4usize.saturating_add(self.len())
    }

    #[inline]
    fn encode(&self, out: &mut [u8]) -> Result<(), BehaviorError> {
        require_len(out.len(), self.encode_len(), "encoding a string")?;
        let len = u32::try_from(self.len()).map_err(|_| BehaviorError::CollectionTooLarge {
            type_name: "String",
            len: self.len(),
        })?;
        out[..4].copy_from_slice(&len.to_le_bytes());
        out[4..4 + self.len()].copy_from_slice(self.as_bytes());
        Ok(())
    }

    #[inline]
    fn decode(bytes: &[u8], cursor: &mut usize) -> Result<Self, BehaviorError> {
        let len =
            u32::from_le_bytes(read_array(bytes, cursor, "decoding a string length")?) as usize;
        let available = bytes.len().saturating_sub(*cursor);
        require_len(available, len, "decoding a string")?;
        let end = cursor
            .checked_add(len)
            .ok_or(BehaviorError::ArithmeticOverflow {
                operation: "decoding a string",
            })?;
        let value = String::from_utf8(bytes[*cursor..end].to_vec())
            .map_err(|_| BehaviorError::InvalidUtf8)?;
        *cursor = end;
        Ok(value)
    }
}
