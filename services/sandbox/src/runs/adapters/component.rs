//! A project's tools as one WebAssembly component in Wasmtime: compiled once and cached, each run
//! in a fresh store with no WASI, so a tool reaches no clock, randomness, file, network or
//! environment, only the calls `conductor` lets its run make. Each run is cut at its limits: its
//! wall time by a timeout around the whole run, connector calls included, beside an epoch deadline
//! that stops code that never yields, and its memory by the store's limiter.

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use wasmtime::component::{Component, HasSelf, Linker};
use wasmtime::{Config, Engine, Store, Trap, UpdateDeadline};

use super::super::domain::{MEMORY_LIMIT_REACHED, RunLimits, TIME_LIMIT_REACHED, ToolRun, Work};
use super::super::ports::{CallRoute, Egress, Exits, PortError, ToolRuntime};
use super::host::{Project, RunHost};
use super::limits::Bounded;

/// How often the engine's epoch advances, which is how finely the clock cuts a run that computes.
const TICK: Duration = Duration::from_millis(10);

pub struct ComponentRuntime {
    engine: Engine,
    file: PathBuf,
    limits: RunLimits,
    compiled: Mutex<Option<Component>>,
}

impl ComponentRuntime {
    /// The runtime of the project whose component is `file`, each run within `limits`. A thread
    /// advances the engine's epoch until the engine is gone.
    pub fn new(file: PathBuf, limits: RunLimits) -> Result<Self, wasmtime::Error> {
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
            limits,
            compiled: Mutex::new(None),
        })
    }

    /// The project's component, compiled on its first run and taken from the cache after.
    fn component(&self) -> Result<Component, PortError> {
        let mut compiled = self
            .compiled
            .lock()
            .map_err(|_| PortError("poisoned".to_owned()))?;
        if let Some(component) = compiled.as_ref() {
            return Ok(component.clone());
        }
        let component = Component::from_file(&self.engine, &self.file)
            .map_err(|_| PortError("the project's tools could not be loaded".to_owned()))?;
        *compiled = Some(component.clone());
        Ok(component)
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
        // Checked at each tick of the epoch, until the clock passes the deadline.
        store.set_epoch_deadline(1);
        store.epoch_deadline_callback(move |_| {
            Ok(if Instant::now() < deadline {
                UpdateDeadline::Continue(1)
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
        let component = self.component()?;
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
