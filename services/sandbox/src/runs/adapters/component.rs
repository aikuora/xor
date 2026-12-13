//! A project's tools as one WebAssembly component in Wasmtime: compiled once and cached, each run
//! in a fresh store with no WASI, so a tool reaches no clock, randomness, file, network or
//! environment, only its run's call.

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Instant;

use wasmtime::component::{Component, HasSelf, Linker};
use wasmtime::{Config, Engine, Store};

use super::super::domain::{ToolRun, Work};
use super::super::ports::{Egress, PortError, ToolRuntime};
use super::host::{Project, RunHost};

pub struct ComponentRuntime {
    engine: Engine,
    file: PathBuf,
    compiled: Mutex<Option<Component>>,
}

impl ComponentRuntime {
    /// The runtime of the project whose component is `file`.
    pub fn new(file: PathBuf) -> Result<Self, wasmtime::Error> {
        Ok(Self {
            engine: Engine::new(&Config::new())?,
            file,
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
}

impl ToolRuntime for ComponentRuntime {
    async fn run<E: Egress>(&self, work: &Work, egress: E) -> Result<ToolRun, PortError> {
        let asked = Instant::now();
        let component = self.component()?;
        let mut linker = Linker::new(&self.engine);
        Project::add_to_linker::<_, HasSelf<_>>(&mut linker, |host| host).map_err(trapped)?;
        let host = RunHost {
            request: work.request.clone(),
            egress,
        };
        let mut store = Store::new(&self.engine, host);
        let project = Project::instantiate_async(&mut store, &component, &linker)
            .await
            .map_err(trapped)?;
        let startup_micros = u64::try_from(asked.elapsed().as_micros()).unwrap_or(u64::MAX);
        let result = project
            .call_run(&mut store, &work.tool, &work.input)
            .await
            .map_err(trapped)?;
        Ok(ToolRun {
            result,
            startup_micros,
        })
    }
}

fn trapped(_: wasmtime::Error) -> PortError {
    PortError("the tool stopped with an error".to_owned())
}
