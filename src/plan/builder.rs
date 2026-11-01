use smallvec::SmallVec;
use std::sync::Arc;

use crate::behavior::{behavior_runtime_info, BehaviorRuntimeInfo, RuntimeBehavior};
use crate::codec::checked_align_up;
use crate::error::BehaviorError;
use crate::state::PlanState;

use super::{
    BehaviorEntry, Phase, PhaseProgress, PhaseState, Plan, PlanDefinition, PlanFragment,
    RuntimeTable, WideSlotIndex,
};

/// Builder that packs behavior payloads into contiguous plan storage.
pub struct PlanBuilder {
    phases: SmallVec<[Phase; 4]>,
    behaviors: SmallVec<[BehaviorEntry; 16]>,
    runtime: SmallVec<[BehaviorRuntimeInfo; 16]>,
    data: Vec<u8>,
    open_phase_start: Option<usize>,
    max_alignment: usize,
    compact_runtime: bool,
}

impl Default for PlanBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl PlanBuilder {
    /// Construct an empty builder.
    #[inline]
    pub fn new() -> Self {
        Self {
            phases: SmallVec::new(),
            behaviors: SmallVec::new(),
            runtime: SmallVec::new(),
            data: Vec::new(),
            open_phase_start: None,
            max_alignment: 1,
            compact_runtime: false,
        }
    }

    /// Reserve phase metadata capacity.
    #[inline]
    pub fn with_phase_capacity(mut self, n: usize) -> Self {
        self.phases.reserve(n);
        self
    }

    /// Deduplicate per-type runtime operations to reduce unique-plan memory.
    /// This adds an indirection during phase entry and exit.
    pub fn with_compact_runtime(mut self) -> Self {
        self.compact_runtime = true;
        self
    }

    /// Reserve behavior metadata capacity.
    #[inline]
    pub fn with_behavior_capacity(mut self, n: usize) -> Self {
        self.behaviors.reserve(n);
        self.runtime.reserve(n);
        self
    }

    /// Reserve packed payload capacity.
    #[inline]
    pub fn with_data_capacity(mut self, n: usize) -> Self {
        self.data.reserve(n);
        self
    }

    /// Begin a new phase.
    pub fn begin_phase(&mut self) -> Result<&mut Self, BehaviorError> {
        if self.open_phase_start.is_some() {
            return Err(BehaviorError::PhaseAlreadyOpen);
        }

        self.open_phase_start = Some(self.behaviors.len());
        Ok(self)
    }

    /// Bake one behavior into the open phase.
    #[cfg(feature = "semantics")]
    pub fn push_behavior<T>(&mut self, behavior: &T) -> Result<&mut Self, BehaviorError>
    where
        T: crate::Behavior + bevy_semantics::SemanticComponent,
    {
        self.push_behavior_inner(behavior)
    }

    /// Bake one behavior into the open phase.
    #[cfg(not(feature = "semantics"))]
    pub fn push_behavior<T>(&mut self, behavior: &T) -> Result<&mut Self, BehaviorError>
    where
        T: crate::Behavior,
    {
        self.push_behavior_inner(behavior)
    }

    fn push_behavior_inner<T>(&mut self, behavior: &T) -> Result<&mut Self, BehaviorError>
    where
        T: RuntimeBehavior,
    {
        if self.open_phase_start.is_none() {
            return Err(BehaviorError::PhaseNotOpen);
        }

        let phase_start = self.open_phase_start.ok_or(BehaviorError::PhaseNotOpen)?;
        let type_id = core::any::TypeId::of::<T>();
        if self.behaviors[phase_start..]
            .iter()
            .any(|entry| entry.type_id == type_id)
        {
            return Err(BehaviorError::DuplicateBehaviorTypeInPhase {
                type_name: core::any::type_name::<T>(),
            });
        }

        let align = T::ALIGN.max(1);
        self.max_alignment = self.max_alignment.max(align);
        let len = behavior.encode_len();
        let original_data_len = self.data.len();
        let start =
            checked_align_up(self.data.len(), align).ok_or(BehaviorError::ArithmeticOverflow {
                operation: "aligning a behavior payload",
            })?;
        let end = start
            .checked_add(len)
            .ok_or(BehaviorError::PlanTooLarge { len })?;
        let offset =
            u32::try_from(start).map_err(|_| BehaviorError::PlanTooLarge { len: start })?;
        let len_u32 = u32::try_from(len).map_err(|_| BehaviorError::PlanTooLarge { len })?;
        u32::try_from(end).map_err(|_| BehaviorError::PlanTooLarge { len: end })?;

        if start > self.data.len() {
            self.data.resize(start, 0);
        }
        self.data.resize(end, 0);
        if let Err(error) = behavior.encode(&mut self.data[start..end]) {
            self.data.truncate(original_data_len);
            return Err(error);
        }

        self.behaviors.push(BehaviorEntry {
            type_id: core::any::TypeId::of::<T>(),
            #[cfg(feature = "semantics")]
            kind: T::KIND,
            offset,
            len: len_u32,
        });
        self.runtime.push(behavior_runtime_info::<T>());
        Ok(self)
    }

