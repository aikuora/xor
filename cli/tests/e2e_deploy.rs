//! A deploy end to end: the local stack in Docker, and `xor` signing in, creating a project and
//! deploying the end-to-end project three times: first, unchanged, and with its host changed; then
//! each example in `examples/*/xor` as a project of its own, with the SDK of the same commit.
//! `moon run repo:e2e` runs it; it needs Docker, pnpm, the system's keychain and a few minutes.
//! `xor`'s configuration folder is a scratch folder, and the operator credential `xor login` keeps
//! in the keychain, under the stack's address, new each run, is removed when the test ends, even
//! when it fails, by `xor logout`: the binary that made the entry, which the keychain never asks
//! about.

#[path = "../../deploy/local/stack.rs"]
mod stack;

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use link::Link;
use stack::{Stack, root};

/// The project the deploys build, the walking skeleton's.
const PROJECT_FOLDER: &str = "services/conductor/tests/e2e/add-note";
const WAIT: Duration = Duration::from_secs(120);

/// The first UUID on a line that names the operator's credential, as `conductor install` prints it.
fn operator_credential(printed: &str) -> Option<String> {
    let is_uuid = |word: &&str| {
        word.len() == 36
            && word.char_indices().all(|(index, c)| {
                if [8, 13, 18, 23].contains(&index) {
                    c == '-'
                } else {
                    c.is_ascii_hexdigit()
                }
            })
    };
    printed
        .lines()
        .filter(|line| line.contains("credential"))
        .flat_map(|line| line.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-')))
        .find(is_uuid)
        .map(str::to_owned)
}

/// `xor` run in `folder`, with its configuration folder in `folder/config`: whether it
/// succeeded, and both its streams.
struct Xor {
    folder: PathBuf,
}

impl Xor {
    fn run(&self, arguments: &[&str], input: &str, host: Option<&str>) -> Result<(bool, String)> {
        let mut command = Command::new(env!("CARGO_BIN_EXE_xor"));
        command
            .args(arguments)
            .current_dir(&self.folder)
            .env("XDG_CONFIG_HOME", self.folder.join("config"))
            .env_remove("XOR_PUBLIC_NOTES_HOST")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(host) = host {
            command.env("XOR_PUBLIC_NOTES_HOST", host);
        }
        let mut child = command.spawn()?;
        child
            .stdin
            .take()
            .context("no standard input")?
            .write_all(input.as_bytes())?;
        let output = child.wait_with_output()?;
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        Ok((output.status.success(), text))
    }

    fn deploy(
        &self,
        folder: &Path,
        address: &str,
        project: &str,
        host: Option<&str>,
    ) -> Result<String> {
        let folder = folder
            .to_str()
            .context("the project's folder is not UTF-8")?;
        let arguments = [
            "deploy",
            folder,
            "--platform",
            address,
            "--project",
            project,
        ];
        let (succeeded, text) = self.run(&arguments, "", host)?;
        ensure!(succeeded, "xor deploy failed: {text}");
        Ok(text)
    }
}

/// Removes the operator credential of a platform from the keychain when dropped.
struct SignedIn<'a> {
    xor: &'a Xor,
    address: &'a str,
}

impl Drop for SignedIn<'_> {
    fn drop(&mut self) {
        let _ = self
            .xor
            .run(&["logout", "--operator", self.address], "", None);
    }
}

async fn listening(address: &str) -> Result<()> {
    let platform = Link::new(address)?;
    let started = Instant::now();
    while platform
        .post_json("/", &serde_json::Value::Null)
        .await
        .is_err()
    {
        ensure!(
            started.elapsed() < WAIT,
            "the platform listener never answered"
        );
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    Ok(())
}

/// Creates a project from a folder of its own; the project's id.
fn create_project(xor: &Xor, address: &str, name: &str) -> Result<String> {
    let create = [
        "projects",
        "create",
        name,
        "--oidc",
        "https://oidc.e2e.example",
    ];
    let (created, text) = xor.run(&create, "", None)?;
    ensure!(created, "xor projects create: {text}");
    let file = std::fs::read_to_string(xor.folder.join("xor/.xor/project.json"))?;
    let held: serde_json::Value = serde_json::from_str(&file)?;
    let id = held["projects"][address]
        .as_str()
        .context("project.json holds no id for the platform")?
        .to_owned();
    ensure!(text.contains(&id), "the id was not printed: {text}");
    ensure!(
        text.contains(&format!("{address}/invitations/")),
        "no invitation: {text}"
    );
    Ok(id)
}

fn three_deploys(xor: &Xor, address: &str, project: &str) -> Result<()> {
    let folder = root().join(PROJECT_FOLDER);
    let first = xor.deploy(&folder, address, project, None)?;
    ensure!(
        first.contains("Version 1 runs. 3 changes wait for a tenant admin:")
            && first.contains("connector notes → api.notes.example (credential: bearer)")
            && first.contains("This project has 1 tenant admin"),
        "the first deploy: {first}"
    );
    let unchanged = xor.deploy(&folder, address, project, None)?;
    ensure!(
        unchanged.contains("Version 2 runs. No change waits for a tenant admin."),
        "the unchanged deploy: {unchanged}"
    );
    let moved = xor.deploy(&folder, address, project, Some("api2.notes.example"))?;
    ensure!(
        moved.contains("Version 3 runs. 1 change waits for a tenant admin:")
            && moved.contains("connector notes → api2.notes.example (credential: bearer)"),
        "the deploy that changes the host: {moved}"
    );
    Ok(())
}

/// The examples, each the `xor/` folder of `examples/<name>`, with their names.
fn examples() -> Result<Vec<(String, PathBuf)>> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(root().join("examples"))? {
        let entry = entry?;
        let project = entry.path().join("xor");
        if project.join("package.json").is_file() {
            let name = entry.file_name().to_string_lossy().into_owned();
            found.push((name, project));
        }
    }
    found.sort();
    ensure!(!found.is_empty(), "no example in examples/*/xor");
    Ok(found)
}

/// Each example deploys as a project of its own, and its first version runs.
fn every_example_deploys(xor: &Xor, address: &str) -> Result<()> {
    for (name, folder) in examples()? {
        let project = create_project(xor, address, &name)?;
        let first = xor.deploy(&folder, address, &project, None)?;
        ensure!(
            first.contains("Version 1 runs.") && first.contains("wait for a tenant admin:"),
            "the example {name}: {first}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn projects_are_created_and_deployed() -> Result<()> {
    let (stack, printed) = Stack::up()?;
    let credential = operator_credential(&printed).context("no operator credential printed")?;
    let address = format!("http://127.0.0.1:{}", stack.port("platform")?);
    listening(&address).await?;
    let folder = root().join("target/e2e/deploy");
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(Path::new(&folder))?;
    let xor = Xor { folder };
    let _signed_in = SignedIn {
        xor: &xor,
        address: &address,
    };
    let input = format!("{credential}\n");
    let (signed_in, text) = xor.run(&["login", "--operator", &address], &input, None)?;
    ensure!(signed_in && text.contains(&address), "xor login: {text}");
    let project = create_project(&xor, &address, "notes")?;
    three_deploys(&xor, &address, &project)?;
    let active = stack.sql(&format!(
        "SELECT count(*) FROM version WHERE project_id = '{project}' AND state = 'active'"
    ))?;
    ensure!(active == "3", "{active} versions are active, not 3");
    every_example_deploys(&xor, &address)?;
    let (forgot, text) = xor.run(&["logout", "--operator", &address], "", None)?;
    ensure!(
        forgot && text.contains("Forgot the operator credential"),
        "xor logout: {text}"
    );
    Ok(())
}
