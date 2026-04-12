use std::fmt;

use serde::{Deserialize, Serialize};

use crate::BehaviorError;

/// Stable behavior identifier derived from a canonical name.
#[repr(transparent)]
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
pub struct BehaviorId(u64);

impl BehaviorId {
    /// Return the raw `u64` value.
    #[inline]
    pub const fn as_u64(self) -> u64 {
        self.0
    }

    /// Build an id from a raw `u64`.
    #[inline]
    pub const fn from_raw(raw: u64) -> Self {
        Self(raw)
    }

    /// Build a stable id from a canonical behavior name.
    ///
    /// Prefer the derive-generated `KIND_ID` in hot paths.
    pub fn from_name(name: impl AsRef<str>) -> Result<Self, BehaviorError> {
        let canonical = name.as_ref().trim();
        if canonical.is_empty() {
            return Err(BehaviorError::InvalidKindName {
                name: name.as_ref().to_string(),
            });
        }
        Ok(Self(hash_canonical_name(canonical)))
    }
}

impl From<u64> for BehaviorId {
    #[inline]
    fn from(value: u64) -> Self {
        Self(value)
    }
}

impl From<BehaviorId> for u64 {
    #[inline]
    fn from(value: BehaviorId) -> Self {
        value.0
    }
}

impl fmt::Display for BehaviorId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

#[cfg(feature = "semantics")]
impl From<bevy_semantics::Kind> for BehaviorId {
    #[inline]
    fn from(value: bevy_semantics::Kind) -> Self {
        Self(value.as_u64())
    }
}

#[cfg(feature = "semantics")]
impl From<BehaviorId> for bevy_semantics::Kind {
    #[inline]
    fn from(value: BehaviorId) -> Self {
        Self::from(value.0)
    }
}

#[inline]
pub(crate) fn hash_canonical_name(name: &str) -> u64 {
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"bevy_semantics.kind.v1:");
    hasher.update(name.as_bytes());
    let digest = hasher.finalize();
    let bytes = digest.as_bytes();
    let mut raw = [0u8; 8];
    raw.copy_from_slice(&bytes[..8]);
    u64::from_le_bytes(raw)
}
