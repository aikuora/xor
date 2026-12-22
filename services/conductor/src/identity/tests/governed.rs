//! What a project admin governs, through conductor's own APIs as `conductor serve` serves them: a
//! builder deploys a version, a project admin asks for an act, signs in again for it and performs
//! it, an app asks for a tool call, `sandbox` takes its run and `egress` has its call recorded.
//! Every answer is checked against its contract.

use serde_json::{Value, json};

use super::vault::sealed;
use super::{Answer, Call, ISSUER, Platformed, started};

/// The project admin every governance test signs in as.
pub const ADMIN: &str = "248289761001";
pub const ACTS: &str = "/v1/projects/{project_id}/acts";
pub const PERFORM: &str = "/v1/projects/{project_id}/acts/{act_id}/perform";
pub const CHANGES: &str = "/v1/projects/{project_id}/changes";
pub const GRANTS: &str = "/v1/projects/{project_id}/grants";
pub const REVOKE_GRANT: &str = "/v1/projects/{project_id}/grants/{grant_id}/revoke";
pub const REVOCATION: &str = "/v1/projects/{project_id}/revocations/{revocation_id}";
pub const CONNECTORS: &str = "/v1/projects/{project_id}/connectors";
pub const MODEL_PROVIDERS: &str = "/v1/projects/{project_id}/model-providers";
pub const VERSIONS: &str = "/v1/projects/{project_id}/deployed-versions";
const OPERATION: &str = "external/operation.openapi.json";
const DEPLOY: &str = "external/deploy.openapi.json";
const WORK: &str = "internal/work.openapi.json";
const RECORD: &str = "internal/record.openapi.json";

/// A manifest of the `notes` connector at `host`, its one endpoint, and the tool `add_note` that
/// uses it, described as `description`.
pub fn notes(host: &str, description: &str) -> Value {
    json!({
        "format": 1,
        "connectors": [{"name": "notes", "host": host, "credential": {"kind": "bearer"},
            "endpoints": {"create": {"method": "POST", "path": "/notes", "effect": "write",
                "facts": {"text": {"in": "body"}}}}}],
        "tools": [{"name": "add_note", "description": description, "uses": ["notes.create"]}]
    })
}

impl Platformed {
    /// Deploys a version whose build reports `manifest`; the version as the deploy API answers it.
    pub async fn deploy(&self, manifest: &Value) -> Value {
        let project = [self.project.as_str()];
        let path = "/v1/projects/{project}/deploy-credentials";
        let made = Call {
            bearer: Some(self.operator.clone()),
            ..Call::new("POST", path, &project)
        };
        let credential = self.send_to(&self.router, OPERATION, made).await.json()["credential"]
            .as_str()
            .unwrap()
            .to_owned();
        let upload = Call {
            bearer: Some(credential.clone()),
            ..Call::new("POST", "/v1/projects/{project}/versions", &project)
                .json(&json!({"bundle": "export {};"}))
        };
        let accepted = self.send_to(&self.router, DEPLOY, upload).await.json();
        let next = Call::new(
            "GET",
            "/internal/v1/projects/{project_id}/builds/next",
            &project,
        );
        let next = self.send_to(&self.internal, WORK, next).await.json();
        let version = next["version_id"].as_str().unwrap();
        let path = "/internal/v1/projects/{project_id}/builds/{version_id}";
        let finish = Call::new("POST", path, &[&self.project, version])
            .json(&json!({"manifest": manifest.to_string()}));
        assert_eq!(self.send_to(&self.internal, WORK, finish).await.status, 204);
        let number = accepted["version"].to_string();
        let read = Call {
            bearer: Some(credential),
            ..Call::new(
                "GET",
                "/v1/projects/{project}/versions/{version}",
                &[&self.project, &number],
            )
        };
        self.send_to(&self.router, DEPLOY, read).await.json()
    }

    /// A console request of `session` that reads.
    pub async fn read(&self, session: &str, path: &str, values: &[&str]) -> Answer {
        let call = Call::new("GET", path, values).with_cookie(Some(session.to_owned()));
        self.send(call).await
    }

    /// A console request of `session` that changes something, with `body`.
    pub async fn change(&self, session: &str, path: &str, values: &[&str], body: &Value) -> Answer {
        let call = Call::new("POST", path, values)
            .console_json(body)
            .with_cookie(Some(session.to_owned()));
        self.send(call).await
    }

    /// Asks for the act `body` names, as `session`.
    pub async fn ask(&self, session: &str, body: &Value) -> Answer {
        self.change(session, ACTS, &[&self.project], body).await
    }

