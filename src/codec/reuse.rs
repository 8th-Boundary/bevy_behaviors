use std::marker::PhantomData;

use super::{checked_align_up, read_array, require_len, BehaviorFieldCodec};
use crate::BehaviorError;

/// A field that can validate a payload before reusing its resident allocation.
///
/// `prepare` must not modify the component, and `apply_prepared` must not fail.
pub trait ReusableBehaviorField: BehaviorFieldCodec {
    /// Validated input retained until all other fields have also decoded.
    type Prepared<'a>;
    /// Validate and prepare a field without changing the resident value.
    fn prepare<'a>(
        bytes: &'a [u8],
        cursor: &mut usize,
    ) -> Result<Self::Prepared<'a>, BehaviorError>;
    /// Apply previously validated input.
    fn apply_prepared(&mut self, prepared: Self::Prepared<'_>);
}

impl ReusableBehaviorField for String {
    type Prepared<'a> = &'a str;

    fn prepare<'a>(bytes: &'a [u8], cursor: &mut usize) -> Result<&'a str, BehaviorError> {
        let len =
            u32::from_le_bytes(read_array(bytes, cursor, "decoding a string length")?) as usize;
        require_len(
            bytes.len().saturating_sub(*cursor),
            len,
            "decoding a string",
        )?;
        let end = cursor
            .checked_add(len)
            .ok_or(BehaviorError::ArithmeticOverflow {
                operation: "decoding a string",
            })?;
        let value =
            std::str::from_utf8(&bytes[*cursor..end]).map_err(|_| BehaviorError::InvalidUtf8)?;
        *cursor = end;
        Ok(value)
    }

    fn apply_prepared(&mut self, value: &str) {
        self.clear();
        self.push_str(value);
    }
}

mod sealed {
    pub trait Sealed {}
    macro_rules! seal { ($($ty:ty),*) => { $(impl Sealed for $ty {})* }; }
    seal!(bool, u8, i8, u16, i16, u32, i32, u64, i64, u128, i128, usize, isize, f32, f64);
}

/// Built-in primitive with a deterministic codec suitable for two-pass validation.
pub trait PrimitiveBehaviorField: sealed::Sealed + BehaviorFieldCodec + Copy {}
macro_rules! primitives { ($($ty:ty),*) => { $(impl PrimitiveBehaviorField for $ty {})* }; }
primitives!(bool, u8, i8, u16, i16, u32, i32, u64, i64, u128, i128, usize, isize, f32, f64);

/// Validated primitive vector payload.
pub struct PreparedPrimitiveVec<'a, T> {
    bytes: &'a [u8],
    start: usize,
    len: usize,
    marker: PhantomData<T>,
}

impl<T: PrimitiveBehaviorField> ReusableBehaviorField for Vec<T> {
    type Prepared<'a> = PreparedPrimitiveVec<'a, T>;

    fn prepare<'a>(
        bytes: &'a [u8],
        cursor: &mut usize,
    ) -> Result<Self::Prepared<'a>, BehaviorError> {
        let len =
            u32::from_le_bytes(read_array(bytes, cursor, "decoding a vector length")?) as usize;
        let start = *cursor;
        for _ in 0..len {
            *cursor =
                checked_align_up(*cursor, T::ALIGN).ok_or(BehaviorError::ArithmeticOverflow {
                    operation: "aligning a vector behavior field",
                })?;
            T::decode(bytes, cursor)?;
        }
        Ok(PreparedPrimitiveVec {
            bytes,
            start,
            len,
            marker: PhantomData,
        })
    }

    fn apply_prepared(&mut self, prepared: Self::Prepared<'_>) {
        self.clear();
        self.reserve(prepared.len);
        let mut cursor = prepared.start;
        for _ in 0..prepared.len {
            cursor =
                checked_align_up(cursor, T::ALIGN).expect("validated primitive vector alignment");
            self.push(T::decode(prepared.bytes, &mut cursor).expect("validated primitive vector"));
        }
    }
}
