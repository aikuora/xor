//! Model calls, their outcomes and their usage, recorded through the record-before-sending API as
//! `conductor serve` serves it, against conductor's own migrations in PostgreSQL 18, with
//! sessions' turns faked. Each attack the security zones name has its own test, named as the
//! attack.

use serde_json::{Value, json};

use crate::identity::tests::ISSUER;
use crate::identity::tests::exchange::END_USER;
use crate::identity::tests::governed::REVOCATION;
use crate::identity::tests::modelled::{
    CLAUDE, GPT, SESSION, STEP, agents, answered, call, modelled,
};
use crate::ids::PersonId;

/// Each refused model call's entry, as its session, step and why, in order.
fn refusals(steps: &[(&str, &str)]) -> Vec<(Option<String>, Option<String>, Option<String>)> {
    steps
        .iter()
        .map(|(step, why)| {
            (
                Some(SESSION.to_owned()),
                Some((*step).to_owned()),
                Some((*why).to_owned()),
            )
        })
        .collect()
}

#[tokio::test]
async fn a_model_call_not_the_current_step_on_the_newest_model_is_refused_and_recorded_with_its_session_in_postgres()
 {
    let (platform, _, turns) = modelled().await;
    let project = platform.project.clone();
    let other_kind = ("anthropic", "openai", "claude-sonnet-4-5");
    let other_model = ("anthropic", "anthropic", "claude-opus-4-1");
    for body in [
        call(&project, "t1/a1/2", "assistant", CLAUDE),
        call(&project, STEP, "helper", GPT),
        call(&project, STEP, "assistant", other_kind),
        call(&project, STEP, "assistant", other_model),
        call(&project, STEP, "assistant", GPT),
    ] {
        assert_eq!(platform.model_call(&body).await.status, 409, "{body}");
    }
    assert!(platform.recorded_model_call().await > 0);
    let again = call(&project, STEP, "assistant", CLAUDE);
    assert_eq!(platform.model_call(&again).await.status, 409);
    turns.under_way(SESSION, "t1/a1/2", "helper");
    assert_eq!(platform.model_call(&again).await.status, 409);
    assert_eq!(platform.model_entries("model_call").await.len(), 1);
    assert_eq!(
        platform.model_entries("model_call.refused").await,
        refusals(&[
            ("t1/a1/2", "not_current"),
            (STEP, "not_current"),
            (STEP, "not_newest"),
            (STEP, "not_newest"),
            (STEP, "not_newest"),
            (STEP, "recorded"),
            (STEP, "not_current"),
        ])
    );
}

#[tokio::test]
async fn a_malformed_model_call_is_refused_and_records_nothing_in_postgres() {
    let (platform, _, _) = modelled().await;
    let project = platform.project.clone();
    let mut cases: Vec<Value> = ["t1/a1", "t1/a1/1/1", "1/a1/1", "t1/a1/x"]
        .iter()
        .map(|step| call(&project, step, "assistant", CLAUDE))
        .collect();
    let mut long = call(&project, STEP, "assistant", CLAUDE);
    long["fingerprint"]["messages"] =
        json!(vec!["c".repeat(64); protocol::FINGERPRINT_MESSAGES_MAX + 1]);
    let mut upper = call(&project, STEP, "assistant", CLAUDE);
    upper["fingerprint"]["tools"] = json!("A".repeat(64));
    cases.extend([
        call(&project, STEP, "Assistant", CLAUDE),
        call(
            &project,
            STEP,
            "assistant",
            ("anthropic", "anthropic", "-x"),
        ),
        call("nope", STEP, "assistant", CLAUDE),
        long,
        upper,
    ]);
    for body in cases {
        assert_eq!(platform.model_call(&body).await.status, 400, "{body}");
    }
    for kind in ["model_call", "model_call.refused"] {
        assert_eq!(platform.model_entries(kind).await.len(), 0, "{kind}");
    }
}

