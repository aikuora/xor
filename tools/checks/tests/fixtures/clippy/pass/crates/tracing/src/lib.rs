//! Offline stand-in for `tracing`, so the lint configuration resolves without a registry.

pub use tracing_attributes::instrument;

/// Discards an event's text.
pub fn discard(_event: &str) {}

/// Stand-in for `trace`: discards its input.
#[macro_export]
macro_rules! trace {
    ($($argument:tt)*) => {
        $crate::discard(::core::stringify!($($argument)*))
    };
}

/// Stand-in for `debug`: discards its input.
#[macro_export]
macro_rules! debug {
    ($($argument:tt)*) => {
        $crate::discard(::core::stringify!($($argument)*))
    };
}

/// Stand-in for `info`: discards its input.
#[macro_export]
macro_rules! info {
    ($($argument:tt)*) => {
        $crate::discard(::core::stringify!($($argument)*))
    };
}

/// Stand-in for `warn`: discards its input.
#[macro_export]
macro_rules! warn {
    ($($argument:tt)*) => {
        $crate::discard(::core::stringify!($($argument)*))
    };
}

/// Stand-in for `error`: discards its input.
#[macro_export]
macro_rules! error {
    ($($argument:tt)*) => {
        $crate::discard(::core::stringify!($($argument)*))
    };
}

/// Stand-in for `event`: discards its input.
#[macro_export]
macro_rules! event {
    ($($argument:tt)*) => {
        $crate::discard(::core::stringify!($($argument)*))
    };
}

/// Stand-in for `span`: discards its input.
#[macro_export]
macro_rules! span {
    ($($argument:tt)*) => {
        $crate::discard(::core::stringify!($($argument)*))
    };
}

/// Stand-in for `trace_span`: discards its input.
#[macro_export]
macro_rules! trace_span {
    ($($argument:tt)*) => {
        $crate::discard(::core::stringify!($($argument)*))
    };
}

/// Stand-in for `debug_span`: discards its input.
#[macro_export]
macro_rules! debug_span {
    ($($argument:tt)*) => {
        $crate::discard(::core::stringify!($($argument)*))
    };
}

/// Stand-in for `info_span`: discards its input.
#[macro_export]
macro_rules! info_span {
    ($($argument:tt)*) => {
        $crate::discard(::core::stringify!($($argument)*))
    };
}

/// Stand-in for `warn_span`: discards its input.
#[macro_export]
macro_rules! warn_span {
    ($($argument:tt)*) => {
        $crate::discard(::core::stringify!($($argument)*))
    };
}

/// Stand-in for `error_span`: discards its input.
#[macro_export]
macro_rules! error_span {
    ($($argument:tt)*) => {
        $crate::discard(::core::stringify!($($argument)*))
    };
}
