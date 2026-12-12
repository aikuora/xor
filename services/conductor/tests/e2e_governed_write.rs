//! The governed write end to end: the platform and the notes fixture in Docker, under a Compose
//! project of their own, driven only through the platform API, the notes API and PostgreSQL.
//! `moon run repo:e2e` runs it; it needs Docker, the Node devtools and a few minutes to build.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use internal_client::{InternalClient, Outgoing};
use serde_json::{Value, json};

const PROJECT: &str = "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01";
const WAIT: Duration = Duration::from_secs(120);
const WAITING_WINDOW: Duration = Duration::from_secs(3);

/// The repository's root.
fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The stack of this test, removed when dropped, whatever the outcome.
struct Stack {
    name: String,
}

impl Stack {
    fn up() -> Result<Self> {
        let stack = Self {
            name: format!("xor-e2e-{}", std::process::id()),
        };
        stack.local("up")?;
        Ok(stack)
    }

    fn local(&self, command: &str) -> Result<String> {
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

    fn port(&self, name: &str) -> Result<u16> {
        let ports = self.local("ports")?;
        let line = ports
            .lines()
            .find_map(|line| line.strip_prefix(&format!("{name}=")))
            .context("local:ports did not print the port")?;
        Ok(line.trim().parse()?)
    }

    /// Runs SQL as PostgreSQL's superuser, which bypasses row-level security.
    fn sql(&self, statement: &str) -> Result<String> {
        let output = Command::new("docker")
            .args(["exec", &format!("{}-postgres-1", self.name)])
            .args([
                "psql",
                "-U",
                "postgres",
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

struct Apis {
    platform: InternalClient,
    notes: InternalClient,
    key: String,
}

async fn post(client: &InternalClient, path: &str) -> Result<(u16, Value)> {
    let answer = client.post_json(path, &json!(null)).await?;
    Ok((
        answer.status,
        serde_json::from_slice(&answer.body).unwrap_or(Value::Null),
    ))
}

impl Apis {
    async fn request(&self, text: &str) -> Result<(String, String)> {
        let body = json!({"tool": "add_note", "input": {"text": text}});
        let answer = self
            .platform
            .post_json(&format!("/v1/projects/{PROJECT}/tool-calls"), &body)
            .await?;
        ensure!(
            answer.status == 202,
            "the request answered {}",
            answer.status
        );
        let accepted: Value = answer.json()?;
        ensure!(
            accepted["state"] == "waiting",
            "the write did not wait: {accepted}"
        );
        let id = accepted["id"].as_str().context("no id")?.to_owned();
        let approval = accepted["approval_id"]
            .as_str()
            .context("no approval")?
            .to_owned();
        Ok((id, approval))
    }

    async fn approve(&self, approval: &str) -> Result<u16> {
        let path = format!("/v1/projects/{PROJECT}/approvals/{approval}/approve");
        Ok(post(&self.platform, &path).await?.0)
    }

    async fn tool_call(&self, id: &str) -> Result<Value> {
        let path = format!("/v1/projects/{PROJECT}/tool-calls/{id}");
        let outgoing = Outgoing {
            method: "GET",
            path: &path,
            bearer: None,
            body: None,
        };
        Ok(self.platform.send(outgoing).await?.json()?)
    }

    async fn finished(&self, id: &str) -> Result<Value> {
        let started = Instant::now();
        while started.elapsed() < WAIT {
            let call = self.tool_call(id).await?;
            if call["state"] == "succeeded" || call["state"] == "failed" {
                return Ok(call);
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        bail!("tool call {id} did not finish")
    }

    async fn notes(&self, text: &str) -> Result<Vec<Value>> {
        let outgoing = Outgoing {
            method: "GET",
            path: "/notes",
            bearer: Some(&self.key),
            body: None,
        };
        let notes: Vec<Value> = self.notes.send(outgoing).await?.json()?;
        Ok(notes
            .into_iter()
            .filter(|note| note["text"] == text)
            .collect())
    }
}

async fn apis(stack: &Stack) -> Result<Apis> {
    let local = |port| InternalClient::new(&format!("http://127.0.0.1:{port}"));
    let apis = Apis {
        platform: local(stack.port("platform")?)?,
        notes: local(stack.port("notes")?)?,
        key: std::fs::read_to_string(root().join("target/local/notes-key"))?,
    };
    let started = Instant::now();
    while apis.platform.post_json("/", &json!(null)).await.is_err() {
        ensure!(
            started.elapsed() < WAIT,
            "the platform listener never answered"
        );
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    Ok(apis)
}

/// Criteria 2, 3 and 4: a write waits for approval, is recorded before it leaves, and its key
/// never comes back.
async fn approved_write(stack: &Stack, apis: &Apis) -> Result<()> {
    let (id, approval) = apis.request("hello").await?;
    tokio::time::sleep(WAITING_WINDOW).await;
    ensure!(
        apis.tool_call(&id).await?["state"] == "waiting",
        "the write left waiting"
    );
    ensure!(
        apis.notes("hello").await?.is_empty(),
        "a note exists before the approval"
    );
    ensure!(
        apis.approve(&approval).await? == 200,
        "the approval was refused"
    );
    ensure!(
        apis.approve(&approval).await? == 409,
        "a second approval was accepted"
    );
    let call = apis.finished(&id).await?;
    ensure!(
        call["state"] == "succeeded",
        "the write did not succeed: {call}"
    );
    let output = call["output"].as_str().context("no output")?;
    ensure!(
        !output.contains(&apis.key),
        "the tool's output holds the key"
    );
    ensure!(
        output.contains("Bearer [credential]"),
        "the key was not struck: {output}"
    );
    let notes = apis.notes("hello").await?;
    ensure!(notes.len() == 1, "{} notes \"hello\" exist", notes.len());
    let received = notes[0]["received_at"]
        .as_str()
        .context("no receipt time")?;
    let before = stack.sql(&format!(
        "SELECT recorded_at <= '{received}'::timestamptz FROM record_entry \
         WHERE run_id = '{id}' AND kind = 'external_call'"
    ))?;
    ensure!(
        before == "t",
        "the call was not recorded before it was received: {before:?}"
    );
    Ok(())
}

/// Criterion 3 and Quality attribute 4: when the record store refuses, nothing leaves.
async fn refused_record(stack: &Stack, apis: &Apis) -> Result<()> {
    stack.sql(
        "CREATE FUNCTION refuse_external_call() RETURNS trigger LANGUAGE plpgsql AS $$ \
         BEGIN IF NEW.kind = 'external_call' THEN RAISE EXCEPTION 'refused'; END IF; \
         RETURN NEW; END $$; \
         CREATE TRIGGER refuse_external_call BEFORE INSERT ON record_entry \
         FOR EACH ROW EXECUTE FUNCTION refuse_external_call();",
    )?;
    let (id, approval) = apis.request("refused").await?;
    ensure!(
        apis.approve(&approval).await? == 200,
        "the approval was refused"
    );
    let call = apis.finished(&id).await?;
    stack.sql("DROP TRIGGER refuse_external_call ON record_entry")?;
    ensure!(
        call["state"] == "failed",
        "the unrecorded write did not fail: {call}"
    );
    ensure!(
        apis.notes("refused").await?.is_empty(),
        "an unrecorded call reached the notes API"
    );
    Ok(())
}

#[tokio::test]
async fn a_write_waits_for_approval_and_leaves_only_once_recorded() -> Result<()> {
    let stack = Stack::up()?;
    let apis = apis(&stack).await?;
    approved_write(&stack, &apis).await?;
    refused_record(&stack, &apis).await
}
