//! The isolated runner: it asks `conductor` for its project's next run, runs the tool's
//! WebAssembly component, lets it reach only its run's one call through `egress`, and reports the
//! result. It accepts no connection.

mod conductor;
mod config;
mod runs;

use crate::config::Config;
use runs::{ComponentRuntime, ConductorWork, EgressGate};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let config = Config::read(&::config::environment())?;
    let ports = runs::Ports {
        work: ConductorWork::new(&config.conductor_url, &config.project_id)?,
        runtime: ComponentRuntime::new(config.tools.join(format!("{}.wasm", config.project_id)))?,
        egress: EgressGate::new(&config.egress_url)?,
    };
    loop {
        // An error leaves the run where conductor holds it; the next round asks again.
        if !matches!(runs::run_work(&ports).await, Ok(true)) {
            tokio::time::sleep(config.poll).await;
        }
    }
}
