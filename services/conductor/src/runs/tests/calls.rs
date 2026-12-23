//! The calls a run asks for, through conductor's own work and record APIs, in a project whose tool
//! `curate` uses three endpoints of `notes`: `list` reads, `create` and `remove` write, each with
//! the facts `text` and `count` in its body. Each call the call route refuses is refused again by
//! the record, so nothing leaves.

use protocol::{
    ModelClaims, ModelProvider, ProviderKind, Purpose, REQUEST_LEEWAY_SECONDS,
    REQUEST_LIFETIME_SECONDS, RequestClaims, RequestKeys, RequestPurpose,
};
use serde_json::{Value, json};

use crate::database::testing::sha256;
use crate::identity::tests::Platformed;
use crate::identity::tests::governed::{ADMIN, BODY, component};
use crate::requests::testing::signed_claims;

/// A manifest whose `curate` reads and writes notes, and whose `list_notes` only reads them.
fn curating() -> Value {
    let endpoint = |method: &str, effect: &str| {
        json!({"method": method, "path": "/notes", "effect": effect,
            "facts": {"text": {"in": "body"}, "count": {"in": "body"}}})
    };
    json!({
        "format": 1,
        "connectors": [{"name": "notes", "host": "api.notes.example",
            "credential": {"kind": "bearer"},
            "endpoints": {"list": endpoint("GET", "read"), "create": endpoint("POST", "write"),
                "remove": endpoint("DELETE", "write")}}],
        "tools": [
            {"name": "curate", "description": "Curates the notes.",
                "uses": ["notes.list", "notes.create", "notes.remove"]},
            {"name": "list_notes", "description": "Lists the notes.", "uses": ["notes.list"]}
        ]
    })
}

/// A project whose admin approved `curating`'s changes and entered `notes`' credential, and the
/// admin's session.
pub(super) async fn curated() -> (Platformed, String) {
    let platform = crate::identity::tests::platformed().await;
    let session = platform.admin(ADMIN).await;
    platform.deploy(&curating()).await;
    assert_eq!(platform.approve_newest(&session).await.status, 200);
    assert_eq!(platform.enter(&session, "notes").await.status, 200);
    (platform, session)
}

/// A run of `curate`, queued at once and taken by `sandbox`.
pub(super) async fn running(platform: &Platformed) -> String {
    let accepted = platform.tool_call("curate").await.json();
    assert_eq!(accepted["state"], "queued");
    let work = platform.hand_out().await.unwrap();
    let version = work["version_id"].as_str().unwrap();
    let sha256 = sha256(&platform.database.admin, component(version).as_bytes()).await;
    assert_eq!(
        work,
        json!({"run_id": accepted["id"], "tool": "curate", "input": {"text": "hello"},
            "version_id": version, "component_sha256": sha256})
    );
    accepted["id"].as_str().unwrap().to_owned()
}

impl Platformed {
    /// Asks for `run`'s call of `sequence` to `endpoint`, and has it recorded as the request the
    /// route issued, or, when refused, as `request` would be: what the route decided, and the
    /// record's status.
    async fn asked_and_recorded(
        &self,
        run: &str,
        (sequence, endpoint): (u32, &str),
        request: &Value,
    ) -> (Value, u16) {
        let decided = self.ask_call(run, sequence, endpoint).await;
        assert_eq!(decided.status, 200);
        let decided = decided.json();
        let asked = decided.get("request").cloned().unwrap_or_else(|| {
            let mut request = request.clone();
            request["sequence"] = sequence.into();
            request
        });
        (decided, self.record_request(run, &asked).await.status)
    }

    /// Asks for `run`'s call of `sequence` to `endpoint`, refused as `reason`, and has the record
    /// refuse it again.
    pub(super) async fn refused_twice(
        &self,
        run: &str,
        asked: (u32, &str),
        request: &Value,
        reason: &str,
    ) {
        let (decided, recorded) = self.asked_and_recorded(run, asked, request).await;
        assert_eq!(
            decided,
            json!({"decision": "refused", "reason": reason}),
            "{asked:?}"
        );
        assert_eq!(recorded, 409, "{asked:?}");
    }

    /// Asks for `run`'s call of `sequence` to `endpoint` and has it recorded: the request issued.
    pub(super) async fn sent(&self, run: &str, asked: (u32, &str)) -> Value {
        let (decided, recorded) = self.asked_and_recorded(run, asked, &json!({})).await;
        assert_eq!(decided["decision"], "send", "{asked:?}: {decided}");
        assert_eq!(recorded, 201, "{asked:?}");
        self.claims_of(&decided["request"])
    }

    pub(super) async fn external_calls(&self, run: &str) -> i64 {
        sqlx::query_scalar(
            "SELECT count(*) FROM record_entry WHERE kind = 'external_call' AND run_id = $1::uuid",
        )
        .bind(run)
        .fetch_one(&self.database.admin)
        .await
        .unwrap()
    }
}

/// The request of a call to `notes`' `name`, with `method`, at `/notes`.
pub(super) fn notes(name: &str, method: &str) -> Value {
    json!({"connector": "notes", "endpoint": name, "method": method, "path": "/notes"})
}

