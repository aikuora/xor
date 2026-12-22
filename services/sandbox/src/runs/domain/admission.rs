//! How many runs a project process holds at once. Each run takes a slot and reserves its whole
//! memory limit up front, so a run admitted is never refused memory because of the runs beside it,
//! and a run that does not fit is not taken: it waits for one to end rather than failing.

use super::RunLimits;

/// The operator's bounds on a project process's runs: how many may be in flight at once, and the
/// memory their limits may reserve together. They always admit at least one run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Parallelism {
    runs: usize,
    memory_bytes: usize,
    run_bytes: usize,
}

/// Why bounds would admit no run at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoRunFits {
    /// Not one run may be in flight.
    NoSlot,
    /// The budget is smaller than one run's memory limit.
    BudgetBelowOneRun,
}

impl Parallelism {
    /// At most `runs` runs within `limits` at once, whose memory limits together stay within
    /// `memory_bytes`.
    ///
    /// # Errors
    ///
    /// When they would admit no run: `runs` is 0, or `memory_bytes` is below one run's memory.
    pub const fn new(
        runs: usize,
        memory_bytes: usize,
        limits: RunLimits,
    ) -> Result<Self, NoRunFits> {
        if runs == 0 {
            return Err(NoRunFits::NoSlot);
        }
        if memory_bytes < limits.memory_bytes {
            return Err(NoRunFits::BudgetBelowOneRun);
        }
        Ok(Self {
            runs,
            memory_bytes,
            run_bytes: limits.memory_bytes,
        })
    }
}

/// The runs a project process has in flight, and the memory they reserve, within its bounds.
#[derive(Debug)]
pub struct Admission {
    bounds: Parallelism,
    in_flight: usize,
    reserved_bytes: usize,
}

impl Admission {
    pub const fn new(bounds: Parallelism) -> Self {
        Self {
            bounds,
            in_flight: 0,
            reserved_bytes: 0,
        }
    }

    /// Takes a slot and reserves one run's whole memory limit, when a slot is free and the limit
    /// fits in what is left of the budget; `false`, taking nothing, otherwise.
    pub const fn admit(&mut self) -> bool {
        let reserved = self.reserved_bytes.saturating_add(self.bounds.run_bytes);
        if self.in_flight >= self.bounds.runs || reserved > self.bounds.memory_bytes {
            return false;
        }
        self.in_flight += 1;
        self.reserved_bytes = reserved;
        true
    }

    /// Frees the slot and the memory of a run that ended; with none in flight, nothing.
    pub const fn release(&mut self) {
        if self.in_flight > 0 {
            self.in_flight -= 1;
            self.reserved_bytes = self.reserved_bytes.saturating_sub(self.bounds.run_bytes);
        }
    }

    /// How many runs are in flight.
    pub const fn in_flight(&self) -> usize {
        self.in_flight
    }
}

#[cfg(test)]
mod tests;
