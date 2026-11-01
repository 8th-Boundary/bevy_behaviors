use crate::error::BehaviorError;

use super::{align_up, checked_align_up, read_array, require_len, BehaviorFieldCodec};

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
        let mut error = None;
        let values: [Option<T>; N] = core::array::from_fn(|_| {
            if error.is_some() {
                return None;
            }
            let result = checked_align_up(*cursor, T::ALIGN)
                .ok_or(BehaviorError::ArithmeticOverflow {
                    operation: "aligning an array behavior field",
                })
                .and_then(|aligned| {
                    *cursor = aligned;
                    T::decode(bytes, cursor)
                });
            match result {
                Ok(value) => Some(value),
                Err(cause) => {
                    error = Some(cause);
                    None
                }
            }
        });
        if let Some(error) = error {
            return Err(error);
        }
        Ok(values.map(|value| value.expect("all array elements decoded successfully")))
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
