//! The local stack of an end-to-end test: `deploy/local/run.sh` under a Compose project of the
//! test's own, removed when dropped, whatever the outcome. The end-to-end tests include this file.

use std::path::PathBuf;
use std::process::Command;

use anyhow::{Context, Result, ensure};

/// The repository's root: the nearest folder above the test's crate that holds this file.
pub fn root() -> PathBuf {
    let mut folder = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    while !folder.join("deploy/local/run.sh").is_file() && folder.pop() {}
    folder
}

/// The stack of this test, removed when dropped, whatever the outcome.
pub struct Stack {
    name: String,
}

impl Stack {
    /// Starts the stack; what `run.sh up` printed, the operator's credential among it.
    pub fn up() -> Result<(Self, String)> {
        let stack = Self {
            name: format!("xor-e2e-{}", std::process::id()),
        };
        let printed = stack.local("up")?;
        Ok((stack, printed))
    }

    pub fn local(&self, command: &str) -> Result<String> {
        let output = Command::new("sh")
            .arg("deploy/local/run.sh")
            .arg(command)
            .env("XOR_LOCAL_PROJECT", &self.name)
            .current_dir(root())
            .output()?;
        let text = String::from_utf8_lossy(&output.stdout).into_owned();
        let errors = String::from_utf8_lossy(&output.stderr);
        ensure!(
            output.status.success(),
            "run.sh {command} failed: {text}{errors}"
        );
        Ok(text)
    }

    pub fn port(&self, name: &str) -> Result<u16> {
        let ports = self.local("ports")?;
        let line = ports
            .lines()
            .find_map(|line| line.strip_prefix(&format!("{name}=")))
            .context("local:ports did not print the port")?;
        Ok(line.trim().parse()?)
    }

    /// Runs SQL in conductor's database as PostgreSQL's superuser, which bypasses row-level
    /// security.
    pub fn sql(&self, statement: &str) -> Result<String> {
        self.sql_in("postgres", statement)
    }

    /// Runs SQL in `database`, such as `vault`'s, as PostgreSQL's superuser.
    pub fn sql_in(&self, database: &str, statement: &str) -> Result<String> {
        let output = Command::new("docker")
            .args(["exec", &format!("{}-postgres-1", self.name)])
            .args([
                "psql",
                "-U",
                "postgres",
                "-d",
                database,
                "-X",
                "-A",
                "-t",
                "-v",
                "ON_ERROR_STOP=1",
                "-c",
            ])
            .arg(statement)
            .output()?;
        ensure!(
            output.status.success(),
            "psql failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
    }
}

impl Drop for Stack {
    fn drop(&mut self) {
        let _ = self.local("down");
    }
}
