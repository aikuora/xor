//! A deploy end to end: the local stack in Docker, and `xor` signing in, creating a project with
//! its OIDC client secret on standard input, stored sealed in `vault`, and deploying the end-to-end
//! project three times: first, unchanged, and with its host changed, each version active with the
//! component its build kept, and reads that it has no agent session yet; then each example in
//! `examples/*/xor` as a project of its own, with the SDK of the same commit.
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

/// The project the deploys build, whose connector's host its build reads.
const PROJECT_FOLDER: &str = "cli/tests/deployed";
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

/// The OIDC provider every project of the test trusts, and the platform's client id there; no
/// sign-in reaches it, so it needs no address that answers.
const ISSUER: &str = "https://oidc.e2e.example";
const CLIENT_ID: &str = "xor-e2e";

/// A client secret made for this run, which only `vault` may hold, and only sealed.
fn client_secret() -> String {
    format!("e2e-client-secret-{}", std::process::id())
}

/// Creates a project from a folder of its own, with its client secret on standard input; the
/// project's id.
fn create_project(xor: &Xor, address: &str, name: &str) -> Result<String> {
    let create = [
        "projects",
        "create",
        name,
        "--oidc",
        ISSUER,
        "--client-id",
        CLIENT_ID,
    ];
    let (created, text) = xor.run(&create, &format!("{}\n", client_secret()), None)?;
    ensure!(created, "xor projects create: {text}");
    ensure!(
        !text.contains(&client_secret()),
        "the client secret was printed: {text}"
    );
    let file = std::fs::read_to_string(xor.folder.join("xor/.xor/project.json"))?;
    let held: serde_json::Value = serde_json::from_str(&file)?;
    let id = held["projects"][address]
        .as_str()
        .context("project.json holds no id for the platform")?
        .to_owned();
    ensure!(text.contains(&id), "the id was not printed: {text}");
    let invitation = text
        .lines()
        .skip_while(|line| !line.contains("this invitation"))
        .nth(1)
        .map_or("", str::trim);
    ensure!(protocol::is_uuid(invitation), "no invitation: {text}");
    Ok(id)
}

/// The project's client secret is stored, sealed: `conductor` marks it stored once `vault` took
/// it, `vault` holds one sealed entry for the issuer, and the secret is in neither database.
fn client_secret_stored(stack: &Stack, project: &str) -> Result<()> {
    let marked = stack.sql(&format!(
        "SELECT client_id || ' ' || client_secret_stored FROM trusted_provider \
         WHERE project_id = '{project}' AND issuer = '{ISSUER}'"
    ))?;
    ensure!(
        marked == format!("{CLIENT_ID} true"),
        "conductor's provider: {marked:?}"
    );
    let sealed = stack.sql_in(
        "vault",
        &format!(
            "SELECT count(*) FROM sealed_credential WHERE project_id = '{project}' \
             AND purpose = 'oidc-client' AND name = '{ISSUER}'"
        ),
    )?;
    ensure!(
        sealed == "1",
        "{sealed} sealed client secrets in vault, not 1"
    );
    let secret = client_secret();
    for (database, rows) in [
        (
            "postgres",
            "SELECT row_to_json(p)::text FROM trusted_provider p",
        ),
        (
            "vault",
            "SELECT row_to_json(s)::text FROM sealed_credential s",
        ),
    ] {
        let held = stack.sql_in(database, rows)?;
        ensure!(
            !held.contains(&secret),
            "{database} holds the client secret in clear"
        );
    }
    Ok(())
}

/// Approves version 1's changes as a project admin would through the governance API, by writing,
/// as the superuser, the Grant that approval writes: approving takes a project admin's sign-in at
/// an OIDC provider, which this stack does not run.
fn first_version_approved(stack: &Stack, project: &str) -> Result<()> {
    stack.sql(&format!(
        "INSERT INTO tool_grant (project_id, tool, connector, endpoint, method, path, effect, \
         version_id, manifest_hash, host, credential, facts, approved_at) \
         SELECT project_id, 'add_note', 'notes', 'create', 'POST', '/notes', 'write', id, \
         manifest_hash, 'api.notes.example', 'bearer', '{{\"text\": \"body\"}}', now() \
         FROM version WHERE project_id = '{project}' AND number = 1"
    ))?;
    Ok(())
}

fn three_deploys(xor: &Xor, stack: &Stack, address: &str, project: &str) -> Result<()> {
    let folder = root().join(PROJECT_FOLDER);
    let first = xor.deploy(&folder, address, project, None)?;
    ensure!(
        first.contains("Version 1 runs. 3 changes wait for a project admin:")
            && first.contains("connector notes → api.notes.example (credential: bearer)")
            && first.contains("This project has 1 project admin"),
        "the first deploy: {first}"
    );
    first_version_approved(stack, project)?;
    let unchanged = xor.deploy(&folder, address, project, None)?;
    ensure!(
        unchanged.contains("Version 2 runs. No change waits for a project admin."),
        "the unchanged deploy: {unchanged}"
    );
    let moved = xor.deploy(&folder, address, project, Some("api2.notes.example"))?;
    ensure!(
        moved.contains("Version 3 runs. 1 change waits for a project admin:")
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
            first.contains("Version 1 runs.") && first.contains("wait for a project admin:"),
            "the example {name}: {first}"
        );
    }
    Ok(())
}

/// A project no app has talked to has no session, and a session it does not have has no trace.
fn no_session_yet(xor: &Xor, address: &str, project: &str) -> Result<()> {
    let chosen = ["--platform", address, "--project", project];
    let (listed, text) = xor.run(&[&["sessions"][..], &chosen].concat(), "", None)?;
    ensure!(
        listed && text == format!("Project {project} has no session yet.\n"),
        "xor sessions: {text}"
    );
    let unknown = "2c9d4e1f-7a3b-4c5d-8e6f-1a2b3c4d5e6f";
    let (traced, text) = xor.run(&[&["trace", unknown][..], &chosen].concat(), "", None)?;
    ensure!(
        !traced && text.contains("the platform refused (404)"),
        "xor trace: {text}"
    );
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
    client_secret_stored(&stack, &project)?;
    three_deploys(&xor, &stack, &address, &project)?;
    let active = stack.sql(&format!(
        "SELECT count(*) FROM version JOIN version_artifact artifact          ON (artifact.project_id, artifact.version_id) = (version.project_id, version.id)          WHERE version.project_id = '{project}' AND state = 'active'"
    ))?;
    ensure!(
        active == "3",
        "{active} versions are active with the component their build kept, not 3"
    );
    no_session_yet(&xor, &address, &project)?;
    every_example_deploys(&xor, &address)?;
    let (forgot, text) = xor.run(&["logout", "--operator", &address], "", None)?;
    ensure!(
        forgot && text.contains("Forgot the operator credential"),
        "xor logout: {text}"
    );
    Ok(())
}