#[tokio::test]
async fn a_model_call_without_a_live_key_stops_naming_why_in_postgres() {
    let (platform, session, _) = modelled().await;
    let project = platform.project.clone();
    let body = call(&project, STEP, "assistant", CLAUDE);
    let revoked = platform
        .revoke_model(&session, "anthropic", "anthropic")
        .await;
    assert_eq!(revoked.status, 200);
    let revocation = revoked.json()["revocation_id"].as_str().unwrap().to_owned();
    assert_eq!(platform.model_call(&body).await.status, 409);
    // The version now runs the provider's name on OpenAI, while the key entered for Anthropic was
    // never revoked under it: no key was ever entered for that name and kind.
    let mut changed = agents();
    changed["providers"][0]["kind"] = json!("openai");
    changed["models"][0]["id"] = json!("gpt-5");
    let version = platform.deploy(&changed).await;
    if version["state"] == "waiting" {
        assert_eq!(platform.approve_newest(&session).await.status, 200);
    }
    let switched = call(
        &project,
        STEP,
        "assistant",
        ("anthropic", "openai", "gpt-5"),
    );
    assert_eq!(platform.model_call(&switched).await.status, 409);
    assert_eq!(
        platform.model_entries("model_call.refused").await,
        refusals(&[(STEP, "key_revoked"), (STEP, "key_missing")])
    );
    let named: Vec<Option<String>> = platform
        .entries("model_call.refused")
        .await
        .into_iter()
        .map(|(_, _, named)| named)
        .collect();
    assert_eq!(named, [Some(revocation), None]);
}

#[tokio::test]
async fn a_second_outcome_of_a_model_call_is_refused_and_changes_no_usage_in_postgres() {
    let (platform, _, turns) = modelled().await;
    let project = platform.project.clone();
    let entry = platform.recorded_model_call().await;
    let usage = json!({"input_tokens": 120, "output_tokens": 30});
    let first = platform.outcome(entry, &answered(&project, &usage)).await;
    assert_eq!(first.status, 201);
    let metered = platform.usage().await;
    let failed =
        json!({"project_id": project, "model_call": {"failed": {"code": "provider_unavailable"}}});
    let more = json!({"input_tokens": 9000, "output_tokens": 9000});
    for second in [failed, answered(&project, &more)] {
        assert_eq!(platform.outcome(entry, &second).await.status, 409);
    }
    assert_eq!(platform.usage().await, metered);
    assert_eq!(platform.model_entries("model_call.answered").await.len(), 1);
    assert_eq!(platform.model_entries("model_call.failed").await.len(), 0);
    assert_eq!(turns.requeued(), [SESSION]);
    let elsewhere = answered("7a1c3e5f-0000-4000-8000-000000000002", &usage);
    assert_eq!(platform.outcome(entry, &elsewhere).await.status, 404);
    let refused = platform.model_entries("model_call.refused").await.len();
    assert_eq!(refused, 0);
}

#[tokio::test]
async fn usage_is_unique_per_entry_meter_and_kind_and_matches_the_record_in_postgres() {
    let (platform, _, turns) = modelled().await;
    let project = platform.project.clone();
    let usage = json!({"input_tokens": 120, "output_tokens": 30, "reasoning_tokens": 0});
    let mut outcomes = Vec::new();
    for step in ["t1/a1/1", "t1/a2/1"] {
        turns.under_way(SESSION, step, "assistant");
        let recorded = platform
            .model_call(&call(&project, step, "assistant", CLAUDE))
            .await;
        let entry = recorded.json()["entry_id"].as_i64().unwrap();
        let answer = platform.outcome(entry, &answered(&project, &usage)).await;
        outcomes.push(answer.json()["entry_id"].as_i64().unwrap());
    }
    let expected: Vec<(i64, String, i64)> = outcomes
        .iter()
        .flat_map(|entry| {
            [
                (*entry, "input".to_owned(), 120),
                (*entry, "output".to_owned(), 30),
            ]
        })
        .collect();
    assert_eq!(
        platform.usage().await,
        expected,
        "no zero row, no row of another entry"
    );
    let duplicate = sqlx::query(
        "INSERT INTO usage (project_id, entry_id, meter, kind, quantity)
         VALUES ($1::uuid, $2, 'model_tokens', 'input', 1)",
    )
    .bind(&project)
    .bind(outcomes[0])
    .execute(&platform.database.app)
    .await;
    assert!(duplicate.is_err(), "a second row of an entry's kind");
    let changed = sqlx::query("UPDATE usage SET quantity = 1")
        .execute(&platform.database.app)
        .await;
    assert!(changed.is_err(), "usage is appended only");
    let unmatched: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM usage u WHERE NOT EXISTS (
             SELECT 1 FROM record_entry e
             WHERE e.id = u.entry_id AND e.kind = 'model_call.answered')",
    )
    .fetch_one(&platform.database.admin)
    .await
    .unwrap();
    assert_eq!(unmatched, 0);
}

