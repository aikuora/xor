//! `declared` accepts only the answers a contract lists, and `committed` only a document equal to
//! the committed file, against the record-before-sending contract.

use std::fs;

use schema::{committed, contracts, declared};

const RECORD: &str = "internal/record.openapi.json";
const RECORDS: &str = "/internal/v1/records";

#[test]
fn a_declared_status_with_a_conforming_body_is_declared() {
    declared(RECORD, "POST", RECORDS, 201, br#"{"entry_id":42}"#).unwrap();
    declared(RECORD, "post", RECORDS, 409, br#"{"error":"refused"}"#).unwrap();
}

#[test]
fn a_status_the_operation_does_not_list_is_not_declared() {
    let refused = declared(RECORD, "POST", RECORDS, 200, br#"{"entry_id":42}"#).unwrap_err();
    assert!(refused.contains("does not declare 200"), "{refused}");
    assert!(declared(RECORD, "GET", RECORDS, 201, br#"{"entry_id":42}"#).is_err());
    assert!(declared(RECORD, "POST", "/internal/v1/other", 201, b"{}").is_err());
}

#[test]
fn a_body_that_breaks_its_schema_is_not_declared() {
    for body in [
        &br#"{"entry_id":0}"#[..],
        br#"{"error":"refused"}"#,
        br#"{"entry_id":42,"extra":true}"#,
        b"recorded",
        b"",
    ] {
        assert!(
            declared(RECORD, "POST", RECORDS, 201, body).is_err(),
            "{}",
            String::from_utf8_lossy(body)
        );
    }
}

#[test]
fn a_document_must_equal_its_committed_file() {
    let written = fs::read_to_string(contracts().join(RECORD)).unwrap();
    let document = written.strip_suffix('\n').unwrap();
    committed(RECORD, document).unwrap();
    let refused = committed(RECORD, &document.replace("0.1.0", "0.1.1")).unwrap_err();
    assert!(refused.contains("moon run repo:contracts"), "{refused}");
    assert!(committed(RECORD, &written).is_err());
}
