use std::any::Any;
use std::fmt;
use std::sync::Arc;

use bevy_ecs::world::EntityWorldMut;

use crate::error::BehaviorError;
use crate::id::BehaviorId;
use crate::lane::LaneMask;
use crate::registry::BehaviorMeta;
use crate::{Behavior, BehaviorStatus};

pub(crate) trait RuntimeBehaviorValue: Send + Sync + 'static {
    fn clone_box(&self) -> Box<dyn RuntimeBehaviorValue>;
    fn into_any(self: Box<Self>) -> Box<dyn Any>;
    fn as_any(&self) -> &dyn Any;
    fn status(&self) -> BehaviorStatus;
}

impl<T> RuntimeBehaviorValue for T
where
    T: Behavior,
{
    #[inline]
    fn clone_box(&self) -> Box<dyn RuntimeBehaviorValue> {
        Box::new(self.clone())
    }

    #[inline]
    fn into_any(self: Box<Self>) -> Box<dyn Any> {
        self
    }

    #[inline]
    fn as_any(&self) -> &dyn Any {
        self
    }

    #[inline]
    fn status(&self) -> BehaviorStatus {
        Behavior::status(self)
    }
}

/// Runtime-erased behavior snapshot.
pub struct RuntimeBehavior {
    pub id: BehaviorId,
    pub lanes: LaneMask,
    pub meta: BehaviorMeta,
    value: Box<dyn RuntimeBehaviorValue>,
}

impl Clone for RuntimeBehavior {
    fn clone(&self) -> Self {
        Self {
            id: self.id,
            lanes: self.lanes,
            meta: self.meta,
            value: self.value.clone_box(),
        }
    }
}

impl fmt::Debug for RuntimeBehavior {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RuntimeBehavior")
            .field("id", &self.id)
            .field("kind_name", &self.meta.kind_name)
            .field("lane_names", &self.meta.lane_names)
            .field("lanes", &self.lanes)
            .field("status", &self.status())
            .finish()
    }
}

impl RuntimeBehavior {
    pub fn new<T>(value: T) -> Result<Self, BehaviorError>
    where
        T: Behavior,
    {
        let meta = BehaviorMeta::for_type::<T>()?;
        Self::with_meta(meta, value)
    }

    pub fn with_meta<T>(meta: BehaviorMeta, value: T) -> Result<Self, BehaviorError>
    where
        T: Behavior,
    {
        Ok(Self {
            id: meta.id,
            lanes: meta.lanes,
            meta,
            value: Box::new(value),
        })
    }

    pub fn resolve_lanes(
        &mut self,
        registry: &mut crate::BehaviorRegistry,
    ) -> Result<(), BehaviorError> {
        let meta = registry
            .meta(self.id)
            .copied()
            .ok_or(BehaviorError::MissingRegistryEntry {
                id: self.id,
                kind_name: self.meta.kind_name,
            })?;

        if meta.kind_name != self.meta.kind_name || meta.lane_names != self.meta.lane_names {
            return Err(BehaviorError::BehaviorMetaMismatch {
                id: self.id,
                kind_name: self.meta.kind_name,
            });
        }

        self.meta.lanes = meta.lanes;
        self.lanes = meta.lanes;
        Ok(())
    }

    pub(crate) fn downcast_ref<T: 'static>(&self) -> Option<&T> {
        self.value.as_any().downcast_ref::<T>()
    }

    pub fn status(&self) -> BehaviorStatus {
        self.value.status()
    }

    pub fn serialize_bytes(&self) -> Result<Vec<u8>, BehaviorError> {
        (self.meta.serialize_runtime)(self)
    }

    pub fn apply_to_entity<'a>(self, entity: EntityWorldMut<'a>) -> Result<(), BehaviorError> {
        let meta = self.meta;
        (meta.apply_runtime)(entity, self)
    }

    pub fn to_serialized(&self) -> Result<SerializedBehavior, BehaviorError> {
        Ok(SerializedBehavior {
            id: self.id,
            lanes: self.lanes,
            lane_names: self
                .meta
                .lane_names
                .iter()
                .map(|name| (*name).to_string())
                .collect(),
            status: self.status(),
            bytes: Arc::from(self.serialize_bytes()?.into_boxed_slice()),
        })
    }

    pub(crate) fn into_typed<T>(self) -> Result<T, BehaviorError>
    where
        T: 'static,
    {
        let id = self.id;
        let kind_name = self.meta.kind_name;
        let value = self
            .value
            .into_any()
            .downcast::<T>()
            .map_err(|_| BehaviorError::BehaviorTypeMismatch { id, kind_name })?;
        Ok(*value)
    }

    pub fn into_serialized(self) -> Result<SerializedBehavior, BehaviorError> {
        self.to_serialized()
    }
}

/// Cold-path serialized behavior snapshot.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SerializedBehavior {
    pub id: BehaviorId,
    pub lanes: LaneMask,
    pub lane_names: Vec<String>,
    pub status: BehaviorStatus,
    pub bytes: Arc<[u8]>,
}

impl SerializedBehavior {
    pub fn compile(
        self,
        registry: &mut crate::BehaviorRegistry,
    ) -> Result<RuntimeBehavior, BehaviorError> {
        let meta = registry
            .meta(self.id)
            .copied()
            .ok_or(BehaviorError::MissingRegistryEntry {
                id: self.id,
                kind_name: "<serialized behavior>",
            })?;

        let expected_lane_names = self
            .lane_names
            .iter()
            .map(|name| name.as_str())
            .collect::<Vec<_>>();
        if meta.lane_names != expected_lane_names.as_slice() {
            return Err(BehaviorError::BehaviorMetaMismatch {
                id: self.id,
                kind_name: meta.kind_name,
            });
        }

        let mut runtime = (meta.compile_from_serialized)(self.bytes.as_ref())?;
        if runtime.id != meta.id || runtime.meta.kind_name != meta.kind_name {
            return Err(BehaviorError::BehaviorMetaMismatch {
                id: self.id,
                kind_name: meta.kind_name,
            });
        }

        runtime.resolve_lanes(registry)?;

        if runtime.meta != meta {
            return Err(BehaviorError::BehaviorMetaMismatch {
                id: self.id,
                kind_name: meta.kind_name,
            });
        }

        Ok(runtime)
    }

    pub fn to_runtime(
        self,
        registry: &mut crate::BehaviorRegistry,
    ) -> Result<RuntimeBehavior, BehaviorError> {
        self.compile(registry)
    }
}