    /// Finish the open phase.
    pub fn end_phase(&mut self) -> Result<&mut Self, BehaviorError> {
        let Some(start) = self.open_phase_start.take() else {
            return Err(BehaviorError::PhaseNotOpen);
        };

        let end = self.behaviors.len();
        let phase_len = end - start;
        if phase_len > u16::MAX as usize {
            return Err(BehaviorError::PhaseTooLarge { len: phase_len });
        }
        let start = u32::try_from(start).map_err(|_| BehaviorError::PlanTooLarge { len: start })?;
        let end = u32::try_from(end).map_err(|_| BehaviorError::PlanTooLarge { len: end })?;
        self.phases.push(Phase { start, end });
        Ok(self)
    }

    /// Append a completed fragment as whole, separate phases.
    pub fn push_fragment(&mut self, fragment: &PlanFragment) -> Result<&mut Self, BehaviorError> {
        if self.open_phase_start.is_some() {
            return Err(BehaviorError::PhaseAlreadyOpen);
        }

        let behavior_base = self.behaviors.len();
        let behavior_base_u32 = u32::try_from(behavior_base)
            .map_err(|_| BehaviorError::PlanTooLarge { len: behavior_base })?;
        let data_base = checked_align_up(self.data.len(), fragment.alignment).ok_or(
            BehaviorError::ArithmeticOverflow {
                operation: "aligning a plan fragment",
            },
        )?;
        let data_end =
            data_base
                .checked_add(fragment.data.len())
                .ok_or(BehaviorError::PlanTooLarge {
                    len: fragment.data.len(),
                })?;
        u32::try_from(data_end).map_err(|_| BehaviorError::PlanTooLarge { len: data_end })?;

        self.phases.reserve(fragment.phases.len());
        self.behaviors.reserve(fragment.behaviors.len());
        self.runtime.reserve(fragment.runtime.len());

        for phase in fragment.phases.iter().copied() {
            let start = phase.start.checked_add(behavior_base_u32).ok_or(
                BehaviorError::ArithmeticOverflow {
                    operation: "offsetting fragment phase start",
                },
            )?;
            let end = phase.end.checked_add(behavior_base_u32).ok_or(
                BehaviorError::ArithmeticOverflow {
                    operation: "offsetting fragment phase end",
                },
            )?;
            self.phases.push(Phase { start, end });
        }

        let data_base_u32 =
            u32::try_from(data_base).map_err(|_| BehaviorError::PlanTooLarge { len: data_base })?;
        for mut entry in fragment.behaviors.iter().copied() {
            entry.offset = entry.offset.checked_add(data_base_u32).ok_or(
                BehaviorError::ArithmeticOverflow {
                    operation: "offsetting fragment behavior payload",
                },
            )?;
            self.behaviors.push(entry);
        }
        self.runtime.extend(fragment.runtime.iter().copied());

        if data_base > self.data.len() {
            self.data.resize(data_base, 0);
        }
        self.data.extend_from_slice(&fragment.data);
        self.max_alignment = self.max_alignment.max(fragment.alignment);
        Ok(self)
    }

    /// Finish any open phase and produce an immutable composable fragment.
    pub fn build_fragment(mut self) -> Result<PlanFragment, BehaviorError> {
        if self.open_phase_start.is_some() {
            self.end_phase()?;
        }

        Ok(PlanFragment {
            phases: Arc::from(self.phases.into_vec()),
            behaviors: Arc::from(self.behaviors.into_vec()),
            data: Arc::from(self.data),
            runtime: Arc::from(self.runtime.into_vec()),
            alignment: self.max_alignment,
        })
    }

