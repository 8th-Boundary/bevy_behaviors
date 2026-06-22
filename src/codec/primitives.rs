use crate::error::BehaviorError;

use super::{read_array, require_len, BehaviorFieldCodec};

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
