//! The compiler: `ComponentizeJS` on Node, run by `compiler/compile.mjs` in a process of its own for
//! each build, in an empty folder that holds only the bundle, with an environment of only its user's
//! home, as `HOME` and `TMPDIR`, and a time limit. The bundle's code runs while it compiles, inside `ComponentizeJS`'s own WebAssembly
//! sandbox, which has no sockets; the folder and the environment leave it nothing else to read.
//! The compiler runs in a process group of its own, and past the limit the whole group is killed:
//! `ComponentizeJS` runs the bundle's code in a process Node starts, which outlives Node otherwise.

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
    /// The home of the process's own user, its `HOME` and `TMPDIR`: where `ComponentizeJS` keeps
    /// its working files, and Wasmtime, in the wizer it runs the bundle's code in, its cache, which
    /// it finds only through `HOME`, since a user of its own has no entry in the image's users.
    pub home: Option<PathBuf>,
    /// How long a bundle may take to compile; `COMPILE_LIMIT` outside tests.
    pub limit: Duration,
}

impl NodeCompiler {
    async fn run(&self, folder: &Path) -> Result<Vec<u8>, String> {
        let mut command = Command::new(&self.node);
        command
            .arg(&self.script)
            .arg(&self.wit)
            .arg(folder)
            .current_dir(folder)
            .env_clear();
        if let Some(home) = &self.home {
            command.env("HOME", home).env("TMPDIR", home);
        }
        let child = command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .process_group(0)
            .kill_on_drop(true)
            .spawn()
            .map_err(|_| "the compiler could not start".to_owned())?;
        let _group = Group(child.id());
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

/// The compiler's process group, killed whole when dropped, whether the limit passed or Node
/// exited, since a process Node started may outlive it.
struct Group(Option<u32>);

impl Drop for Group {
    fn drop(&mut self) {
        if let Some(leader) = self.0 {
            // std has no call to signal a group, and the image has no `kill` program: the shell's
            // own `kill` sends it.
            // Started without waiting, so no runtime thread waits on it; tokio reaps it.
            let _ = Command::new("/bin/sh")
                .args(["-c", "kill -s KILL -- \"-$1\"", "sh", &leader.to_string()])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn();
        }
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
