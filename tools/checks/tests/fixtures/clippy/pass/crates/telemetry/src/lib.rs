//! Emits the system's telemetry.

/// Records that the system started.
#[expect(clippy::disallowed_macros, reason = "telemetry emits events")]
pub fn record_start() {
    tracing::info!("started");
}
