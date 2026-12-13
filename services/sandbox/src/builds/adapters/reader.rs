//! A component's manifest read twice in Wasmtime with nothing granted, each time in a fresh store:
//! no WASI, a connector import that stops the component, a memory limit and an epoch deadline.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use wasmtime::component::{Component, HasSelf, Linker};
use wasmtime::{Config, Engine, Store, StoreLimitsBuilder, Trap};

use super::super::ports::ManifestReader;
use super::project::{BuildHost, CONNECTOR_REACHED, Project};

/// The most memory a component may use while its manifest is read.
pub const MEMORY_MAX_BYTES: usize = 512 * 1024 * 1024;
/// How often the engine's epoch advances while a component runs.
const TICK: Duration = Duration::from_millis(10);
/// The epochs each read may take: 5 seconds.
const TICKS_PER_READ: u64 = 500;

pub struct ComponentReader {
    config: Config,
}

impl ComponentReader {
    pub fn new() -> Result<Self, wasmtime::Error> {
        let mut config = Config::new();
        config.epoch_interruption(true);
        // An engine is made now once, so a configuration it refuses fails at start.
        Engine::new(&config)?;
        Ok(Self { config })
    }

    /// Reads the manifest twice in an engine of this build's own, whose epoch a thread advances
    /// until both reads end, so no other build's reads share its deadlines.
    fn read_blocking(&self, component: &[u8]) -> Result<[Result<String, String>; 2], String> {
        let engine = Engine::new(&self.config).map_err(|error| error.to_string())?;
        let done = Arc::new(AtomicBool::new(false));
        let ticker = {
            let (engine, done) = (engine.clone(), Arc::clone(&done));
            std::thread::spawn(move || tick(&engine, &done))
        };
        let reads = read_with_deadlines(&engine, component);
        done.store(true, Ordering::Relaxed);
        let _ = ticker.join();
        reads
    }
}

/// Both reads, each in a fresh store and instance, so nothing the first leaves reaches the second.
fn read_with_deadlines(
    engine: &Engine,
    component: &[u8],
) -> Result<[Result<String, String>; 2], String> {
    let component = Component::new(engine, component)
        .map_err(|_| "it is not a WebAssembly component".to_owned())?;
    let mut linker = Linker::new(engine);
    Project::add_to_linker::<_, HasSelf<_>>(&mut linker, |host| host)
        .map_err(|error| error.to_string())?;
    let first = read_once(engine, &component, &linker)?;
    let second = if first.is_ok() {
        read_once(engine, &component, &linker)?
    } else {
        first.clone()
    };
    Ok([first, second])
}

/// One read in a fresh store: the answer, or why the component stopped; `Err` when it never loads.
fn read_once(
    engine: &Engine,
    component: &Component,
    linker: &Linker<BuildHost>,
) -> Result<Result<String, String>, String> {
    let limits = StoreLimitsBuilder::new()
        .memory_size(MEMORY_MAX_BYTES)
        .build();
    let mut store = Store::new(engine, BuildHost { limits });
    store.limiter(|host| &mut host.limits);
    store.set_epoch_deadline(TICKS_PER_READ);
    let project =
        Project::instantiate(&mut store, component, linker).map_err(|error| stopped(&error))?;
    Ok(project
        .call_manifest(&mut store)
        .map_err(|error| stopped(&error)))
}

/// Advances the engine's epoch every tick until `done`.
fn tick(engine: &Engine, done: &AtomicBool) {
    while !done.load(Ordering::Relaxed) {
        std::thread::sleep(TICK);
        engine.increment_epoch();
    }
}

/// Why a component stopped, in words a builder can act on; nothing else of the error leaves.
fn stopped(error: &wasmtime::Error) -> String {
    if error
        .chain()
        .any(|cause| cause.to_string() == CONNECTOR_REACHED)
    {
        return CONNECTOR_REACHED.to_owned();
    }
    match error.downcast_ref::<Trap>() {
        Some(Trap::Interrupt) => "the manifest ran past the build's time limit".to_owned(),
        _ => "the component stopped with an error".to_owned(),
    }
}

impl ManifestReader for ComponentReader {
    async fn read_twice(&self, component: Vec<u8>) -> Result<[Result<String, String>; 2], String> {
        // Compiling and running a component is CPU-bound and synchronous: off the runtime's threads.
        let reader = Self {
            config: self.config.clone(),
        };
        tokio::task::spawn_blocking(move || reader.read_blocking(&component))
            .await
            .map_err(|_| "the build stopped".to_owned())?
    }
}

#[cfg(test)]
mod tests;
