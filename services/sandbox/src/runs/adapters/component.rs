//! A project's tools as one WebAssembly component in Wasmtime: loaded once per process, from the
//! project's kept compiled component or compiled and kept, and cached; each run in a fresh store
//! and instance of its own with no WASI, so a tool reaches no clock, randomness,
//! file, network, environment or other run, only the calls `conductor` lets its run make. Runs go
//! at once, each cut at its own limits: its wall time by a timeout around the whole run, connector
//! calls included, beside an epoch deadline that stops code that never yields, and its memory by
//! its store's limiter. A run that computes yields at each tick of the epoch, so it never holds a
//! thread the runs beside it need.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use tokio::sync::OnceCell;
use wasmtime::component::{Component, HasSelf, Linker};
use wasmtime::{Config, Engine, Store, Trap, UpdateDeadline};

use super::super::domain::{MEMORY_LIMIT_REACHED, RunLimits, TIME_LIMIT_REACHED, ToolRun, Work};
use super::super::ports::{CallRoute, Egress, Exits, PortError, ToolRuntime};
use super::host::{Project, RunHost};
use super::kept::Kept;
use super::limits::Bounded;

/// How often the engine's epoch advances, which is how finely the clock cuts a run that computes.
const TICK: Duration = Duration::from_millis(10);

pub struct ComponentRuntime {
    engine: Engine,
    file: PathBuf,
    kept: Kept,
    limits: RunLimits,
    compiled: OnceCell<Component>,
}

impl ComponentRuntime {
    /// The runtime of the project whose component is `file`, compiled once and kept in `kept`,
    /// each run within `limits`. A thread advances the engine's epoch until the engine is gone.
    pub fn new(file: PathBuf, kept: Kept, limits: RunLimits) -> Result<Self, wasmtime::Error> {
        let mut config = Config::new();
        config.epoch_interruption(true);
        let engine = Engine::new(&config)?;
        let weak = engine.weak();
        std::thread::spawn(move || {
            while let Some(engine) = weak.upgrade() {
                engine.increment_epoch();
                drop(engine);
                std::thread::sleep(TICK);
            }
        });
        Ok(Self {
            engine,
            file,
            kept,
            limits,
            compiled: OnceCell::new(),
        })
    }

    /// The project's component, loaded on its first run, from its kept file or compiled, on a
    /// blocking thread while the runs beside it wait without holding theirs; taken from the cache
    /// after.
    async fn component(&self) -> Result<Component, PortError> {
        let (engine, file, kept) = (self.engine.clone(), self.file.clone(), self.kept.clone());
        let load = || async move {
            let loaded = tokio::task::spawn_blocking(move || {
                let bytes = std::fs::read(&file)?;
                kept.load(&engine, &bytes)
            });
            match loaded.await {
                Ok(Ok(component)) => Ok(component),
                _ => Err(PortError(
                    "the project's tools could not be loaded".to_owned(),
                )),
            }
        };
        self.compiled.get_or_try_init(load).await.cloned()
    }

    fn time_limit(&self) -> Duration {
        Duration::from_millis(self.limits.time_millis)
    }

    /// A fresh store for one run of `work`, within this runtime's limits from now.
    fn store<C: CallRoute, E: Egress>(
        &self,
        work: &Work,
        exits: Exits<C, E>,
    ) -> Store<RunHost<C, E>> {
        let host = RunHost {
            run_id: work.run_id.clone(),
            sent: 0,
            exits,
            limits: Bounded::new(self.limits.memory_bytes),
        };
        let mut store = Store::new(&self.engine, host);
        store.limiter(|host| &mut host.limits);
        let deadline = Instant::now() + self.time_limit();
        // Checked at each tick of the epoch, until the clock passes the deadline; each tick yields
        // to tokio's scheduler, which a future that wakes itself would not reach.
        store.set_epoch_deadline(1);
        store.epoch_deadline_callback(move |_| {
            Ok(if Instant::now() < deadline {
                UpdateDeadline::YieldCustom(1, Box::pin(tokio::task::yield_now()))
            } else {
                UpdateDeadline::Interrupt
            })
        });
        store
    }
}

impl ToolRuntime for ComponentRuntime {
    async fn run<C: CallRoute, E: Egress>(
        &self,
        work: &Work,
        exits: Exits<C, E>,
    ) -> Result<ToolRun, PortError> {
        let asked = Instant::now();
        let component = self.component().await?;
        let mut linker = Linker::new(&self.engine);
        Project::add_to_linker::<_, HasSelf<_>>(&mut linker, |host| host)
            .map_err(|_| PortError("the project's tools could not be linked".to_owned()))?;
        let mut store = self.store(work, exits);
        let running = async {
            let project = Project::instantiate_async(&mut store, &component, &linker).await?;
            let startup_micros = u64::try_from(asked.elapsed().as_micros()).unwrap_or(u64::MAX);
            let result = project
                .call_run(&mut store, &work.tool, &work.input)
                .await?;
            Ok::<_, wasmtime::Error>(ToolRun {
                result,
                startup_micros,
            })
        };
        match tokio::time::timeout(self.time_limit(), running).await {
            Err(_) => Err(PortError(TIME_LIMIT_REACHED.to_owned())),
            Ok(Ok(run)) => Ok(run),
            Ok(Err(error)) => Err(stopped(&error, store.data().limits.reached)),
        }
    }
}

/// Why a run stopped with `error`, in words a builder can act on; nothing else of the error leaves.
/// The store is interrupted only once its deadline passed.
fn stopped(error: &wasmtime::Error, memory_reached: bool) -> PortError {
    let reason = if matches!(error.downcast_ref::<Trap>(), Some(Trap::Interrupt)) {
        TIME_LIMIT_REACHED
    } else if memory_reached {
        MEMORY_LIMIT_REACHED
    } else {
        "the tool stopped with an error"
    };
    PortError(reason.to_owned())
}

#[cfg(test)]
mod tests;
