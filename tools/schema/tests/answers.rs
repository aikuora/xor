//! `declared` accepts only the answers a contract lists, against the record-before-sending
//! contract.

use schema::declared;

const RECORD: &str = "internal/record.openapi.json";
const RECORDS: &str = "/internal/v1/records";

#[test]
fn a_declared_status_with_a_conforming_body_is_declared() {
    let recorded = br#"{"entry_id":42,"call":{"method":"POST","path":"/notes","facts":""}}"#;
    declared(RECORD, "POST", RECORDS, 201, recorded).unwrap();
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
        &br#"{"entry_id":0,"call":{"method":"POST","path":"/notes","facts":""}}"#[..],
        br#"{"entry_id":42}"#,
        br#"{"error":"refused"}"#,
        br#"{"entry_id":42,"call":{"method":"POST","path":"/notes","facts":""},"extra":true}"#,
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
