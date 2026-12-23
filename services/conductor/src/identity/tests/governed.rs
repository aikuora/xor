//! What a project admin governs, through conductor's own APIs as `conductor serve` serves them: a
//! builder deploys a version, a project admin asks for an act, signs in again for it and performs
//! it, an app asks for a tool call as its end user, `sandbox` takes its run, whose write waits for
//! the end user's approval, and `egress` has its call recorded. Every answer is checked against its
//! contract.

use serde_json::{Value, json};

use protocol::{CallClaims, Purpose, RequestPurpose};

use crate::database::testing::sha256;
use crate::requests::testing::signed;

use super::exchange::END_USER;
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
const COMPONENT: &str = "/internal/v1/projects/{project_id}/builds/{version_id}/component";
/// The body every test's call sends: the facts of a note.
pub const BODY: &str = "{\"text\":\"hello\"}";
/// A well-formed step id that names no step.
const NO_STEP: &str = "7a1c3e5f-0000-4000-8000-0000000000fe";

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

/// The component a build of `version` compiles in these tests: bytes of that version alone, which
/// conductor keeps without reading them.
pub fn component(version: &str) -> String {
    format!("\0asm the component of version {version}")
}

impl Platformed {
    /// Deploys a version whose build sends its own component and reports `manifest`; the version
    /// as the deploy API answers it.
    pub async fn deploy(&self, manifest: &Value) -> Value {
        self.deploy_with(manifest, None).await.0
    }

    /// Deploys as `deploy` does, with a deploy credential asked with `asked` as its body, when
    /// given; the version as the deploy API answers it, and that credential.
    pub async fn deploy_with(&self, manifest: &Value, asked: Option<&Value>) -> (Value, String) {
        let project = [self.project.as_str()];
        let path = "/v1/projects/{project}/deploy-credentials";
        let mut made = Call::new("POST", path, &project).with_token(&self.operator);
        if let Some(body) = asked {
            made = made.json(body);
        }
        let issued = self.send_to(&self.router, OPERATION, made).await;
        assert_eq!(
            issued.status,
            201,
            "{}",
            String::from_utf8_lossy(&issued.body)
        );
        let credential = issued.json()["credential"].as_str().unwrap().to_owned();
        let upload = Call::new("POST", "/v1/projects/{project}/versions", &project)
            .json(&json!({"bundle": "export {};"}))
            .with_token(&credential);
        let accepted = self.send_to(&self.router, DEPLOY, upload).await.json();
        let next = Call::new(
            "GET",
            "/internal/v1/projects/{project_id}/builds/next",
            &project,
        );
        let next = self.send_to(&self.internal, WORK, next).await.json();
        let version = next["version_id"].as_str().unwrap();
        let path = "/internal/v1/projects/{project_id}/builds/{version_id}";
        let sent = Call {
            content_type: Some(protocol::COMPONENT_MEDIA_TYPE),
            body: Some(component(version)),
            ..Call::new("PUT", COMPONENT, &[&self.project, version])
        };
        assert_eq!(self.send_to(&self.internal, WORK, sent).await.status, 204);
        let sha256 = sha256(&self.database.admin, component(version).as_bytes()).await;
        let finish = Call::new("POST", path, &[&self.project, version])
            .json(&json!({"manifest": manifest.to_string(), "component_sha256": sha256}));
        assert_eq!(self.send_to(&self.internal, WORK, finish).await.status, 204);
        let number = accepted["version"].to_string();
        let read = self.read_version(&credential, &number).await;
        (read.json(), credential)
    }