#[tokio::test]
async fn a_tool_runs_only_while_every_endpoint_it_uses_has_a_grant_in_postgres() {
    let (platform, session) = curated().await;
    for tool in ["curate", "list_notes"] {
        let accepted = platform.tool_call(tool).await;
        assert_eq!(accepted.status, 202);
        assert_eq!(accepted.json()["state"], "queued", "{tool}");
    }
    let grants = platform.grants(&session).await;
    let list = grants
        .iter()
        .find(|grant| grant["tool"] == "curate" && grant["endpoint"] == "list")
        .unwrap();
    let revoked = platform
        .revoke_grant(&session, list["id"].as_str().unwrap())
        .await;
    assert_eq!(revoked.status, 200);
    assert_eq!(platform.tool_call("curate").await.status, 404);
    assert_eq!(platform.tool_call("list_notes").await.status, 202);
}

/// Code isolation attack 3: a call outside the tool's `uses`, out of sequence, or past the 16
/// calls a run may make is refused by the call route and again by the record, and nothing of it is
/// recorded.
#[tokio::test]
async fn a_runs_call_outside_its_uses_out_of_sequence_or_past_its_calls_is_refused_twice_in_postgres()
 {
    let (platform, _) = curated().await;
    let run = running(&platform).await;
    let admin =
        json!({"connector": "notes", "endpoint": "admin", "method": "GET", "path": "/admin"});
    platform
        .refused_twice(&run, (1, "notes.admin"), &admin, "not_used")
        .await;
    let elsewhere =
        json!({"connector": "files", "endpoint": "list", "method": "GET", "path": "/notes"});
    platform
        .refused_twice(&run, (1, "files.list"), &elsewhere, "not_used")
        .await;
    let moved =
        json!({"connector": "notes", "endpoint": "list", "method": "GET", "path": "/admin"});
    platform
        .refused_twice(&run, (1, "notes"), &moved, "not_used")
        .await;
    let list = notes("list", "GET");
    platform
        .refused_twice(&run, (2, "notes.list"), &list, "out_of_sequence")
        .await;
    let step = platform.step_id(&run, 1).await;
    assert_eq!(step, None, "a refused call was saved");
    let first = platform.sent(&run, (1, "notes.list")).await;
    assert_eq!(
        first,
        json!({"project_id": platform.project, "run_id": run,
            "step_id": platform.step_id(&run, 1).await, "sequence": 1, "connector": "notes",
            "endpoint": "list", "method": "GET", "path": "/notes"})
    );
    for sequence in 2..=16 {
        platform.sent(&run, (sequence, "notes.list")).await;
    }
    platform
        .refused_twice(&run, (17, "notes.list"), &list, "too_many_calls")
        .await;
    assert_eq!(platform.external_calls(&run).await, 16);
    assert_eq!(platform.finish(&run, "succeeded").await.status, 204);
    platform
        .refused_twice(&run, (17, "notes.list"), &list, "not_running")
        .await;
    assert_eq!(platform.external_calls(&run).await, 16);
}

/// Code isolation attack 3: a call whose Grant was revoked while its run ran, and one whose
/// connector's credential was revoked, are refused by the call route and again by the record;
/// each refusal is recorded once with its revocation, and nothing is recorded as sent.
#[tokio::test]
async fn a_runs_call_without_a_grant_that_applies_or_with_a_revoked_credential_is_refused_twice_in_postgres()
 {
    let (platform, session) = curated().await;
    let run = running(&platform).await;
    let grants = platform.grants(&session).await;
    let list = grants
        .iter()
        .find(|grant| grant["tool"] == "curate" && grant["endpoint"] == "list")
        .unwrap();
    let revoked = platform
        .revoke_grant(&session, list["id"].as_str().unwrap())
        .await;
    assert_eq!(revoked.status, 200);
    let read = notes("list", "GET");
    platform
        .refused_twice(&run, (1, "notes.list"), &read, "no_grant")
        .await;
    assert_eq!(
        platform.revoke_credential(&session, "notes").await.status,
        200
    );
    let write = notes("create", "POST");
    platform
        .refused_twice(&run, (1, "notes.create"), &write, "credential_revoked")
        .await;
    assert_eq!(platform.external_calls(&run).await, 0);
    let refusals: Vec<Option<String>> = platform
        .entries("call.refused")
        .await
        .into_iter()
        .map(|(_, _, revocation)| revocation)
        .collect();
    assert_eq!(refusals.len(), 2);
    assert!(refusals.iter().all(Option::is_some), "{refusals:?}");
}

