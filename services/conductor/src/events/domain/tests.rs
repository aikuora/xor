use crate::http::contract::round_trips;
use crate::ids::OperatorId;
use crate::record::{Declared, Logged, Named};

use super::*;

const SOURCE: &str = "https://xor.acme.example/v1/projects/7a1c3e5f-0000-4000-8000-000000000001";
const RUN: &str = "2f1a0e9b-8c7d-4b2e-8d1c-6a3f4e9b8c7d";
const STEP: &str = "4e9b8c7d-2f1a-4b2e-8d1c-6a3f0e9b8c7d";
const OPERATOR: &str = "5d0c7a52-8e1f-4b3a-9c6d-2e7f1a0b3c94";

/// An entry of `kind`, the 41st of its project, that names a run's step and its outcome.
fn entry(kind: &str) -> Logged {
    Logged {
        id: 412,
        seq: 41,
        kind: kind.to_owned(),
        recorded_at: "2026-12-23T05:41:36.123456Z".to_owned(),
        ids: Named {
            run: Some(RUN.to_owned()),
            step: Some(STEP.to_owned()),
            ..Named::default()
        },
        content: Some(981),
        sequence: Some(1),
        names: Declared {
            connector: Some("notes".to_owned()),
            method: Some("POST".to_owned()),
            ..Declared::default()
        },
        outcome: Some("answered".to_owned()),
        ..Logged::default()
    }
}

fn known() -> Known {
    Known {
        usage: vec![
            (412, "executions".into(), "external_call".into(), 1),
            (413, "compute".into(), "milliseconds".into(), 90),
        ],
        tools: vec![(RUN.into(), "add_note".into())],
        endpoints: vec![(STEP.into(), "create".into())],
        approvals: vec![(STEP.into(), OPERATOR.into())],
    }
}

#[test]
fn a_call_recorded_before_it_leaves_says_so_and_every_other_kind_is_its_thing_and_change() {
    assert_eq!(type_of("external_call"), "xor.external_call.recorded");
    assert_eq!(type_of("model_call"), "xor.model_call.recorded");
    assert_eq!(type_of("run.started"), "xor.run.started");
    assert_eq!(
        type_of("deploy_credential.issued"),
        "xor.deploy_credential.issued"
    );
}

#[test]
fn an_entry_becomes_a_cloud_event_naming_its_ids_its_declared_names_and_its_own_usage() {
    let event = event_of(SOURCE, entry("external_call.answered"), &known());
    assert_eq!(event.specversion, "1.0");
    assert_eq!(event.id, "412");
    assert_eq!(event.source, SOURCE);
    assert_eq!(event.kind, "xor.external_call.answered");
    assert_eq!(event.subject.as_deref(), Some(RUN));
    assert_eq!(event.datacontenttype, "application/json");
    assert_eq!(event.seq, "41");
    let data = event.data;
    assert_eq!(data.tool.as_deref(), Some("add_note"));
    assert_eq!(data.endpoint.as_deref(), Some("create"));
    assert_eq!(data.approval.as_deref(), Some(OPERATOR));
    assert_eq!(data.content.as_deref(), Some("981"));
    assert_eq!(data.outcome.as_deref(), Some("answered"));
    assert_eq!(data.refusal, None);
    assert_eq!(
        data.usage,
        [Usage {
            meter: "executions".into(),
            kind: "external_call".into(),
            quantity: 1
        }]
    );
}

#[test]
fn a_refused_entry_names_why_as_its_refusal_and_its_subject_follows_its_kind() {
    let refused = event_of(SOURCE, entry("tool_call.refused"), &Known::default());
    assert_eq!(refused.data.refusal.as_deref(), Some("answered"));
    assert_eq!(refused.data.outcome, None);
    assert_eq!(refused.data.tool, None);
    assert_eq!(refused.data.usage, []);
    let mut changed = entry("changes.approved");
    changed.ids.version = Some(OPERATOR.to_owned());
    assert_eq!(
        event_of(SOURCE, changed, &known()).subject.as_deref(),
        Some(OPERATOR)
    );
    let answered = event_of(SOURCE, entry("approval.approved"), &known());
    assert_eq!(answered.subject.as_deref(), Some(OPERATOR));
    let entered = event_of(SOURCE, entry("credential.entered"), &known());
    assert_eq!(entered.subject, None);
}

