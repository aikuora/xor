//! The isolated runner. Its main process asks `conductor` which projects have work and starts one
//! process per project, `sandbox project <id>`, the same binary. A project process asks for the
//! project's next run or build: a run's tool runs in the project's WebAssembly component within its
//! time and memory limits, and each call it makes leaves through `egress` only once `conductor`
//! lets it; a build compiles a version's bundle with no network and reads its manifest with nothing
//! granted. It reports each result, exits once its project has been idle a while, and accepts no
//! connection.

mod builds;
mod conductor;
mod config;
mod runs;
mod supervisor;

use std::time::{Duration, Instant};

use crate::config::Config;
use builds::{ComponentReader, ConductorBuilds, NodeCompiler};
use runs::{ComponentRuntime, ConductorCalls, ConductorWork, EgressGate, Exits, RUN_LIMITS};
use supervisor::{ConductorIndex, Processes};

/// How long a project process waits for more work before it exits.
const IDLE_LIMIT: Duration = Duration::from_secs(30);

/// The main process: one round per poll, each starting a process for every project with work and
/// none running.
async fn supervise(config: &Config) -> anyhow::Result<()> {
    let mut ports = supervisor::Ports {
        index: ConductorIndex::new(&config.conductor_url)?,
        workers: Processes::new(std::env::current_exe()?),
    };
    loop {
        // An error leaves the work where conductor holds it; the next round asks again.
        let _started = supervisor::supervise(&mut ports).await;
        tokio::time::sleep(config.poll).await;
    }
}

/// A project process: its runs and builds, until it has been idle for `IDLE_LIMIT`.
async fn work(config: Config, project: &str) -> anyhow::Result<()> {
    anyhow::ensure!(
        protocol::is_uuid(project),
        "`{project}` is not a project id"
    );
    let project = project.to_ascii_lowercase();
    let runs = runs::Ports {
        work: ConductorWork::new(&config.conductor_url, &project)?,
        runtime: ComponentRuntime::new(config.tools.join(format!("{project}.wasm")), RUN_LIMITS)?,
        exits: Exits {
            calls: ConductorCalls::new(&config.conductor_url, &project)?,
            egress: EgressGate::new(&config.egress_url)?,
        },
    };
    let builds = builds::Ports {
        builds: ConductorBuilds::new(&config.conductor_url, &project)?,
        compiler: NodeCompiler {
            node: config.node,
            script: config.compiler,
            wit: config.wit,
            limit: builds::COMPILE_LIMIT,
        },
        reader: ComponentReader::new()?,
    };
    let mut busy = Instant::now();
    loop {
        // An error leaves the run or the build where conductor holds it; the next round asks again.
        let ran = matches!(runs::run_work(&runs).await, Ok(true));
        let built = matches!(builds::build_next(&builds).await, Ok(true));
        if ran || built {
            busy = Instant::now();
        } else if busy.elapsed() > IDLE_LIMIT {
            return Ok(());
        } else {
            tokio::time::sleep(config.poll).await;
        }
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let config = Config::read(&::config::environment())?;
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    match arguments.as_slice() {
        [] => supervise(&config).await,
        [command, project] if command == "project" => work(config, project).await,
        _ => anyhow::bail!("use `sandbox`, or `sandbox project <id>`"),
    }
}
