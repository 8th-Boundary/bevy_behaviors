use crate::error::BehaviorError;

mod bevy_types;
mod collections;
mod lifecycle;
mod primitives;
mod reuse;
#[cfg(feature = "stable_id")]
mod stable_id;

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

pub use reuse::{PreparedPrimitiveVec, PrimitiveBehaviorField, ReusableBehaviorField};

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