#[test]
fn a_change_of_the_review_setting_names_its_value_and_its_person_alone() {
    for (outcome, required) in [("on", true), ("off", false)] {
        let mut changed = entry("review.changed");
        changed.ids = Named {
            person: Some(OPERATOR.to_owned()),
            ..Named::default()
        };
        changed.names = Declared::default();
        changed.content = None;
        changed.sequence = None;
        changed.outcome = Some(outcome.to_owned());
        let event = event_of(SOURCE, changed, &Known::default());
        assert_eq!(event.kind, "xor.review.changed");
        assert_eq!(event.data.required, Some(required));
        assert_eq!(event.data.outcome, None);
        assert_eq!(event.data.refusal, None);
        let data = serde_json::to_value(&event.data).unwrap();
        assert_eq!(
            data,
            serde_json::json!({"person": OPERATOR, "required": required})
        );
    }
    let mut reviewed = entry("changes.reviewed");
    reviewed.ids.version = Some(OPERATOR.to_owned());
    reviewed.outcome = None;
    let event = event_of(SOURCE, reviewed, &known());
    assert_eq!(event.subject.as_deref(), Some(OPERATOR));
    assert_eq!(event.data.required, None);
    let mut refused = entry("changes.refused");
    refused.outcome = Some("review.deployer".to_owned());
    let event = event_of(SOURCE, refused, &known());
    assert_eq!(event.data.refusal.as_deref(), Some("review.deployer"));
    assert_eq!(event.data.outcome, None);
}

#[test]
fn an_event_matches_the_events_contract_and_its_data_takes_no_other_field() {
    let mut event = event_of(SOURCE, entry("external_call.answered"), &known());
    event.position = "1042".to_owned();
    let text = serde_json::to_string(&event).unwrap();
    assert_eq!(serde_json::from_str::<Event>(&text).unwrap(), event);
    round_trips::<Event>("external/events.openapi.json", "Event");
    let mut value = serde_json::to_value(&event).unwrap();
    value["data"]["path"] = "/notes/1".into();
    assert!(serde_json::from_value::<Event>(value).is_err());
}

#[test]
fn a_cursor_below_the_floor_is_gone_one_at_it_is_answered_and_none_starts_at_the_oldest() {
    let event = event_of(SOURCE, entry("run.started"), &known());
    let kept = |events: Vec<(i64, Event)>| Kept {
        floor: 10,
        oldest: Some(12),
        events,
    };
    assert_eq!(
        read(Some(9), kept(Vec::new())),
        Read::Gone { oldest: Some(12) }
    );
    for cursor in [Some(10), None] {
        let page = read(cursor, kept(vec![(12, event.clone())]));
        assert_eq!(
            page,
            Read::Page {
                events: vec![(12, event.clone())],
                next: 12
            }
        );
    }
    let past = read(Some(40), kept(Vec::new()));
    assert_eq!(
        past,
        Read::Page {
            events: Vec::new(),
            next: 40
        }
    );
    assert_eq!(
        read(None, kept(Vec::new())),
        Read::Page {
            events: Vec::new(),
            next: 10
        }
    );
}

#[test]
fn events_are_kept_30_days_unless_set_otherwise_and_never_less_than_a_day() {
    assert_eq!(Retention::default().seconds(), 2_592_000);
    assert_eq!(Retention::new(86_399), None);
    assert_eq!(Retention::new(86_400).map(Retention::seconds), Some(86_400));
    let reader = Reader::Engine(OperatorId::parse(OPERATOR).unwrap());
    assert_eq!(reader.operator().as_str(), OPERATOR);
}