    /// The provider's return for the sign-in an act's `asked` answer started, made by `subject`.
    pub async fn reauthenticate(&self, asked: &Answer, subject: &str) -> Answer {
        let started = started(asked);
        let claims = self.claims(ISSUER, subject, &started.nonce).await;
        self.hands_out(self.key.sign(&claims));
        self.callback(Some(started.cookie), &started.state).await
    }

    /// Performs `act` as `session`, with `payload`.
    pub async fn perform(&self, session: &str, act: &str, payload: &Value) -> Answer {
        self.change(session, PERFORM, &[&self.project, act], payload)
            .await
    }

    /// Asks for the act `body` names as `session`, signs in again for it as `ADMIN`, and performs
    /// it with the payload `payload` makes of the act's answer.
    pub async fn act(
        &self,
        session: &str,
        body: &Value,
        payload: impl FnOnce(&Value) -> Value,
    ) -> Answer {
        let asked = self.ask(session, body).await;
        assert_eq!(
            asked.status,
            201,
            "{}",
            String::from_utf8_lossy(&asked.body)
        );
        self.reauthenticate(&asked, ADMIN).await;
        let act = asked.json();
        self.perform(session, act["id"].as_str().unwrap(), &payload(&act))
            .await
    }

    /// The version that waits, as `session` reads it.
    pub async fn waiting(&self, session: &str) -> Value {
        let answer = self.read(session, CHANGES, &[&self.project]).await;
        assert_eq!(
            answer.status,
            200,
            "{}",
            String::from_utf8_lossy(&answer.body)
        );
        answer.json()
    }

    /// Approves the changes of the version that waits, as `session`.
    pub async fn approve_newest(&self, session: &str) -> Answer {
        let waiting = self.waiting(session).await;
        let body = json!({
            "kind": "approve_changes",
            "version_id": waiting["version_id"],
            "manifest_hash": waiting["manifest_hash"]
        });
        self.act(session, &body, |_| json!({})).await
    }

    /// Enters a credential for `connector`, sealed for the key and the ticket its act answered.
    pub async fn enter(&self, session: &str, connector: &str) -> Answer {
        let body = json!({"kind": "enter_credential", "connector": connector});
        self.act(session, &body, |act| {
            let key = act["key"].as_str().unwrap();
            json!({"sealed": sealed(key, act["ticket"].as_str().unwrap())})
        })
        .await
    }

    /// Revokes `connector`'s credential, as `session`.
    pub async fn revoke_credential(&self, session: &str, connector: &str) -> Answer {
        let body = json!({"kind": "revoke_credential", "connector": connector});
        self.act(session, &body, |_| json!({})).await
    }

    /// The project's Grants, as `session` reads them.
    pub async fn grants(&self, session: &str) -> Vec<Value> {
        let answer = self.read(session, GRANTS, &[&self.project]).await;
        assert_eq!(answer.status, 200);
        answer.json()["grants"].as_array().unwrap().clone()
    }

    /// Revokes the Grant `grant`, as `session`.
    pub async fn revoke_grant(&self, session: &str, grant: &str) -> Answer {
        self.change(session, REVOKE_GRANT, &[&self.project, grant], &json!({}))
            .await
    }

    /// An app's request for a call of `tool`.
    pub async fn tool_call(&self, tool: &str) -> Answer {
        let body = json!({"tool": tool, "input": {"text": "hello"}});
        let call = Call::new(
            "POST",
            "/v1/projects/{project_id}/tool-calls",
            &[&self.project],
        );
        self.send(call.json(&body)).await
    }

    /// Approves the exact effect of a waiting run.
    pub async fn approve_run(&self, approval: &str) -> Answer {
        let path = "/v1/projects/{project_id}/approvals/{approval_id}/approve";
        self.send(Call::new("POST", path, &[&self.project, approval]))
            .await
    }

    /// The run `sandbox` takes next, if any.
    pub async fn hand_out(&self) -> Option<Value> {
        let path = "/internal/v1/projects/{project_id}/work";
        let answer = self
            .send_to(
                &self.internal,
                WORK,
                Call::new("POST", path, &[&self.project]),
            )
            .await;
        (answer.status == 200).then(|| answer.json())
    }

    /// `egress`'s request to record `run`'s first call, to `notes.create`.
    pub async fn record(&self, run: &str) -> Answer {
        self.record_request(
            run,
            &json!({"sequence": 1, "connector": "notes",
            "endpoint": "create", "method": "POST", "path": "/notes"}),
        )
        .await
    }