/// Action record attack 6, at the call route: a call a revocation refused is recorded with its run
/// and the revocation, once however often the run asks for it again, as the record records it; no
/// other refusal of the call route is an entry.
#[tokio::test]
async fn a_refusal_a_revocation_causes_at_the_call_route_is_recorded_once_with_its_run_and_the_revocation_in_postgres()
 {
    let (platform, session) = curated().await;
    let run = running(&platform).await;
    for (asked, reason) in [
        ((1, "notes.admin"), "not_used"),
        ((2, "notes.list"), "out_of_sequence"),
    ] {
        let decided = platform.ask_call(&run, asked.0, asked.1).await.json();
        assert_eq!(decided["reason"], reason, "{asked:?}");
    }
    assert_eq!(platform.entries("call.refused").await, []);
    let revoked = platform.revoke_credential(&session, "notes").await;
    assert_eq!(revoked.status, 200);
    let revocation = revoked.json()["revocation_id"].as_str().unwrap().to_owned();
    for _ in 0..3 {
        let decided = platform.ask_call(&run, 1, "notes.list").await.json();
        assert_eq!(
            decided,
            json!({"decision": "refused", "reason": "credential_revoked"})
        );
    }
    let mut call = notes("list", "GET");
    call["sequence"] = 1.into();
    assert_eq!(platform.record_request(&run, &call).await.status, 409);
    assert_eq!(
        platform.entries("call.refused").await,
        [(Some(run.clone()), None, Some(revocation))]
    );
    assert_eq!(platform.external_calls(&run).await, 0);
}

/// A call with the longest body a run may send, of `\`, which JSON writes in two bytes, is let out,
/// and recorded with it beside its request, more than the 128 KiB conductor's other routes read,
/// answered with that body as its facts; a body as many characters long and a byte longer is over
/// the call route's limits.
#[tokio::test]
async fn a_call_with_the_longest_body_is_let_out_and_recorded_with_its_facts_in_postgres() {
    let (platform, _) = curated().await;
    let run = running(&platform).await;
    let pairs = (protocol::CALL_BODY_MAX_BYTES - r#"{"text":"a"}"#.len()) / 2;
    let longest = format!(r#"{{"text":"a{}"}}"#, r"\\".repeat(pairs));
    assert_eq!(longest.len(), protocol::CALL_BODY_MAX_BYTES);
    let over = longest.replacen('a', "é", 1);
    assert_eq!(over.chars().count(), protocol::CALL_BODY_MAX_BYTES);
    let asked = platform.ask_with(&run, (1, "notes.list"), &over).await;
    assert_eq!(asked.status, 400, "a byte over");
    let decided = platform
        .ask_with(&run, (1, "notes.list"), &longest)
        .await
        .json();
    assert_eq!(decided["decision"], "send");
    let recorded = platform
        .record_body(&run, &decided["request"], &longest)
        .await;
    assert_eq!(recorded.status, 201);
    assert_eq!(recorded.json()["call"]["facts"], longest.as_str());
}

/// Credentials attack 1 at the record route: `egress` records a call only with the request
/// conductor issued for it, within its time. None at all, one signed by another key, one whose
/// claims changed after conductor signed them, one past its time, and one conductor signed for a
/// model call each record nothing; the issued request records the call afterwards.
#[tokio::test]
async fn the_record_route_records_only_the_request_conductor_signed_within_its_time_in_postgres() {
    let (platform, _) = curated().await;
    let run = running(&platform).await;
    let decided = platform.ask_call(&run, 1, "notes.list").await.json();
    let issued = decided["request"].as_str().unwrap();
    let requests = &platform.platform.requests;
    let claims = requests.check(issued, Purpose::Connector).unwrap();
    let another = RequestKeys::read(&protocol::testing::key_line().unwrap()).unwrap();
    let mut later = claims.clone();
    later.exp += 1;
    let signature = issued.rsplit_once('.').unwrap().1;
    let later = signed_claims(requests, &later);
    let altered = format!("{}.{signature}", later.rsplit_once('.').unwrap().0);
    assert_ne!(altered, issued);
    let past = protocol::unix_now() - REQUEST_LIFETIME_SECONDS - REQUEST_LEEWAY_SECONDS - 1;
    let expired = RequestClaims {
        iat: past,
        exp: past + REQUEST_LIFETIME_SECONDS,
        ..claims.clone()
    };
    let model = RequestPurpose::Model(ModelClaims {
        session_id: "a5c1f2d3-4b6e-4f70-8a9b-0c1d2e3f4a5b".to_owned(),
        session_step: "b6d2e3f4-5c7f-4a81-9bac-1d2e3f4a5b6c".to_owned(),
        provider: ModelProvider {
            name: "anthropic".to_owned(),
            kind: ProviderKind::Anthropic,
        },
        model: "claude-sonnet-4-5".to_owned(),
    });
    let for_a_model = RequestClaims {
        purpose: model,
        ..claims.clone()
    };
    for (name, request) in [
        ("none at all", String::new()),
        ("another key", another.sign(&claims).unwrap()),
        ("altered", altered),
        ("expired", signed_claims(requests, &expired)),
        ("for a model call", signed_claims(requests, &for_a_model)),
    ] {
        let recorded = platform.record_signed(&request, BODY).await;
        assert_eq!(recorded.status, 403, "{name}");
        assert_eq!(platform.external_calls(&run).await, 0, "{name}");
    }
    assert_eq!(platform.record_signed(issued, BODY).await.status, 201);
    assert_eq!(platform.external_calls(&run).await, 1);
}
