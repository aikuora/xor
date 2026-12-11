//! Sample crate that emits telemetry outside the telemetry crate.

/// Records that the system started.
pub fn record_start() {
    tracing::info!("started");
}
