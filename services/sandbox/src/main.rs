//! The isolated runner. Its main process runs as root, asks `conductor` which projects have work,
//! with `sandbox`'s key to it, and starts one process per project, `sandbox project <id>`, the same
//! binary, under a user of its own, with only the settings it reads, handing it its project's keys
//! on its standard input: the one that tags its kept components, and its project's own key to
//! `conductor`, which it sends on every call of the work API and which `conductor` takes on no
//! other project's routes. A project process asks for the project's runs while its bounds admit one
//! more, and for its next build: each run's tool runs at once beside the others, in an instance of
//! its own of the WebAssembly component its version's build kept, within its time and memory
//! limits, and each call it makes leaves through `egress` only once `conductor` lets it. It loads
//! each version's component once, from the kept compiled one that key tags, or read from
//! `conductor`, checked against the SHA-256 the run names, compiled and kept. A build, beside the
//! runs, compiles a version's bundle with no network, reads its manifest with nothing granted, and
//! sends the component to `conductor` before its result. It reports each result as it ends, exits
//! once its project has been idle a while with no run in flight and no build under way, and accepts
//! no connection.

mod builds;
mod conductor;
mod config;
mod digest;
mod keys;
mod project;
mod runs;
mod supervisor;

use link::{Authority, Link};

use crate::config::{Config, Supervising};
use crate::keys::{ConductorRoot, Key, ProjectKeys};
use crate::project::{Builds, IDLE_LIMIT, Runs};
use builds::{ComponentReader, ConductorBuilds, NodeCompiler};
use runs::{
    ComponentRuntime, ConductorCalls, ConductorComponents, ConductorWork, EgressGate, Exits, Kept,
    RUN_LIMITS, Running,
};
use supervisor::{ConductorIndex, Lodging, Processes};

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

/// The clients of `conductor` and `egress` a process reaches them with, each built once and shared
/// by everything the process runs, trusting only the installation's authority.
struct Units {
    conductor: Link,
    egress: Link,
}

impl Units {
    /// The clients, `conductor`'s sending `key`, the process's own key to it.
    fn new(config: &Config, key: &str) -> anyhow::Result<Self> {
        let authority = Authority::read(&config.authority)?;
        Ok(Self {
            conductor: Link::internal(&config.conductor_url, &authority)?.with_key(key),
            egress: Link::internal(&config.egress_url, &authority)?,
        })
    }
}

/// The main process: one round per poll, each starting a process for every project with work and
/// none running, each under a user no process had since this start. Its key is drawn anew at each
/// start, and it empties the kept components' folder and the processes' homes before it starts any
/// project process, or refuses to start. It alone holds `sandbox`'s key to `conductor`.
async fn supervise(config: &Config, supervising: Supervising) -> anyhow::Result<()> {
    let Supervising {
        conductor_key,
        homes,
        passed,
    } = supervising;
    for folder in [&config.compiled, &homes] {
        Kept::empty(folder).map_err(|error| {
            anyhow::anyhow!("`{}` could not be emptied: {error}", folder.display())
        })?;
    }
    let root =
        ConductorRoot::new(&conductor_key).ok_or_else(|| anyhow::anyhow!("no key to conductor"))?;
    let lodging = Lodging {
        compiled: config.compiled.clone(),
        homes,
        settings: passed,
    };
    let program = std::env::current_exe()?;
    let mut ports = supervisor::Ports {
        index: ConductorIndex::new(Units::new(config, &conductor_key)?.conductor),
        workers: Processes::new(program, (Key::drawn()?, root), lodging, supervisor::users()),
    };
    loop {
        // An error leaves the work where conductor holds it; the next round asks again.
        let _started = supervisor::supervise(&mut ports).await;
        tokio::time::sleep(config.poll).await;
    }
}

/// The runs of `project`, which is a checked id, its compiled components kept under `key`, asking
/// `conductor` and `egress` through `units`.
fn project_runs(
    config: &Config,
    project: &str,
    key: Key,
    units: &Units,
) -> anyhow::Result<ProjectRuns> {
    let kept = Kept::new(config.compiled.join(project), key);
    let components = ConductorComponents::new(units.conductor.clone(), project);
    let ports = runs::Ports {
        work: ConductorWork::new(units.conductor.clone(), project),
        runtime: ComponentRuntime::new(components, kept, RUN_LIMITS)?,
        exits: Exits {
            calls: ConductorCalls::new(units.conductor.clone(), project),
            egress: EgressGate::new(units.egress.clone()),
        },
    };
    Ok(Running::new(ports, config.parallelism))
}

/// The builds of `project`, which is a checked id, asked of `conductor` through `client`.
fn project_builds(config: Config, project: &str, client: Link) -> anyhow::Result<ProjectBuilds> {
    Ok(builds::Ports {
        builds: ConductorBuilds::new(client, project),
        compiler: NodeCompiler {
            node: config.node,
            script: config.compiler,
            wit: config.wit,
            home: config.home,
            limit: builds::COMPILE_LIMIT,
        },
        reader: ComponentReader::new()?,
    })
}

/// A project process: its runs and builds at once, until both have been idle for `IDLE_LIMIT`. It
/// starts only with its project's keys on its standard input.
async fn work(config: Config, project: &str) -> anyhow::Result<()> {
    anyhow::ensure!(
        protocol::is_uuid(project),
        "`{project}` is not a project id"
    );
    let keys = ProjectKeys::read(std::io::stdin().lock())
        .map_err(|error| anyhow::anyhow!("no project keys on the standard input: {error}"))?;
    let project = project.to_ascii_lowercase();
    let poll = config.poll;
    let bearer = keys.conductor.bearer();
    let units = Units::new(&config, &bearer)?;
    let runs = project_runs(&config, &project, keys.kept, &units)?;
    let builds = project_builds(config, &project, units.conductor)?;
    project::serve(runs, &builds, poll, IDLE_LIMIT).await;
    Ok(())
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let settings = ::config::environment();
    let config = Config::read(&settings)?;
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    match arguments.as_slice() {
        [] => supervise(&config, Supervising::read(&settings)?).await,
        [command, project] if command == "project" => work(config, project).await,
        _ => anyhow::bail!("use `sandbox`, or `sandbox project <id>`"),
    }
}