    /// Finish any open phase and produce an immutable runtime plan.
    pub fn build(mut self) -> Result<Plan, BehaviorError> {
        if self.open_phase_start.is_some() {
            self.end_phase()?;
        }

        let wide_slots = self.phases.iter().any(|phase| phase.len() > 8).then(|| {
            self.phases
                .iter()
                .map(|phase| {
                    (phase.len() > 8).then(|| {
                        self.behaviors[phase.start as usize..phase.end as usize]
                            .iter()
                            .enumerate()
                            .map(|(slot, entry)| (entry.type_id, slot as u16))
                            .collect()
                    })
                })
                .collect::<Vec<_>>()
        });
        let runtime = if self.compact_runtime {
            let mut operation_types = SmallVec::<[core::any::TypeId; 8]>::new();
            let mut operations = SmallVec::<[BehaviorRuntimeInfo; 8]>::new();
            let mut operation_index = Vec::with_capacity(self.runtime.len());
            let mut wide_types = (self.runtime.len() > 32).then(std::collections::HashMap::new);
            for (entry, operation) in self.behaviors.iter().zip(&self.runtime) {
                let index = if let Some(types) = &mut wide_types {
                    *types.entry(entry.type_id).or_insert_with(|| {
                        let index = operations.len() as u32;
                        operations.push(*operation);
                        index
                    })
                } else if let Some(index) = operation_types
                    .iter()
                    .position(|kind| *kind == entry.type_id)
                {
                    index as u32
                } else {
                    let index = operations.len() as u32;
                    operation_types.push(entry.type_id);
                    operations.push(*operation);
                    index
                };
                operation_index.push(index);
            }
            RuntimeTable::Compact {
                indices: Arc::from(operation_index),
                operations: Arc::from(operations.into_vec()),
            }
        } else {
            RuntimeTable::Direct(Arc::from(self.runtime.into_vec()))
        };
        Ok(Plan {
            state: PlanState::Inactive,
            current: PhaseState::default(),
            progress: PhaseProgress::default(),
            definition: Arc::new(PlanDefinition {
                phases: Arc::from(self.phases.into_vec()),
                behaviors: Arc::from(self.behaviors.into_vec()),
                data: Arc::from(self.data),
                runtime,
                wide_slots: wide_slots.map(|slots| Arc::new(WideSlotIndex(slots))),
            }),
            current_states: SmallVec::new(),
            run_id: None,
            outcome_reported: false,
        })
    }
}

/// Builder dedicated to producing one composable [`PlanFragment`].
#[derive(Default)]
pub struct PlanFragmentBuilder {
    inner: PlanBuilder,
}

impl PlanFragmentBuilder {
    /// Construct an empty fragment builder.
    #[inline]
    pub fn new() -> Self {
        Self::default()
    }

    /// Begin a new phase.
    #[inline]
    pub fn begin_phase(&mut self) -> Result<&mut Self, BehaviorError> {
        self.inner.begin_phase()?;
        Ok(self)
    }

    /// Bake one behavior into the open phase.
    #[cfg(feature = "semantics")]
    pub fn push_behavior<T>(&mut self, behavior: &T) -> Result<&mut Self, BehaviorError>
    where
        T: crate::Behavior + bevy_semantics::SemanticComponent,
    {
        self.inner.push_behavior(behavior)?;
        Ok(self)
    }

    /// Bake one behavior into the open phase.
    #[cfg(not(feature = "semantics"))]
    pub fn push_behavior<T>(&mut self, behavior: &T) -> Result<&mut Self, BehaviorError>
    where
        T: crate::Behavior,
    {
        self.inner.push_behavior(behavior)?;
        Ok(self)
    }

    /// Finish the open phase.
    #[inline]
    pub fn end_phase(&mut self) -> Result<&mut Self, BehaviorError> {
        self.inner.end_phase()?;
        Ok(self)
    }

    /// Produce an immutable composable fragment.
    #[inline]
    pub fn build(self) -> Result<PlanFragment, BehaviorError> {
        self.inner.build_fragment()
    }
}