    /// Version `number` as the deploy API answers it to the bearer of `credential`.
    pub async fn read_version(&self, credential: &str, number: &str) -> Answer {
        let path = "/v1/projects/{project}/versions/{version}";
        let read = Call::new("GET", path, &[&self.project, number]).with_token(credential);
        self.send_to(&self.router, DEPLOY, read).await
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

    /// An app's request for a call of `tool`, as its end user `END_USER`.
    pub async fn tool_call(&self, tool: &str) -> Answer {
        self.tool_call_as(&self.end_user(END_USER).await, tool)
            .await
    }

    /// An app's request for a call of `tool`, as the end user whose platform token is `token`.
    pub async fn tool_call_as(&self, token: &str, tool: &str) -> Answer {
        let body = json!({"tool": tool, "input": {"text": "hello"}});
        let call = Call::new(
            "POST",
            "/v1/projects/{project_id}/tool-calls",
            &[&self.project],
        );
        self.send(call.json(&body).with_token(token)).await
    }

    /// Approves the exact effect of a waiting run, as `END_USER`, who asked for it, with the
    /// approve node of the tree they read it in, at that tree's version.
    pub async fn approve_run(&self, approval: &str) -> Answer {
        self.answer_run(approval, "approve").await
    }

    /// Rejects the exact effect of a waiting run, as `END_USER`, as `approve_run` approves it.
    pub async fn reject_run(&self, approval: &str) -> Answer {
        self.answer_run(approval, "reject").await
    }

    /// Answers `approval` as `END_USER` with the node of `action` of the tree they read it in.
    async fn answer_run(&self, approval: &str, action: &str) -> Answer {
        let token = self.end_user(END_USER).await;
        let read = self.read_approval_as(&token, approval).await;
        assert_eq!(read.status, 200, "{:?}", read.json());
        let tree = read.json()["tree"].clone();
        let node = tree["root"]["children"]
            .as_array()
            .unwrap()
            .iter()
            .find(|node| node["kind"] == "action" && node["action"] == action)
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let version = tree["version"].as_u64().unwrap();
        self.answer_as(&token, approval, (version, &node)).await
    }

    /// Approves the exact effect of a waiting run, as the end user whose token is `token`, with
    /// the approve node of the tree's first version, the one every approval is shown in first.
    pub async fn approve_run_as(&self, token: &str, approval: &str) -> Answer {
        self.answer_as(token, approval, (1, "approve")).await
    }

    /// `approval` and its tree, as the end user whose token is `token` reads it.
    pub async fn read_approval_as(&self, token: &str, approval: &str) -> Answer {
        let path = "/v1/projects/{project_id}/approvals/{approval_id}";
        let call = Call::new("GET", path, &[&self.project, approval]).with_token(token);
        self.send(call).await
    }

    /// Answers `approval`, as the end user whose token is `token`, with `node` of the tree's
    /// `version`.
    pub async fn answer_as(
        &self,
        token: &str,
        approval: &str,
        (version, node): (u64, &str),
    ) -> Answer {
        let path = "/v1/projects/{project_id}/approvals/{approval_id}/answer";
        let body = json!({"tree_version": version, "node": node});
        let call = Call::new("POST", path, &[&self.project, approval]).json(&body);
        self.send(call.with_token(token)).await
    }

    /// The component conductor answers for `version`, as `sandbox` reads it: its status and bytes.
    pub async fn version_component(&self, version: &str) -> Answer {
        let path = "/internal/v1/projects/{project_id}/versions/{version_id}/component";
        let call = Call::new("GET", path, &[&self.project, version]);
        self.send_to(&self.internal, WORK, call).await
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

    /// `egress`'s request to record `run`'s first call, to `notes.create`, as its step at that
    /// sequence.
    pub async fn record(&self, run: &str) -> Answer {
        self.record_request(
            run,
            &json!({"sequence": 1, "connector": "notes",
            "endpoint": "create", "method": "POST", "path": "/notes"}),
        )
        .await
    }

    /// `egress`'s request to record `run`'s call that `request` names beside its project and run,
    /// with the body every test sends; a request that names no step names the run's step at its
    /// sequence, or, when there is none, a step of no run.
    pub async fn record_request(&self, run: &str, request: &Value) -> Answer {
        self.record_body(run, request, BODY).await
    }

    /// What the signed `request` names, as its claims are read: the project beside the call.
    pub fn claims_of(&self, request: &Value) -> Value {
        let request = request.as_str().unwrap();
        let claims = self
            .platform
            .requests
            .check(request, Purpose::Connector)
            .unwrap();
        let mut named = serde_json::to_value(claims.call().unwrap()).unwrap();
        named["project_id"] = json!(claims.project_id);
        named
    }

    /// The request conductor signs for the call `named` names beside its project, whatever it
    /// names.
    pub fn signed(&self, named: &Value) -> Value {
        let mut call = named.clone();
        let project = call.as_object_mut().unwrap().remove("project_id").unwrap();
        let call: CallClaims = serde_json::from_value(call).unwrap();
        let project = project.as_str().unwrap();
        json!(signed(
            &self.platform.requests,
            project,
            RequestPurpose::Connector(call)
        ))
    }

    /// `egress`'s request to record `run`'s call that `request` names, with `body`: a request
    /// conductor issued, read back as its claims, or one written as its claims, signed again once it
    /// names the project, the run, and the run's step at its sequence, or a step of no run, when it
    /// names no step.
    pub async fn record_body(&self, run: &str, request: &Value, body: &str) -> Answer {
        let mut request = if request.is_string() {
            self.claims_of(request)
        } else {
            request.clone()
        };
        request["project_id"] = self.project.clone().into();
        request["run_id"] = run.into();
        if request.get("step_id").is_none() {
            let sequence = request["sequence"].as_u64().unwrap_or(1);
            let step = self.step_id(run, sequence).await;
            request["step_id"] = step.unwrap_or_else(|| NO_STEP.to_owned()).into();
        }
        let request = self.signed(&request);
        self.record_signed(request.as_str().unwrap(), body).await
    }

    /// `egress`'s request to record the call `request` names, with `body`, `request` as it is.
    pub async fn record_signed(&self, request: &str, body: &str) -> Answer {
        let body = json!({"request": request, "body": body});
        let call = Call::new("POST", "/internal/v1/records", &[]).json(&body);
        self.send_to(&self.internal, RECORD, call).await
    }

    /// `egress`'s report of the outcome of the connector call recorded as `entry`.
    pub async fn report(&self, entry: &Value, outcome: &Value) -> Answer {
        self.report_for(&self.project, entry, outcome).await
    }

    /// `egress`'s report of the outcome of the connector call recorded as `entry`, for `project`.
    pub async fn report_for(&self, project: &str, entry: &Value, outcome: &Value) -> Answer {
        let path = "/internal/v1/records/{entry_id}/outcome";
        let body = json!({"project_id": project, "connector_call": outcome});
        let call = Call::new("POST", path, &[&entry.to_string()]).json(&body);
        self.send_to(&self.internal, RECORD, call).await
    }

    /// The id of `run`'s step at `sequence`, if it saved one.
    pub async fn step_id(&self, run: &str, sequence: u64) -> Option<String> {
        sqlx::query_scalar("SELECT id::text FROM step WHERE run_id = $1::uuid AND sequence = $2")
            .bind(run)
            .bind(i32::try_from(sequence).unwrap())
            .fetch_optional(&self.database.admin)
            .await
            .unwrap()
    }

    /// `sandbox`'s request to make `run`'s call of `sequence` to `endpoint`, with the body every
    /// test sends: what conductor decided.
    pub async fn ask_call(&self, run: &str, sequence: u32, endpoint: &str) -> Answer {
        self.ask_with(run, (sequence, endpoint), BODY).await
    }

    /// `sandbox`'s request to make `run`'s call of `sequence` to `endpoint` with `body`.
    pub async fn ask_with(
        &self,
        run: &str,
        (sequence, endpoint): (u32, &str),
        body: &str,
    ) -> Answer {
        let path = "/internal/v1/projects/{project_id}/runs/{run_id}/calls";
        let body = json!({"sequence": sequence, "endpoint": endpoint, "body": body});
        let call = Call::new("POST", path, &[&self.project, run]).json(&body);
        self.send_to(&self.internal, WORK, call).await
    }

    /// `sandbox`'s report that `run`'s attempt ended with `outcome`.
    pub async fn finish(&self, run: &str, outcome: &str) -> Answer {
        let path = "/internal/v1/projects/{project_id}/runs/{run_id}/result";
        let body = json!({"outcome": outcome, "output": "{\"id\":1}", "startup_micros": 1830,
            "run_micros": 2400});
        let call = Call::new("POST", path, &[&self.project, run]).json(&body);
        self.send_to(&self.internal, WORK, call).await
    }

    /// The tool call `run`, as `END_USER`, who asked for it, reads it.
    pub async fn read_tool_call(&self, run: &str) -> Value {
        let path = "/v1/projects/{project_id}/tool-calls/{tool_call_id}";
        let call = Call::new("GET", path, &[&self.project, run]);
        let token = self.end_user(END_USER).await;
        let answer = self.send(call.with_token(&token)).await;
        assert_eq!(answer.status, 200);
        answer.json()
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
    /// Has `sandbox` take the queued run `run` and ask for its first call, a write, which waits;
    /// its attempt ends waiting: the approval the call waits for.
    pub async fn until_it_waits(&self, run: &str) -> String {
        let work = self.hand_out().await.unwrap();
        assert_eq!(work["run_id"], run);
        let decided = self.ask_call(run, 1, "notes.create").await;
        assert_eq!(decided.json(), json!({"decision": "wait"}));
        assert_eq!(self.finish(run, "waiting").await.status, 204);
        let read = self.read_tool_call(run).await;
        assert_eq!(read["state"], "waiting");
        read["approval_id"].as_str().unwrap().to_owned()
    }

    /// A run of `add_note` whose write waits for the approval of its effect: its id and its
    /// approval's.
    pub async fn waiting_run(&self) -> (String, String) {
        let accepted = self.tool_call("add_note").await;
        assert_eq!(
            accepted.status,
            202,
            "{}",
            String::from_utf8_lossy(&accepted.body)
        );
        let accepted = accepted.json();
        assert_eq!(accepted["state"], "queued");
        let run = accepted["id"].as_str().unwrap().to_owned();
        let approval = self.until_it_waits(&run).await;
        (run, approval)
    }

    /// A run of `add_note` whose write was approved, queued to run again.
    pub async fn queued_run(&self) -> String {
        let (run, approval) = self.waiting_run().await;
        assert_eq!(self.approve_run(&approval).await.status, 200);
        run
    }

    /// A run of `add_note` whose write was approved, which `sandbox` took again and runs.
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
