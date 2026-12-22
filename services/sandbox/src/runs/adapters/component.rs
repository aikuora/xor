//! A project's tools as WebAssembly components in Wasmtime: each run's from the component its
//! version's build kept, found by its SHA-256 among the kept compiled files, or read from
//! `conductor` by its version, checked against that SHA-256, compiled and kept; loaded once per
//! process and cached by its SHA-256, so runs of two versions run side by side. Each run goes in a
//! fresh store and instance of its own with no WASI, so a tool reaches no clock, randomness, file,
//! network, environment or other run, only the calls `conductor` lets its run make. Runs go at
//! once, each cut at its own limits: its wall time by a timeout around the whole run, connector
//! calls included, beside an epoch deadline that stops code that never yields, and its memory by
//! its store's limiter. A run that computes yields at each tick of the epoch, so it never holds a
//! thread the runs beside it need. An attempt a call stopped ends there, as that call says.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tokio::sync::OnceCell;
use wasmtime::component::{Component, HasSelf, Linker};
use wasmtime::{Config, Engine, Store, Trap, UpdateDeadline};

use super::super::domain::{
    Ended, MEMORY_LIMIT_REACHED, NO_COMPONENT, OTHER_COMPONENT, RunLimits, TIME_LIMIT_REACHED,
    ToolRun, Tools, Work,
};
use super::super::ports::{CallRoute, ComponentSource, Egress, Exits, PortError, ToolRuntime};
use super::host::{Project, RunHost};
use super::kept::Kept;
use super::limits::Bounded;

/// How often the engine's epoch advances, which is how finely the clock cuts a run that computes.
const TICK: Duration = Duration::from_millis(10);

pub struct ComponentRuntime<S> {
    engine: Engine,
    /// The component placed for a project with no version, when this sandbox has one.
    placed: Option<PathBuf>,
    source: S,
    kept: Kept,
    limits: RunLimits,
    /// The placed component, once loaded.
    compiled: OnceCell<Component>,
    /// Each version's component this process loaded, by its SHA-256.
    loaded: Mutex<HashMap<String, Arc<OnceCell<Component>>>>,
}

impl<S: ComponentSource> ComponentRuntime<S> {
    /// The runtime of a project whose versions' components are read from `source`, and whose
    /// placed component, for a project with no version, is the file `placed`; each compiled once
    /// and kept in `kept`, each run within `limits`. A thread advances the engine's epoch until
    /// the engine is gone.
    pub fn new(
        placed: Option<PathBuf>,
        source: S,
        kept: Kept,
        limits: RunLimits,
    ) -> Result<Self, wasmtime::Error> {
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
            placed,
            source,
            kept,
            limits,
            compiled: OnceCell::new(),
            loaded: Mutex::new(HashMap::new()),
        })
    }

    /// The component `tools` names, loaded on the first run that names it, on a blocking thread
    /// while the runs beside it wait without holding theirs; taken from the cache after.
    async fn component(&self, tools: &Tools) -> Result<Component, PortError> {
        match tools {
            Tools::Placed => self.placed().await,
            Tools::Kept { version, sha256 } => {
                let cell = self.cell(sha256)?;
                cell.get_or_try_init(|| self.read(version, sha256))
                    .await
                    .cloned()
            }
            Tools::Missing => Err(PortError(NO_COMPONENT.to_owned())),
        }
    }

    /// Where the component whose SHA-256 is `sha256` is cached, once loaded.
    fn cell(&self, sha256: &str) -> Result<Arc<OnceCell<Component>>, PortError> {
        let mut loaded = self.loaded.lock().map_err(|_| not_loaded())?;
        Ok(Arc::clone(loaded.entry(sha256.to_owned()).or_default()))
    }

    /// The component placed for a project with no version, from its kept file or compiled.
    async fn placed(&self) -> Result<Component, PortError> {
        let (engine, kept) = (self.engine.clone(), self.kept.clone());
        let load = || async move {
            let Some(file) = self.placed.clone() else {
                return Err(PortError("the project has no version deployed".to_owned()));
            };
            let loaded = tokio::task::spawn_blocking(move || {
                let bytes = std::fs::read(&file)?;
                kept.load(&engine, &bytes)
            });
            match loaded.await {
                Ok(Ok(component)) => Ok(component),
                _ => Err(not_loaded()),
            }
        };
        self.compiled.get_or_try_init(load).await.cloned()
    }

    /// The component of `version`, whose SHA-256 is `sha256`: its kept file, found by that name
    /// with no read of its bytes; otherwise read from `conductor`, and compiled and kept only once
    /// its bytes have that SHA-256, so no run loads another.
    async fn read(&self, version: &str, sha256: &str) -> Result<Component, PortError> {
        let (engine, kept, digest) = (self.engine.clone(), self.kept.clone(), sha256.to_owned());
        let found = tokio::task::spawn_blocking(move || kept.find(&engine, &digest)).await;
        if let Ok(Some(component)) = found {
            return Ok(component);
        }
        let bytes = self.source.component(version).await.map_err(|error| {
            PortError(format!(
                "the run's version's component could not be read: {error}"
            ))
        })?;
        let (engine, kept, digest) = (self.engine.clone(), self.kept.clone(), sha256.to_owned());
        let compiled = tokio::task::spawn_blocking(move || {
            if crate::digest::sha256(&bytes) != digest {
                return Err(PortError(OTHER_COMPONENT.to_owned()));
            }
            kept.compile(&engine, &digest, &bytes)
                .map_err(|_| not_loaded())
        });
        compiled.await.map_err(|_| not_loaded())?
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
            made: 0,
            stopped: None,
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

impl<S: ComponentSource> ToolRuntime for ComponentRuntime<S> {
    async fn run<C: CallRoute, E: Egress>(
        &self,
        work: &Work,
        exits: Exits<C, E>,
    ) -> Result<ToolRun, PortError> {
        let asked = Instant::now();
        let component = self.component(&work.tools).await?;
        let mut linker = Linker::new(&self.engine);
        Project::add_to_linker::<_, HasSelf<_>>(&mut linker, |host| host)
            .map_err(|_| PortError("the project's tools could not be linked".to_owned()))?;
        let mut store = self.store(work, exits);
        let running = async {
            let project = Project::instantiate_async(&mut store, &component, &linker).await?;
            let startup_micros = u64::try_from(asked.elapsed().as_micros()).unwrap_or(u64::MAX);
            let result = project.call_run(&mut store, &work.tool, &work.input).await;
            Ok::<_, wasmtime::Error>((result, startup_micros))
        };
        let (result, startup_micros) = match tokio::time::timeout(self.time_limit(), running).await
        {
            Err(_) => return Err(PortError(TIME_LIMIT_REACHED.to_owned())),
            Ok(Ok(ran)) => ran,
            Ok(Err(error)) => return Err(stopped(&error, store.data().limits.reached)),
        };
        let ended = match (result, store.data().stopped) {
            (Ok(returned), _) => Ended::Returned(returned),
            (Err(_), Some(stop)) => Ended::Stopped(stop),
            (Err(error), None) => return Err(stopped(&error, store.data().limits.reached)),
        };
        Ok(ToolRun {
            ended,
            startup_micros,
        })
    }
}

fn not_loaded() -> PortError {
    PortError("the project's tools could not be loaded".to_owned())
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
