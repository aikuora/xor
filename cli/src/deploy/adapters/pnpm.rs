//! pnpm in the project's folder, its output shown to the builder as it runs. `pnpm install` gets
//! `--config.engine-strict=true`, so pnpm refuses a Node outside the project's `engines.node`; it
//! fetches the pnpm version of `packageManager` on its own.

use std::path::{Path, PathBuf};
use std::process::Stdio;

use tokio::process::Command;

use super::super::ports::{BuildFailure, Builder};

pub struct Pnpm {
    /// The program to run, `pnpm` on the builder's `PATH`.
    program: PathBuf,
}

impl Pnpm {
    pub fn new(program: impl Into<PathBuf>) -> Self {
        Self {
            program: program.into(),
        }
    }

    async fn run(&self, folder: &Path, arguments: &[&str]) -> Result<(), BuildFailure> {
        let status = Command::new(&self.program)
            .args(arguments)
            .current_dir(folder)
            .stdin(Stdio::null())
            .kill_on_drop(true)
            .status()
            .await
            .map_err(|error| BuildFailure(error.to_string()))?;
        if status.success() {
            Ok(())
        } else {
            Err(BuildFailure(status.to_string()))
        }
    }
}

impl Builder for Pnpm {
    async fn available(&self) -> bool {
        Command::new(&self.program)
            .arg("--version")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .await
            .is_ok_and(|status| status.success())
    }

    async fn install(&self, folder: &Path) -> Result<(), BuildFailure> {
        self.run(folder, &["install", "--config.engine-strict=true"])
            .await
    }

    async fn build(&self, folder: &Path) -> Result<(), BuildFailure> {
        self.run(folder, &["exec", "vite", "build"]).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stand-in for pnpm that appends its arguments and the folder it runs in to `calls`
    /// beside it, and fails on `exec`.
    fn stand_in(folder: &Path) -> PathBuf {
        let path = folder.join("pnpm.sh");
        let script = "#!/bin/sh\necho \"$* in $(basename \"$PWD\")\" >> \"$(dirname \"$0\")/calls\"\n[ \"$1\" != exec ]\n";
        std::fs::write(&path, script).unwrap();
        std::process::Command::new("chmod")
            .arg("+x")
            .arg(&path)
            .status()
            .unwrap();
        path
    }

    #[tokio::test]
    async fn pnpm_installs_strictly_in_the_folder_and_a_failure_is_its_status() {
        let folder = std::env::temp_dir().join(format!("xor-cli-pnpm-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let pnpm = Pnpm::new(stand_in(&folder));
        assert!(pnpm.available().await);
        pnpm.install(&folder).await.unwrap();
        let failure = pnpm.build(&folder).await.unwrap_err();
        assert!(failure.0.contains('1'), "{failure}");
        let calls = std::fs::read_to_string(folder.join("calls")).unwrap();
        let name = folder.file_name().unwrap().to_string_lossy();
        assert!(calls.starts_with("--version in "), "{calls}");
        assert_eq!(
            calls.lines().skip(1).collect::<Vec<_>>(),
            [
                format!("install --config.engine-strict=true in {name}"),
                format!("exec vite build in {name}"),
            ]
        );
        std::fs::remove_dir_all(folder).unwrap();
        assert!(!Pnpm::new("/no/such/pnpm").available().await);
    }
}
