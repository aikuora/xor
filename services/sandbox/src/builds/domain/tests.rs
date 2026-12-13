use super::*;

#[expect(
    clippy::unnecessary_wraps,
    reason = "a read, as the reader port gives it"
)]
fn read(text: &str) -> Result<String, String> {
    Ok(text.to_owned())
}

#[test]
fn the_same_answer_twice_is_the_manifest() {
    assert_eq!(
        verdict(read("{\"format\":1}"), read("{\"format\":1}")),
        Outcome::Manifest("{\"format\":1}".to_owned())
    );
}

#[test]
fn a_different_second_answer_refuses_the_version() {
    assert_eq!(
        verdict(read("{\"format\":1}"), read("{\"format\":2}")),
        Outcome::Refused("the manifest answered differently on a second read".to_owned())
    );
}

#[test]
fn a_failed_read_refuses_the_version_with_its_reason() {
    for (first, second) in [
        (Err("the build's time ran out".to_owned()), read("{}")),
        (read("{}"), Err("the build's time ran out".to_owned())),
    ] {
        let Outcome::Refused(reason) = verdict(first, second) else {
            panic!("a failed read was kept");
        };
        assert!(reason.contains("the build's time ran out"), "{reason}");
    }
}

#[test]
fn a_manifest_over_its_limit_refuses_the_version() {
    let at_limit = "x".repeat(MANIFEST_MAX_BYTES);
    assert!(matches!(
        verdict(read(&at_limit), read(&at_limit)),
        Outcome::Manifest(_)
    ));
    let over = "x".repeat(MANIFEST_MAX_BYTES + 1);
    assert!(matches!(
        verdict(read(&over), read(&over)),
        Outcome::Refused(_)
    ));
}
