//! Tools as WebAssembly components in Wasmtime: each compiled once and cached, each run in a
//! fresh store with no WASI, so a tool reaches no clock, randomness, file, network or environment,
//! only its run's call.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Instant;

use wasmtime::component::{Component, HasSelf, Linker};
use wasmtime::{Config, Engine, Store};

use super::super::domain::{ToolRun, Work};
use super::super::ports::{Egress, PortError, ToolRuntime};
use super::host::{RunHost, Tool};

pub struct ComponentRuntime {
    engine: Engine,
    tools: PathBuf,
    compiled: Mutex<HashMap<String, Component>>,
}

impl ComponentRuntime {
    pub fn new(tools: PathBuf) -> Result<Self, wasmtime::Error> {
        Ok(Self {
            engine: Engine::new(&Config::new())?,
            tools,
            compiled: Mutex::new(HashMap::new()),
        })
    }

    /// The tool's component, compiled on its first run and taken from the cache after.
    fn component(&self, tool: &str) -> Result<Component, PortError> {
        let failed = |_| PortError("the tool could not be loaded".to_owned());
        let mut compiled = self
            .compiled
            .lock()
            .map_err(|_| PortError("poisoned".to_owned()))?;
        if let Some(component) = compiled.get(tool) {
            return Ok(component.clone());
        }
        let file = self.tools.join(format!("{tool}.wasm"));
        let component = Component::from_file(&self.engine, file).map_err(failed)?;
        compiled.insert(tool.to_owned(), component.clone());
        Ok(component)
    }
}

impl ToolRuntime for ComponentRuntime {
    async fn run<E: Egress>(&self, work: &Work, egress: E) -> Result<ToolRun, PortError> {
        let asked = Instant::now();
        let component = self.component(&work.tool)?;
        let mut linker = Linker::new(&self.engine);
        Tool::add_to_linker::<_, HasSelf<_>>(&mut linker, |host| host).map_err(trapped)?;
        let host = RunHost {
            request: work.request.clone(),
            egress,
        };
        let mut store = Store::new(&self.engine, host);
        let tool = Tool::instantiate_async(&mut store, &component, &linker)
            .await
            .map_err(trapped)?;
        let startup_micros = u64::try_from(asked.elapsed().as_micros()).unwrap_or(u64::MAX);
        let result = tool
            .call_run(&mut store, &work.input)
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