    /// `egress`'s request to record `run`'s call that `request` names beside its project and run.
    pub async fn record_request(&self, run: &str, request: &Value) -> Answer {
        let mut request = request.clone();
        request["project_id"] = self.project.clone().into();
        request["run_id"] = run.into();
        let body = json!({"request": request, "body": "{\"text\":\"hello\"}"});
        let call = Call::new("POST", "/internal/v1/records", &[]).json(&body);
        self.send_to(&self.internal, RECORD, call).await
    }

    /// `sandbox`'s request to make `run`'s call of `sequence` to `endpoint`: what conductor
    /// decided.
    pub async fn ask_call(&self, run: &str, sequence: u32, endpoint: &str) -> Answer {
        let path = "/internal/v1/projects/{project_id}/runs/{run_id}/calls";
        let body = json!({"sequence": sequence, "endpoint": endpoint, "body": "{}"});
        let call = Call::new("POST", path, &[&self.project, run]).json(&body);
        self.send_to(&self.internal, WORK, call).await
    }

    /// `sandbox`'s report that `run` ended with `outcome`.
    pub async fn finish(&self, run: &str, outcome: &str) -> Answer {
        let path = "/internal/v1/projects/{project_id}/runs/{run_id}/result";
        let body = json!({"outcome": outcome, "output": "{\"id\":1}", "startup_micros": 1830});
        let call = Call::new("POST", path, &[&self.project, run]).json(&body);
        self.send_to(&self.internal, WORK, call).await
    }

    /// The state of the run `run`, as the database keeps it.
    pub async fn run_state(&self, run: &str) -> (String, Option<String>) {
        sqlx::query_as("SELECT state, output FROM run WHERE id = $1::uuid")
            .bind(run)
            .fetch_one(&self.database.admin)
            .await
            .unwrap()
    }

    /// Each entry of `kind`, as its run, its person and its revocation.
    pub async fn entries(
        &self,
        kind: &str,
    ) -> Vec<(Option<String>, Option<String>, Option<String>)> {
        sqlx::query_as(
            "SELECT run_id::text, person_id::text, revocation_id::text FROM record_entry
             WHERE kind = $1 ORDER BY id",
        )
        .bind(kind)
        .fetch_all(&self.database.admin)
        .await
        .unwrap()
    }

    /// The id of the person `subject` of `ISSUER`.
    pub async fn person_id(&self, subject: &str) -> String {
        sqlx::query_scalar("SELECT id::text FROM person WHERE issuer = $1 AND subject = $2")
            .bind(ISSUER)
            .bind(subject)
            .fetch_one(&self.database.admin)
            .await
            .unwrap()
    }
}

/// A project whose admin approved its running version's changes and entered `notes`' credential:
/// the platform, and the admin's session.
pub async fn governed() -> (Platformed, String) {
    let platform = super::platformed().await;
    let session = platform.admin(ADMIN).await;
    platform
        .deploy(&notes("api.notes.example", "Adds a note."))
        .await;
    assert_eq!(platform.approve_newest(&session).await.status, 200);
    assert_eq!(platform.enter(&session, "notes").await.status, 200);
    (platform, session)
}

impl Platformed {
    /// A run of `add_note` waiting for the approval of its effect: its id and its approval's.
    pub async fn waiting_run(&self) -> (String, String) {
        let accepted = self.tool_call("add_note").await;
        assert_eq!(
            accepted.status,
            202,
            "{}",
            String::from_utf8_lossy(&accepted.body)
        );
        let accepted = accepted.json();
        assert_eq!(accepted["state"], "waiting");
        (
            accepted["id"].as_str().unwrap().to_owned(),
            accepted["approval_id"].as_str().unwrap().to_owned(),
        )
    }

    /// A run of `add_note` whose effect was approved, queued to run.
    pub async fn queued_run(&self) -> String {
        let (run, approval) = self.waiting_run().await;
        assert_eq!(self.approve_run(&approval).await.status, 200);
        run
    }

    /// A run of `add_note` that `sandbox` took and runs.
    pub async fn running_run(&self) -> String {
        let run = self.queued_run().await;
        let work = self.hand_out().await.unwrap();
        assert_eq!(work["run_id"], run.as_str());
        run
    }

    /// How many rows `table` holds, as the superuser sees them.
    pub async fn rows(&self, table: &str) -> i64 {
        let query = match table {
            "run" => "SELECT count(*) FROM run",
            "tool_grant" => "SELECT count(*) FROM tool_grant",
            "live_grant" => "SELECT count(*) FROM tool_grant WHERE revoked_at IS NULL",
            "connector_credential" => "SELECT count(*) FROM connector_credential",
            _ => "SELECT count(*) FROM record_entry",
        };
        sqlx::query_scalar(query)
            .fetch_one(&self.database.admin)
            .await
            .unwrap()
    }
}
