//! The governed write end to end: the platform and the notes fixture in Docker, under a Compose
//! project of their own, driven only through the platform API, the notes API and PostgreSQL. It
//! asks as the fixture's app's end user, whose ID token Dex's password grant makes, with the
//! platform token the fixture's project trades it for, since its seed lists that app.
//! `moon run repo:e2e` runs it; it needs Docker, the Node devtools and a few minutes to build.

#[path = "../../../deploy/local/stack.rs"]
mod stack;

use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use link::{Basic, Link, Outgoing};
use serde_json::{Value, json};
use stack::{Stack, root};

const PROJECT: &str = "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01";
const WAIT: Duration = Duration::from_secs(120);
const TOKEN_EXCHANGE: &str = "urn:ietf:params:oauth:grant-type:token-exchange";
const ID_TOKEN: &str = "urn:ietf:params:oauth:token-type:id_token";

struct Apis {
    platform: Link,
    /// The end user's platform token, which every call of the platform API carries.
    token: String,
    notes: Link,
    key: String,
}

/// The value `run.sh up` printed for `label`, as `label: value`.
fn printed<'a>(lines: &'a str, label: &str) -> Result<&'a str> {
    lines
        .lines()
        .find_map(|line| line.strip_prefix(label)?.strip_prefix(": "))
        .map(str::trim)
        .with_context(|| format!("run.sh up printed no {label}"))
}

/// The field `name` of a JSON answer, which must be a string.
fn field(answer: &link::Answer, name: &str) -> Result<String> {
    let value: Value = answer.json()?;
    Ok(value[name]
        .as_str()
        .with_context(|| format!("no {name} in the answer"))?
        .to_owned())
}

/// The platform token of the end user who is never a project admin: the ID token Dex's password
/// grant makes for the fixture's app, traded at the fixture project's token exchange with the app's
/// secret the fixture lists.
async fn platform_token(stack: &Stack, lines: &str, platform: &Link) -> Result<String> {
    let app = printed(lines, "end-to-end fixture's app client id")?;
    let dex = Link::new(&format!("http://127.0.0.1:{}", stack.port("dex")?))?;
    let user = [
        ("grant_type", "password"),
        ("username", printed(lines, "never a project admin")?),
        (
            "password",
            printed(lines, "never a project admin password")?,
        ),
        ("scope", "openid"),
    ];
    let at_dex = Basic {
        user: app,
        password: printed(lines, "end-to-end fixture's app client secret at Dex")?,
    };
    let granted = dex.post_form("/dex/token", &user, Some(at_dex)).await?;
    ensure!(granted.status == 200, "Dex answered {}", granted.status);
    let id_token = field(&granted, "id_token")?;
    let exchange = [
        ("grant_type", TOKEN_EXCHANGE),
        ("subject_token", id_token.as_str()),
        ("subject_token_type", ID_TOKEN),
    ];
    let as_app = Basic {
        user: app,
        password: printed(lines, "end-to-end fixture's app secret")?,
    };
    let path = format!("/v1/projects/{PROJECT}/token");
    let traded = platform.post_form(&path, &exchange, Some(as_app)).await?;
    ensure!(
        traded.status == 200,
        "the exchange answered {}",
        traded.status
    );
    field(&traded, "access_token")
}

impl Apis {
    /// Sends a request to the platform API as the end user.
    async fn send(&self, method: &str, path: &str, body: Option<&Value>) -> Result<link::Answer> {
        let outgoing = Outgoing {
            method,
            path,
            bearer: Some(&self.token),
            body: body.map(serde_json::to_vec).transpose()?,
        };
        Ok(self.platform.send(outgoing).await?)
    }

    async fn request(&self, text: &str) -> Result<(String, String)> {
        let body = json!({"tool": "add_note", "input": {"text": text}});
        let path = format!("/v1/projects/{PROJECT}/tool-calls");
        let answer = self.send("POST", &path, Some(&body)).await?;
        ensure!(
            answer.status == 202,
            "the request answered {}",
            answer.status
        );
        let accepted: Value = answer.json()?;
        ensure!(
            accepted["state"] == "queued",
            "the tool call was not queued: {accepted}"
        );
        let id = accepted["id"].as_str().context("no id")?.to_owned();
        let approval = self.waiting(&id).await?;
        Ok((id, approval))
    }

    /// The approval the tool call `id`'s write waits for, once its run reached the write.
    async fn waiting(&self, id: &str) -> Result<String> {
        let started = Instant::now();
        while started.elapsed() < WAIT {
            let call = self.tool_call(id).await?;
            if let Some(approval) = call["approval_id"].as_str() {
                ensure!(call["state"] == "waiting", "the write did not wait: {call}");
                return Ok(approval.to_owned());
            }
            ensure!(
                call["state"] == "queued" || call["state"] == "running",
                "the write did not wait: {call}"
            );
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        bail!("tool call {id} never waited for its approval")
    }

    /// Approves `approval` with the approve node of the tree the end user reads it in, naming that
    /// tree's version: the answer's status.
    async fn approve(&self, approval: &str) -> Result<u16> {
        let path = format!("/v1/projects/{PROJECT}/approvals/{approval}");
        let read: Value = self.send("GET", &path, None).await?.json()?;
        let tree = &read["tree"];
        let version = tree["version"].as_u64().context("no tree version")?;
        let node = tree["root"]["children"]
            .as_array()
            .context("no tree nodes")?
            .iter()
            .find(|node| node["kind"] == "action" && node["action"] == "approve")
            .and_then(|node| node["id"].as_str())
            .context("no approve node")?;
        let answer = json!({"tree_version": version, "node": node});
        let path = format!("{path}/answer");
        Ok(self.send("POST", &path, Some(&answer)).await?.status)
    }

    async fn tool_call(&self, id: &str) -> Result<Value> {
        let path = format!("/v1/projects/{PROJECT}/tool-calls/{id}");
        Ok(self.send("GET", &path, None).await?.json()?)
    }

    async fn finished(&self, id: &str) -> Result<Value> {
        let started = Instant::now();
        while started.elapsed() < WAIT {
            let call = self.tool_call(id).await?;
            let ended = ["succeeded", "failed", "rejected", "expired", "diverged"];
            if ended.iter().any(|state| call["state"] == *state) {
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

async fn apis(stack: &Stack, lines: &str) -> Result<Apis> {
    let local = |port| Link::new(&format!("http://127.0.0.1:{port}"));
    let platform = local(stack.port("platform")?)?;
    let started = Instant::now();
    while platform.post_json("/", &json!(null)).await.is_err() {
        ensure!(
            started.elapsed() < WAIT,
            "the platform listener never answered"
        );
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    Ok(Apis {
        token: platform_token(stack, lines, &platform).await?,
        platform,
        notes: local(stack.port("notes")?)?,
        key: std::fs::read_to_string(root().join("target/local/notes-key"))?,
    })
}

/// Criteria 2, 3 and 4: a write waits for approval, is recorded before it leaves, and its key
/// never comes back. That a waiting run is never handed out is `runs`' test in PostgreSQL; here the
/// call is still waiting, with no note, when it is approved.
async fn approved_write(stack: &Stack, apis: &Apis) -> Result<()> {
    let (id, approval) = apis.request("hello").await?;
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
    let (stack, printed) = Stack::up()?;
    let apis = apis(&stack, &printed).await?;
    approved_write(&stack, &apis).await?;
    refused_record(&stack, &apis).await
}
