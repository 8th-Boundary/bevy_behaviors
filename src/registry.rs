use bevy_ecs::prelude::Resource;
use bevy_ecs::world::EntityRef;
use bevy_ecs::world::EntityWorldMut;
use smallvec::SmallVec;
use std::collections::HashMap;

use crate::erased::RuntimeBehavior;
use crate::error::BehaviorError;
use crate::id::BehaviorId;
use crate::lane::{LaneMask, LaneMaskExt, LaneRegistry};
use crate::{Behavior, BehaviorStatus, RuntimePhase};

/// Static metadata for one registered behavior type.
#[derive(Clone, Copy, Debug)]
pub struct BehaviorMeta {
    pub id: BehaviorId,
    pub kind_name: &'static str,
    pub lane_names: &'static [&'static str],
    pub lanes: LaneMask,

    pub insert_from_serialized:
        for<'w> fn(&'w mut EntityWorldMut<'w>, &[u8]) -> Result<(), BehaviorError>,
    pub apply_runtime: for<'w> fn(EntityWorldMut<'w>, RuntimeBehavior) -> Result<(), BehaviorError>,
    pub compile_from_serialized: fn(&[u8]) -> Result<RuntimeBehavior, BehaviorError>,
    pub serialize_runtime: fn(&RuntimeBehavior) -> Result<Vec<u8>, BehaviorError>,
    pub read_status: for<'w> fn(EntityRef<'w>) -> Option<BehaviorStatus>,
}

impl PartialEq for BehaviorMeta {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
            && self.kind_name == other.kind_name
            && self.lane_names == other.lane_names
            && self.lanes == other.lanes
            && std::ptr::fn_addr_eq(self.insert_from_serialized, other.insert_from_serialized)
            && std::ptr::fn_addr_eq(self.apply_runtime, other.apply_runtime)
            && std::ptr::fn_addr_eq(self.compile_from_serialized, other.compile_from_serialized)
            && std::ptr::fn_addr_eq(self.serialize_runtime, other.serialize_runtime)
            && std::ptr::fn_addr_eq(self.read_status, other.read_status)
    }
}

impl Eq for BehaviorMeta {}

impl BehaviorMeta {
    pub fn for_type<T>() -> Result<Self, BehaviorError>
    where
        T: Behavior,
    {
        let id = T::id();
        let kind_name = T::KIND_NAME.trim();
        if kind_name.is_empty() {
            return Err(BehaviorError::InvalidKindName {
                name: T::KIND_NAME.to_string(),
            });
        }

        Ok(Self {
            id,
            kind_name,
            lane_names: T::LANE_NAMES,
            lanes: 0,
            insert_from_serialized: insert_from_serialized::<T>,
            apply_runtime: apply_runtime::<T>,
            compile_from_serialized: compile_from_serialized::<T>,
            serialize_runtime: serialize_runtime::<T>,
            read_status: read_status::<T>,
        })
    }
}

/// Read-only metadata registry for behavior types.
#[derive(Resource, Debug, Clone, Default)]
pub struct BehaviorRegistry {
    pub by_id: HashMap<BehaviorId, BehaviorMeta>,
    by_name: HashMap<&'static str, BehaviorId>,
    pub lanes: LaneRegistry,
}

impl BehaviorRegistry {
    pub fn register<T>(&mut self) -> Result<BehaviorId, BehaviorError>
    where
        T: Behavior,
    {
        let mut meta = BehaviorMeta::for_type::<T>()?;
        meta.lanes = self
            .lanes
            .mask_from_names(meta.lane_names.iter().copied())?;
        self.register_meta(meta)
    }

    pub fn register_meta(&mut self, mut meta: BehaviorMeta) -> Result<BehaviorId, BehaviorError> {
        if meta.lanes == 0 && !meta.lane_names.is_empty() {
            meta.lanes = self
                .lanes
                .mask_from_names(meta.lane_names.iter().copied())?;
        }

        match (
            self.by_id.get(&meta.id).copied(),
            self.by_name.get(meta.kind_name).copied(),
        ) {
            (Some(existing), Some(existing_id)) => {
                if existing_id != meta.id || existing != meta {
                    return Err(BehaviorError::DuplicateBehaviorId {
                        id: meta.id,
                        existing: existing.kind_name,
                        requested: meta.kind_name,
                    });
                }
                Ok(meta.id)
            }
            (Some(existing), None) => {
                if existing != meta {
                    return Err(BehaviorError::DuplicateBehaviorId {
                        id: meta.id,
                        existing: existing.kind_name,
                        requested: meta.kind_name,
                    });
                }
                self.by_name.insert(meta.kind_name, meta.id);
                Ok(meta.id)
            }
            (None, Some(existing_id)) => {
                if existing_id != meta.id {
                    return Err(BehaviorError::DuplicateBehaviorId {
                        id: meta.id,
                        existing: self
                            .by_id
                            .get(&existing_id)
                            .map(|existing| existing.kind_name)
                            .unwrap_or("<unknown>"),
                        requested: meta.kind_name,
                    });
                }
                self.by_id.insert(meta.id, meta);
                Ok(meta.id)
            }
            (None, None) => {
                self.by_id.insert(meta.id, meta);
                self.by_name.insert(meta.kind_name, meta.id);
                Ok(meta.id)
            }
        }
    }