#[tokio::test]
async fn each_providers_usage_is_metered_as_the_kinds_it_reported_in_postgres() {
    let (platform, _, turns) = modelled().await;
    let project = platform.project.clone();
    let claude = platform.recorded_model_call().await;
    let anthropic = json!({"input_tokens": 1050, "cached_input_tokens": 900,
                           "cache_creation_input_tokens": 50});
    let claude = platform
        .outcome(claude, &answered(&project, &anthropic))
        .await;
    turns.under_way(SESSION, "t1/a2/1", "helper");
    let gpt = platform
        .model_call(&call(&project, "t1/a2/1", "helper", GPT))
        .await;
    let gpt = gpt.json()["entry_id"].as_i64().unwrap();
    let openai = json!({"input_tokens": 1000, "cached_input_tokens": 900, "output_tokens": 300,
                        "reasoning_tokens": 200});
    let gpt = platform.outcome(gpt, &answered(&project, &openai)).await;
    let (claude, gpt) = (
        claude.json()["entry_id"].as_i64().unwrap(),
        gpt.json()["entry_id"].as_i64().unwrap(),
    );
    let row = |entry: i64, kind: &str, quantity: i64| (entry, kind.to_owned(), quantity);
    assert_eq!(
        platform.usage().await,
        [
            row(claude, "cache_read", 900),
            row(claude, "cache_write", 50),
            row(claude, "input", 1050),
            row(gpt, "cache_read", 900),
            row(gpt, "input", 1000),
            row(gpt, "output", 300),
            row(gpt, "reasoning", 200),
        ]
    );
}

#[tokio::test]
async fn an_uncertain_model_call_is_metered_with_no_tokens_and_a_late_outcome_is_refused_in_postgres()
 {
    let (platform, session, _) = modelled().await;
    let project = platform.project.clone();
    // A model call recorded an hour ago, longer than `egress` may still take on it, that never had
    // its outcome.
    let lingering: i64 = sqlx::query_scalar(
        "INSERT INTO record_entry (project_id, kind, session_id, session_step, agent, provider,
                                   provider_kind, model, recorded_at)
         VALUES ($1::uuid, 'model_call', $2::uuid, 't0/a1/1', 'assistant', 'anthropic',
                 'anthropic', 'claude-sonnet-4-5', clock_timestamp() - interval '1 hour')
         RETURNING id",
    )
    .bind(&project)
    .bind(SESSION)
    .fetch_one(&platform.database.admin)
    .await
    .unwrap();
    let revoked = platform
        .revoke_model(&session, "anthropic", "anthropic")
        .await;
    let revocation = revoked.json()["revocation_id"].as_str().unwrap().to_owned();
    let values = [project.as_str(), revocation.as_str()];
    let state = platform.read(&session, REVOCATION, &values).await;
    assert_eq!(state.json()["state"], "confirmed");
    assert_eq!(
        platform.model_entries("model_call.uncertain").await,
        [(Some(SESSION.to_owned()), Some("t0/a1/1".to_owned()), None)]
    );
    let late = answered(&project, &json!({"input_tokens": 10}));
    assert_eq!(platform.outcome(lingering, &late).await.status, 409);
    assert_eq!(platform.usage().await, Vec::new());
    platform.read(&session, REVOCATION, &values).await;
    assert_eq!(
        platform.model_entries("model_call.uncertain").await.len(),
        1
    );
}

