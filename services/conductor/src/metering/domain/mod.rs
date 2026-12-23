//! Metering's rules, without I/O: which meters and kinds exist, the quantities a model call's
//! usage, an execution and a run's attempt count, and, in `period`, the period usage is read for
//! and its totals.

mod period;

pub use period::{Period, Total, totals};

use protocol::Usage;

/// What a quantity counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Meter {
    /// A model's tokens, as its provider reported them.
    ModelTokens,
    /// Each tool call and each external call, once.
    Executions,
    /// The time each attempt of a run spent in `sandbox`.
    Compute,
}

impl Meter {
    pub const ALL: [Self; 3] = [Self::ModelTokens, Self::Executions, Self::Compute];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::ModelTokens => "model_tokens",
            Self::Executions => "executions",
            Self::Compute => "compute",
        }
    }
}

/// A kind of a meter, which names its meter. A model's input counts every token the model read,
/// cache reads and writes included, and its output every token it wrote, reasoning included; the
/// other three token kinds are parts of those.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Input,
    Output,
    CacheRead,
    CacheWrite,
    Reasoning,
    /// A tool call, counted when its run first starts.
    ToolCall,
    /// An external call, counted when it is recorded.
    ExternalCall,
    /// Milliseconds of a run's attempt in `sandbox`.
    Milliseconds,
}

impl Kind {
    pub const ALL: [Self; 8] = [
        Self::Input,
        Self::Output,
        Self::CacheRead,
        Self::CacheWrite,
        Self::Reasoning,
        Self::ToolCall,
        Self::ExternalCall,
        Self::Milliseconds,
    ];

    pub fn meter(self) -> Meter {
        match self {
            Self::Input | Self::Output | Self::CacheRead | Self::CacheWrite | Self::Reasoning => {
                Meter::ModelTokens
            }
            Self::ToolCall | Self::ExternalCall => Meter::Executions,
            Self::Milliseconds => Meter::Compute,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Input => "input",
            Self::Output => "output",
            Self::CacheRead => "cache_read",
            Self::CacheWrite => "cache_write",
            Self::Reasoning => "reasoning",
            Self::ToolCall => "tool_call",
            Self::ExternalCall => "external_call",
            Self::Milliseconds => "milliseconds",
        }
    }

    /// The kind named `kind` of the meter named `meter`, if that meter has it.
    pub fn parse(meter: &str, kind: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|each| each.meter().as_str() == meter && each.as_str() == kind)
    }
}

/// What an execution counts once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Execution {
    ToolCall,
    ExternalCall,
}

/// One quantity of one kind, above zero.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Quantity {
    pub kind: Kind,
    pub count: u64,
}

/// The quantities a model call's `usage` counts, one per kind it reports: a kind it does not
/// report, or reports as none, counts nothing, so no quantity is ever a zero standing for one.
pub fn model_tokens(usage: &Usage) -> Vec<Quantity> {
    [
        (Kind::Input, usage.input_tokens),
        (Kind::Output, usage.output_tokens),
        (Kind::CacheRead, usage.cached_input_tokens),
        (Kind::CacheWrite, usage.cache_creation_input_tokens),
        (Kind::Reasoning, usage.reasoning_tokens),
    ]
    .into_iter()
    .filter_map(|(kind, reported)| {
        reported
            .filter(|quantity| *quantity > 0)
            .map(|quantity| Quantity {
                kind,
                count: u64::from(quantity),
            })
    })
    .collect()
}

/// The one quantity `execution` counts.
pub fn execution(execution: Execution) -> Quantity {
    let kind = match execution {
        Execution::ToolCall => Kind::ToolCall,
        Execution::ExternalCall => Kind::ExternalCall,
    };
    Quantity { kind, count: 1 }
}

/// The compute an attempt that spent `run_micros` in `sandbox` counts, in whole milliseconds
/// rounded up, so no attempt that ran counts nothing; none for an attempt that reports no time.
pub fn compute(run_micros: u64) -> Option<Quantity> {
    let milliseconds = run_micros.div_ceil(1000);
    (milliseconds > 0).then_some(Quantity {
        kind: Kind::Milliseconds,
        count: milliseconds,
    })
}

#[cfg(test)]
mod tests;