    pub fn meta(&self, id: BehaviorId) -> Option<&BehaviorMeta> {
        self.by_id.get(&id)
    }

    pub fn contains(&self, id: BehaviorId) -> bool {
        self.by_id.contains_key(&id)
    }

    pub fn id_of(&self, kind_name: &str) -> Option<BehaviorId> {
        self.by_name.get(kind_name).copied()
    }

    pub fn register_lane_name(&mut self, name: impl AsRef<str>) -> Result<LaneMask, BehaviorError> {
        self.lanes.register_name(name)
    }

    pub fn register_lane_label<L>(&mut self, label: L) -> Result<LaneMask, BehaviorError>
    where
        L: crate::lane::LaneLabel,
    {
        self.lanes.register_label(label)
    }

    pub fn lanes_from_str(&mut self, value: &str) -> Result<LaneMask, BehaviorError> {
        self.lanes.mask_from_str(value)
    }

    pub fn lanes_to_string(&self, mask: LaneMask) -> String {
        self.lanes.mask_to_string(mask)
    }

    pub fn ensure_meta(&self, meta: &BehaviorMeta) -> Result<(), BehaviorError> {
        let Some(existing) = self.by_id.get(&meta.id).copied() else {
            return Err(BehaviorError::MissingRegistryEntry {
                id: meta.id,
                kind_name: meta.kind_name,
            });
        };

        if existing != *meta {
            return Err(BehaviorError::BehaviorMetaMismatch {
                id: meta.id,
                kind_name: meta.kind_name,
            });
        }

        Ok(())
    }

    pub fn validate_phase(&self, phase: &RuntimePhase) -> Result<(), BehaviorError> {
        self.validate_phase_entries(&phase.entries)
    }

    pub fn validate_phase_entries(&self, entries: &[RuntimeBehavior]) -> Result<(), BehaviorError> {
        let mut seen = SmallVec::<[BehaviorId; 8]>::new();
        let mut used_lanes: LaneMask = 0;
        for entry in entries {
            if seen.iter().any(|seen_id| *seen_id == entry.id) {
                let kind_name = self
                    .by_id
                    .get(&entry.id)
                    .map(|meta| meta.kind_name)
                    .unwrap_or("<behavior>");
                return Err(BehaviorError::duplicate_in_phase(entry.id, kind_name));
            }
            seen.push(entry.id);
            let Some(meta) = self.by_id.get(&entry.id).copied() else {
                return Err(BehaviorError::MissingRegistryEntry {
                    id: entry.id,
                    kind_name: "<behavior>",
                });
            };

            if meta.lane_names != entry.meta.lane_names {
                return Err(BehaviorError::BehaviorMetaMismatch {
                    id: entry.id,
                    kind_name: meta.kind_name,
                });
            }

            if meta.lanes != entry.lanes {
                return Err(BehaviorError::BehaviorMetaMismatch {
                    id: entry.id,
                    kind_name: meta.kind_name,
                });
            }

            if used_lanes.overlaps(entry.lanes) {
                return Err(BehaviorError::BehaviorLaneConflict {
                    id: entry.id,
                    kind_name: meta.kind_name,
                    lanes: self.lanes.mask_to_string(entry.lanes),
                    occupied: self.lanes.mask_to_string(used_lanes),
                });
            }
            used_lanes |= entry.lanes;
        }
        Ok(())
    }
}

fn insert_or_replace<T>(entity: &mut EntityWorldMut<'_>, value: T)
where
    T: Behavior,
{
    entity.insert(value);
}

fn insert_from_serialized<T>(
    entity: &mut EntityWorldMut<'_>,
    bytes: &[u8],
) -> Result<(), BehaviorError>
where
    T: Behavior,
{
    let value: T = bincode::deserialize(bytes)?;
    insert_or_replace(entity, value);
    Ok(())
}

fn apply_runtime<T>(
    mut entity: EntityWorldMut<'_>,
    runtime: RuntimeBehavior,
) -> Result<(), BehaviorError>
where
    T: Behavior,
{
    let mut value = runtime.into_typed::<T>()?;
    value.set_status(BehaviorStatus::Running);
    insert_or_replace(&mut entity, value);
    Ok(())
}

fn compile_from_serialized<T>(bytes: &[u8]) -> Result<RuntimeBehavior, BehaviorError>
where
    T: Behavior,
{
    let value: T = bincode::deserialize(bytes)?;
    RuntimeBehavior::new(value)
}

fn serialize_runtime<T>(runtime: &RuntimeBehavior) -> Result<Vec<u8>, BehaviorError>
where
    T: Behavior,
{
    let value = runtime
        .downcast_ref::<T>()
        .ok_or(BehaviorError::BehaviorTypeMismatch {
            id: runtime.id,
            kind_name: runtime.meta.kind_name,
        })?;
    Ok(bincode::serialize(value)?)
}

fn read_status<T>(entity: EntityRef<'_>) -> Option<BehaviorStatus>
where
    T: Behavior,
{
    entity.get::<T>().map(|value| value.status())
}
