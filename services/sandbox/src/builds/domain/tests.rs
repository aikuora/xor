use super::*;

#[expect(
    clippy::unnecessary_wraps,
    reason = "a read, as the reader port gives it"
)]
fn read(text: &str) -> Result<String, String> {
    Ok(text.to_owned())
}

/// The verdict on a small component whose manifest was read as `first`, then `second`.
fn judged(first: Result<String, String>, second: Result<String, String>) -> Outcome {
    verdict(b"\0asm".to_vec(), [first, second])
}

#[test]
fn the_same_answer_twice_is_the_manifest_kept_with_its_component() {
    assert_eq!(
        judged(read("{\"format\":1}"), read("{\"format\":1}")),
        Outcome::Manifest {
            manifest: "{\"format\":1}".to_owned(),
            component: b"\0asm".to_vec()
        }
    );
}

#[test]
fn a_different_second_answer_refuses_the_version() {
    assert_eq!(
        judged(read("{\"format\":1}"), read("{\"format\":2}")),
        Outcome::Refused("the manifest answered differently on a second read".to_owned())
    );
}

#[test]
fn a_failed_read_refuses_the_version_with_its_reason() {
    for (first, second) in [
        (Err("the build's time ran out".to_owned()), read("{}")),
        (read("{}"), Err("the build's time ran out".to_owned())),
    ] {
        let Outcome::Refused(reason) = judged(first, second) else {
            panic!("a failed read was kept");
        };
        assert!(reason.contains("the build's time ran out"), "{reason}");
    }
}

#[test]
fn a_manifest_over_its_limit_refuses_the_version() {
    let at_limit = "x".repeat(MANIFEST_MAX_BYTES);
    assert!(matches!(
        judged(read(&at_limit), read(&at_limit)),
        Outcome::Manifest { .. }
    ));
    let over = "x".repeat(MANIFEST_MAX_BYTES + 1);
    assert!(matches!(
        judged(read(&over), read(&over)),
        Outcome::Refused(_)
    ));
}

#[test]
fn a_component_over_its_limit_refuses_the_version() {
    let reads = || [read("{}"), read("{}")];
    assert!(matches!(
        verdict(vec![0; COMPONENT_MAX_BYTES], reads()),
        Outcome::Manifest { .. }
    ));
    assert_eq!(
        verdict(vec![0; COMPONENT_MAX_BYTES + 1], reads()),
        Outcome::Refused(format!(
            "the component is larger than {COMPONENT_MAX_BYTES} bytes"
        ))
    );
}
