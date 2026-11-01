use crate::error::BehaviorError;
use crate::state::{BehaviorPolicy, BehaviorState, PhaseStatus, PlanState};

use super::{read_array, require_len, BehaviorFieldCodec};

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
            6 => Ok(Self::Failure),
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
            1 => Ok(Self::Running),
            2 => Ok(Self::Success),
            3 => Ok(Self::Cancelled),
            4 => Ok(Self::Error),
            5 => Ok(Self::Failure),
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
            1 => Ok(Self::Running),
            2 => Ok(Self::Success),
            3 => Ok(Self::Cancelled),
            4 => Ok(Self::Error),
            5 => Ok(Self::Failure),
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
