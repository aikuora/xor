//! The compiler: `ComponentizeJS` on Node, run by `compiler/compile.mjs` in a process of its own for
//! each build, in an empty folder that holds only the bundle, with an empty environment and a time
//! limit. The bundle's code runs while it compiles, inside `ComponentizeJS`'s own WebAssembly
//! sandbox, which has no sockets; the folder and the environment leave it nothing else to read.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use tokio::process::Command;

use super::super::domain::Build;
use super::super::ports::Compiler;

/// How long a bundle may take to compile, its top-level code included.
pub const COMPILE_LIMIT: Duration = Duration::from_secs(120);
/// The most of the compiler's error output a refusal carries, in characters.
const REASON_MAX_CHARS: usize = 2000;
const BUNDLE: &str = "project.js";
const COMPONENT: &str = "project.wasm";

pub struct NodeCompiler {
    /// The Node binary.
    pub node: PathBuf,
    /// `compile.mjs`, beside the `node_modules` that hold `ComponentizeJS`.
    pub script: PathBuf,
    /// The tool interface the component is compiled against.
    pub wit: PathBuf,
    /// How long a bundle may take to compile; `COMPILE_LIMIT` outside tests.
    pub limit: Duration,
}

impl NodeCompiler {
    async fn run(&self, folder: &Path) -> Result<Vec<u8>, String> {
        let child = Command::new(&self.node)
            .arg(&self.script)
            .arg(&self.wit)
            .arg(folder)
            .current_dir(folder)
            .env_clear()
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|_| "the compiler could not start".to_owned())?;
        let output = tokio::time::timeout(self.limit, child.wait_with_output())
            .await
            .map_err(|_| format!("it ran past {} seconds", self.limit.as_secs()))?
            .map_err(|_| "the compiler stopped".to_owned())?;
        if !output.status.success() {
            let errors = String::from_utf8_lossy(&output.stderr);
            return Err(errors.trim().chars().take(REASON_MAX_CHARS).collect());
        }
        tokio::fs::read(folder.join(COMPONENT))
            .await
            .map_err(|_| "the compiler wrote no component".to_owned())
    }
}

impl Compiler for NodeCompiler {
    async fn compile(&self, build: &Build) -> Result<Vec<u8>, String> {
        if !protocol::is_uuid(&build.version_id) {
            return Err("the version's id is not a UUID".to_owned());
        }
        let folder = std::env::temp_dir().join(format!("xor-build-{}", build.version_id));
        let prepared = async {
            tokio::fs::create_dir_all(&folder).await?;
            tokio::fs::write(folder.join(BUNDLE), &build.bundle).await
        };
        let compiled = match prepared.await {
            Ok(()) => self.run(&folder).await,
            Err(_) => Err("the build's folder could not be prepared".to_owned()),
        };
        // A folder left behind holds only this build's own bundle and component, and the next
        // build of the same version starts from an empty one; the build's outcome stands.
        let _removed = tokio::fs::remove_dir_all(&folder).await;
        compiled
    }
}

#[cfg(test)]
mod tests;
