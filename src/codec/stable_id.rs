use bevy_stable_id::StableId;

use crate::{BehaviorError, BehaviorFieldCodec};

use super::read_array;

impl BehaviorFieldCodec for StableId {
    const ALIGN: usize = core::mem::align_of::<u128>();

    #[inline]
    fn encode_len(&self) -> usize {
        core::mem::size_of::<u128>()
    }

    #[inline]
    fn encode(&self, out: &mut [u8]) -> Result<(), BehaviorError> {
        if out.len() < core::mem::size_of::<u128>() {
            return Err(BehaviorError::CodecBufferTooSmall {
                operation: "encoding a stable ID",
                needed: core::mem::size_of::<u128>(),
                available: out.len(),
            });
        }
        out[..core::mem::size_of::<u128>()].copy_from_slice(&self.as_u128().to_le_bytes());
        Ok(())
    }

    #[inline]
    fn decode(bytes: &[u8], cursor: &mut usize) -> Result<Self, BehaviorError> {
        let value = u128::from_le_bytes(read_array(bytes, cursor, "decoding a stable ID")?);
        StableId::from_u128(value).map_err(|_| BehaviorError::InvalidStableId { value })
    }
}
