//! The isolated runner. Its main process asks `conductor` which projects have work and starts one
//! process per project, `sandbox project <id>`, the same binary, handing it its project's key on
//! its standard input. A project process asks for the project's runs while its bounds admit one
//! more, and for its next build: each run's tool runs at once beside the others, in an instance of
//! its own of the WebAssembly component its version's build kept, within its time and memory
//! limits, and each call it makes leaves through `egress` only once `conductor` lets it. It loads
//! each version's component once, from the kept compiled one that key tags, or read from
//! `conductor`, checked against the SHA-256 the run names, compiled and kept. A build, beside the
//! runs, compiles a version's bundle with no network, reads its manifest with nothing granted, and
//! sends the component to `conductor` before its result. It reports each result as it ends, exits
//! once its project has been idle a while with no run in flight and no build under way, and
//! accepts no connection.

mod builds;
mod conductor;
mod config;
mod digest;
mod keys;
mod project;
mod runs;
mod supervisor;

use crate::config::Config;
use crate::keys::Key;
use crate::project::{Builds, IDLE_LIMIT, Runs};
use builds::{ComponentReader, ConductorBuilds, NodeCompiler};
use runs::{
    ComponentRuntime, ConductorCalls, ConductorComponents, ConductorWork, EgressGate, Exits, Kept,
    RUN_LIMITS, Running,
};
use supervisor::{ConductorIndex, Processes};

/// A project's runs, each within `RUN_LIMITS`, as many at once as `config` admits.
type ProjectRuns =
    Running<ConductorWork, ComponentRuntime<ConductorComponents>, ConductorCalls, EgressGate>;
/// A project's builds.
type ProjectBuilds = builds::Ports<ConductorBuilds, NodeCompiler, ComponentReader>;

impl Runs for ProjectRuns {
    async fn take_admitted(&mut self) -> bool {
        matches!(self.take().await, Ok(taken) if taken > 0)
    }

    async fn one_ended(&mut self) {
        self.ended().await;
    }

    fn any_in_flight(&self) -> bool {
        self.in_flight() > 0
    }
}

impl Builds for ProjectBuilds {
    async fn build_next(&self) -> bool {
        matches!(builds::build_next(self).await, Ok(true))
    }
}

/// The main process: one round per poll, each starting a process for every project with work and
/// none running. Its key is drawn anew at each start, and it empties the kept components' folder
/// before it starts any project process, or refuses to start.
async fn supervise(config: &Config) -> anyhow::Result<()> {
    Kept::empty(&config.compiled).map_err(|error| {
        anyhow::anyhow!(
            "`{}` could not be emptied: {error}",
            config.compiled.display()
        )
    })?;
    let mut ports = supervisor::Ports {
        index: ConductorIndex::new(&config.conductor_url)?,
        workers: Processes::new(std::env::current_exe()?, Key::drawn()?),
    };
    loop {
        // An error leaves the work where conductor holds it; the next round asks again.
        let _started = supervisor::supervise(&mut ports).await;
        tokio::time::sleep(config.poll).await;
    }
}

/// The runs of `project`, which is a checked id, its compiled components kept under `key`.
fn project_runs(config: &Config, project: &str, key: Key) -> anyhow::Result<ProjectRuns> {
    let kept = Kept::new(config.compiled.join(project), key);
    let placed = (config.tools.as_ref()).map(|tools| tools.join(format!("{project}.wasm")));
    let components = ConductorComponents::new(&config.conductor_url, project)?;
    let ports = runs::Ports {
        work: ConductorWork::new(&config.conductor_url, project)?,
        runtime: ComponentRuntime::new(placed, components, kept, RUN_LIMITS)?,
        exits: Exits {
            calls: ConductorCalls::new(&config.conductor_url, project)?,
            egress: EgressGate::new(&config.egress_url)?,
        },
    };
    Ok(Running::new(ports, config.parallelism))
}

/// The builds of `project`, which is a checked id.
fn project_builds(config: Config, project: &str) -> anyhow::Result<ProjectBuilds> {
    Ok(builds::Ports {
        builds: ConductorBuilds::new(&config.conductor_url, project)?,
        compiler: NodeCompiler {
            node: config.node,
            script: config.compiler,
            wit: config.wit,
            limit: builds::COMPILE_LIMIT,
        },
        reader: ComponentReader::new()?,
    })
}

/// A project process: its runs and builds at once, until both have been idle for `IDLE_LIMIT`. It
/// starts only with its project's key on its standard input.
async fn work(config: Config, project: &str) -> anyhow::Result<()> {
    anyhow::ensure!(
        protocol::is_uuid(project),
        "`{project}` is not a project id"
    );
    let key = Key::read(std::io::stdin().lock())
        .map_err(|error| anyhow::anyhow!("no project key on the standard input: {error}"))?;
    let project = project.to_ascii_lowercase();
    let poll = config.poll;
    let runs = project_runs(&config, &project, key)?;
    let builds = project_builds(config, &project)?;
    project::serve(runs, &builds, poll, IDLE_LIMIT).await;
    Ok(())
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
