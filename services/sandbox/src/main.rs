//! The isolated runner: it asks `conductor` for its project's next run or build. A run's tool runs
//! in the project's WebAssembly component and reaches only its run's one call through `egress`; a
//! build compiles a version's bundle with no network and reads its manifest with nothing granted.
//! It reports each result and accepts no connection.

mod builds;
mod conductor;
mod config;
mod runs;

use crate::config::Config;
use builds::{ComponentReader, ConductorBuilds, NodeCompiler};
use runs::{ComponentRuntime, ConductorWork, EgressGate};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let config = Config::read(&::config::environment())?;
    let runs = runs::Ports {
        work: ConductorWork::new(&config.conductor_url, &config.project_id)?,
        runtime: ComponentRuntime::new(config.tools.join(format!("{}.wasm", config.project_id)))?,
        egress: EgressGate::new(&config.egress_url)?,
    };
    let builds = builds::Ports {
        builds: ConductorBuilds::new(&config.conductor_url, &config.project_id)?,
        compiler: NodeCompiler {
            node: config.node,
            script: config.compiler,
            wit: config.wit,
            limit: builds::COMPILE_LIMIT,
        },
        reader: ComponentReader::new()?,
    };
    loop {
        // An error leaves the run or the build where conductor holds it; the next round asks again.
        let ran = matches!(runs::run_work(&runs).await, Ok(true));
        let built = matches!(builds::build_next(&builds).await, Ok(true));
        if !ran && !built {
            tokio::time::sleep(config.poll).await;
        }
    }
}