#[tokio::test]
async fn a_model_key_revocation_is_confirmed_once_each_call_through_it_has_its_outcome_in_postgres()
{
    let (platform, session, _) = modelled().await;
    let project = platform.project.clone();
    let entry = platform.recorded_model_call().await;
    platform.vault.answer_delete(Some(500));
    let revoked = platform
        .revoke_model(&session, "anthropic", "anthropic")
        .await;
    let revocation = revoked.json()["revocation_id"].as_str().unwrap().to_owned();
    let values = [project.as_str(), revocation.as_str()];
    let state = |answer: crate::identity::tests::Answer| answer.json()["state"].clone();
    platform.vault.answer_delete(None);
    assert_eq!(
        state(platform.read(&session, REVOCATION, &values).await),
        "pending"
    );
    assert!(!platform.vault.holds(&project, "model", "anthropic"));
    let failed = json!({"project_id": project,
                        "model_call": {"failed": {"code": "key_refused"}}});
    assert_eq!(platform.outcome(entry, &failed).await.status, 201);
    assert_eq!(
        state(platform.read(&session, REVOCATION, &values).await),
        "confirmed"
    );
    assert_eq!(platform.usage().await, Vec::new());
}

/// The usage rows `project` sees as the application role, under row-level security, as the
/// project each names.
async fn usage_seen_by(
    platform: &crate::identity::tests::Platformed,
    project: &str,
) -> Vec<String> {
    let mut transaction = platform.database.app.begin().await.unwrap();
    sqlx::query("SELECT set_config('xor.project_id', $1, true)")
        .bind(project)
        .execute(&mut *transaction)
        .await
        .unwrap();
    let seen = sqlx::query_scalar("SELECT project_id::text FROM usage ORDER BY kind")
        .fetch_all(&mut *transaction)
        .await
        .unwrap();
    transaction.commit().await.unwrap();
    seen
}

#[tokio::test]
async fn usage_is_counted_only_for_the_project_whose_call_it_was_in_postgres() {
    let (platform, _, _) = modelled().await;
    let own = platform.project.clone();
    let (other, _) =
        crate::identity::tests::project(&platform.router, &platform.operator, "acme-other").await;
    let entry = platform.recorded_model_call().await;
    let usage = json!({"input_tokens": 120, "output_tokens": 30});
    let elsewhere = platform.outcome(entry, &answered(&other, &usage)).await;
    assert_eq!(elsewhere.status, 404);
    assert_eq!(platform.usage().await, Vec::new());
    assert_eq!(usage_seen_by(&platform, &other).await, Vec::<String>::new());
    let answered_here = platform.outcome(entry, &answered(&own, &usage)).await;
    assert_eq!(answered_here.status, 201);
    assert_eq!(
        usage_seen_by(&platform, &own).await,
        [own.clone(), own.clone()]
    );
    assert_eq!(usage_seen_by(&platform, &other).await, Vec::<String>::new());
    let everywhere: Vec<String> = sqlx::query_scalar("SELECT project_id::text FROM usage")
        .fetch_all(&platform.database.admin)
        .await
        .unwrap();
    assert_eq!(everywhere, [own.clone(), own]);
}

#[tokio::test]
async fn each_model_call_entry_names_the_person_of_its_session_in_postgres() {
    let (platform, _, turns) = modelled().await;
    platform.fresh_token(END_USER).await;
    let person = platform.person_of(ISSUER, END_USER).await.unwrap();
    turns.belongs_to(SESSION, &PersonId::parse(&person).unwrap());
    let project = platform.project.clone();
    let made = platform
        .model_call(&call(&project, STEP, "assistant", CLAUDE))
        .await;
    assert_eq!(made.status, 201);
    let refused = platform
        .model_call(&call(&project, "t1/a1/2", "assistant", CLAUDE))
        .await;
    assert_eq!(refused.status, 409);
    for kind in ["model_call", "model_call.refused"] {
        let people: Vec<Option<String>> = platform
            .entries(kind)
            .await
            .into_iter()
            .map(|(_, person, _)| person)
            .collect();
        assert_eq!(people, [Some(person.clone())], "{kind}");
    }
}
