//! The memory a run's store may hold: every linear memory of its component together, since
//! Wasmtime's own limits bound each memory alone and a component may hold several. It remembers
//! whether the run reached the limit, so a run stopped there says so, whatever error the engine
//! raised for it.

use wasmtime::{ResourceLimiter, StoreLimits, StoreLimitsBuilder};

pub struct Bounded {
    limits: StoreLimits,
    /// The bytes every memory of the run holds together, and the most they may.
    memory: usize,
    most_memory: usize,
    pub reached: bool,
}

impl Bounded {
    /// At most `most_memory` bytes, a growth past it trapping the run rather than failing quietly,
    /// so no tool keeps running on a refused allocation.
    pub fn new(most_memory: usize) -> Self {
        Self {
            limits: StoreLimitsBuilder::new()
                .memory_size(most_memory)
                .trap_on_grow_failure(true)
                .build(),
            memory: 0,
            most_memory,
            reached: false,
        }
    }
}

impl ResourceLimiter for Bounded {
    fn memory_growing(
        &mut self,
        current: usize,
        desired: usize,
        maximum: Option<usize>,
    ) -> wasmtime::Result<bool> {
        let grows = self.limits.memory_growing(current, desired, maximum);
        if !matches!(grows, Ok(true)) {
            self.reached = true;
            return grows;
        }
        let total = self.memory.saturating_add(desired.saturating_sub(current));
        if total > self.most_memory {
            self.reached = true;
            return Err(wasmtime::Error::msg("the run's memory past its most"));
        }
        self.memory = total;
        Ok(true)
    }

    fn table_growing(
        &mut self,
        current: usize,
        desired: usize,
        maximum: Option<usize>,
    ) -> wasmtime::Result<bool> {
        self.limits.table_growing(current, desired, maximum)
    }
}
