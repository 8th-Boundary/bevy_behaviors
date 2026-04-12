use std::collections::HashMap;

use crate::error::BehaviorError;

/// Compact lane bitmask.
pub type LaneMask = u64;

/// Typed lane label for ergonomic mask construction.
pub trait LaneLabel: Copy + 'static {
    fn name(self) -> &'static str;
}

/// Helpers for manipulating lane bitmasks.
pub trait LaneMaskExt {
    fn with(self, lane: LaneMask) -> Self;
    fn has(&self, lane: LaneMask) -> bool;
    fn set(&mut self, lane: LaneMask, enabled: bool);
    fn overlaps(self, other: Self) -> bool;
}

impl LaneMaskExt for LaneMask {
    #[inline]
    fn with(self, lane: LaneMask) -> Self {
        self | lane
    }

    #[inline]
    fn has(&self, lane: LaneMask) -> bool {
        (*self & lane) != 0
    }

    #[inline]
    fn set(&mut self, lane: LaneMask, enabled: bool) {
        if enabled {
            *self |= lane;
        } else {
            *self &= !lane;
        }
    }

    #[inline]
    fn overlaps(self, other: Self) -> bool {
        (self & other) != 0
    }
}

/// Registry that assigns stable bit positions to named lanes.
#[derive(Debug, Clone, Default)]
pub struct LaneRegistry {
    names: Vec<String>,
    by_name: HashMap<String, u8>,
}

impl LaneRegistry {
    /// Register a lane name and return its bitmask.
    pub fn register_name(&mut self, name: impl AsRef<str>) -> Result<LaneMask, BehaviorError> {
        let canonical = canonical_lane_name(name.as_ref())?;
        if let Some(bit) = self.by_name.get(&canonical).copied() {
            return Ok(lane_bit(bit));
        }

        let Some(bit) = self.next_bit() else {
            return Err(BehaviorError::LaneRegistryFull { name: canonical });
        };

        self.by_name.insert(canonical.clone(), bit);
        self.names.push(canonical);
        Ok(lane_bit(bit))
    }

    /// Register a typed lane label.
    pub fn register_label<L: LaneLabel>(&mut self, label: L) -> Result<LaneMask, BehaviorError> {
        self.register_name(label.name())
    }

    /// Register multiple lane names and return the combined mask.
    pub fn mask_from_names<I, S>(&mut self, names: I) -> Result<LaneMask, BehaviorError>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut mask = 0;
        for name in names {
            mask |= self.register_name(name)?;
        }
        Ok(mask)
    }

    /// Register multiple typed lane labels and return the combined mask.
    pub fn mask_from_labels<I, L>(&mut self, labels: I) -> Result<LaneMask, BehaviorError>
    where
        I: IntoIterator<Item = L>,
        L: LaneLabel,
    {
        let mut mask = 0;
        for label in labels {
            mask |= self.register_label(label)?;
        }
        Ok(mask)
    }

    /// Parse a lane mask from a string such as `translate | rotate`.
    pub fn mask_from_str(&mut self, value: &str) -> Result<LaneMask, BehaviorError> {
        let mut mask = 0;

        for token in value.split(|ch| matches!(ch, '|' | ',')) {
            let name = token.trim();
            if name.is_empty() {
                continue;
            }
            mask |= self.register_name(name)?;
        }

        Ok(mask)
    }

    /// Return the canonical lane names represented by a mask.
    pub fn names_for_mask(&self, mask: LaneMask) -> Vec<&str> {
        let mut names = Vec::new();
        for (index, name) in self.names.iter().enumerate() {
            let bit = lane_bit(index as u8);
            if mask.has(bit) {
                names.push(name.as_str());
            }
        }
        names
    }

    /// Format a lane mask as `lane_a | lane_b`.
    pub fn mask_to_string(&self, mask: LaneMask) -> String {
        self.names_for_mask(mask).join(" | ")
    }

    /// Look up a lane's bitmask if it has already been registered.
    pub fn mask_of(&self, name: &str) -> Option<LaneMask> {
        self.by_name.get(name.trim()).copied().map(lane_bit)
    }

    /// Return the number of registered lanes.
    pub fn len(&self) -> usize {
        self.names.len()
    }

    /// Return whether any lanes have been registered.
    pub fn is_empty(&self) -> bool {
        self.names.is_empty()
    }

    fn next_bit(&self) -> Option<u8> {
        (self.names.len() < 64).then_some(self.names.len() as u8)
    }
}

#[inline]
fn canonical_lane_name(name: &str) -> Result<String, BehaviorError> {
    let canonical = name.trim();
    if canonical.is_empty() {
        return Err(BehaviorError::InvalidLaneName {
            name: name.to_string(),
        });
    }
    Ok(canonical.to_string())
}

#[inline]
fn lane_bit(bit: u8) -> LaneMask {
    debug_assert!(bit < 64, "lane bit must be in the range 0..64");
    1u64.checked_shl(bit as u32)
        .expect("lane bit must be in the range 0..64")
}
