use super::*;

const SANDBOX_KEY: &str = "sandbox-pair-key";
const EGRESS_KEY: &str = "egress-pair-key";
const FIRST: &str = "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01";
const SECOND: &str = "5d0c7a52-8e1f-4b3a-9c6d-2e7f1a0b3c94";

fn callers() -> Callers {
    Callers::new(SANDBOX_KEY, EGRESS_KEY).unwrap()
}

/// `project`'s own key as `sandbox` derives and sends it: the HMAC-SHA256 of its id under
/// `sandbox`'s key, in unpadded base64url.
fn project_key_of(root: &str, project: &str) -> String {
    let mac = Hmac::<Sha256>::new_from_slice(root.as_bytes()).unwrap();
    URL_SAFE_NO_PAD.encode(mac.chain_update(project.as_bytes()).finalize().into_bytes())
}

#[test]
fn each_route_names_the_caller_it_answers() {
    for (path, expected) in [
        ("/internal/v1/work/projects", Some(Expected::Sandbox)),
        (
            "/internal/v1/projects/p/runs/r/calls",
            Some(Expected::Project("p")),
        ),
        ("/internal/v1/projects/p/work", Some(Expected::Project("p"))),
        ("/internal/v1/records", Some(Expected::Egress)),
        ("/internal/v1/records/42/outcome", Some(Expected::Egress)),
        ("/internal/v1/model-calls", Some(Expected::Egress)),
        ("/internal/v1/projects/", None),
        ("/internal/v1/projects//work", None),
        ("/internal/v1/recordsx", None),
        ("/internal/v1/work/projects/more", None),
        ("/v1/projects/p/tool-calls", None),
    ] {
        assert_eq!(Expected::of(path), expected, "{path}");
    }
}

#[test]
fn a_project_s_process_is_admitted_only_on_its_own_project_s_routes() {
    let callers = callers();
    let first = project_key_of(SANDBOX_KEY, FIRST);
    assert_eq!(
        callers.admit(Some(&first), Expected::Project(FIRST)),
        Ok(())
    );
    for refused in [
        Expected::Project(SECOND),
        Expected::Sandbox,
        Expected::Egress,
    ] {
        assert_eq!(
            callers.admit(Some(&first), refused),
            Err(Refusal::Other),
            "{refused:?}"
        );
    }
    let shouted = FIRST.to_ascii_uppercase();
    assert_eq!(
        callers.admit(Some(&first), Expected::Project(&shouted)),
        Err(Refusal::Other)
    );
}

#[test]
fn sandbox_s_and_egress_s_keys_open_only_their_own_routes() {
    let callers = callers();
    assert_eq!(callers.admit(Some(SANDBOX_KEY), Expected::Sandbox), Ok(()));
    assert_eq!(callers.admit(Some(EGRESS_KEY), Expected::Egress), Ok(()));
    for (key, route) in [
        (SANDBOX_KEY, Expected::Egress),
        (SANDBOX_KEY, Expected::Project(FIRST)),
        (EGRESS_KEY, Expected::Sandbox),
        (EGRESS_KEY, Expected::Project(FIRST)),
    ] {
        assert_eq!(
            callers.admit(Some(key), route),
            Err(Refusal::Other),
            "{key} on {route:?}"
        );
    }
}

#[test]
fn no_key_or_one_that_is_no_caller_s_is_unknown() {
    let callers = callers();
    let forged_root = project_key_of("another-sandbox-key", FIRST);
    for route in [
        Expected::Sandbox,
        Expected::Egress,
        Expected::Project(FIRST),
    ] {
        for key in [None, Some("nope"), Some(""), Some("conductor-vault-key")] {
            assert_eq!(callers.admit(key, route), Err(Refusal::Unknown), "{key:?}");
        }
    }
    // A key of a project's form under another root is no project's of this platform, but it
    // cannot be told from a project's own key, so it is refused as one on every route.
    for route in [
        Expected::Sandbox,
        Expected::Egress,
        Expected::Project(FIRST),
    ] {
        assert_eq!(
            callers.admit(Some(&forged_root), route),
            Err(Refusal::Other),
            "{route:?}"
        );
    }
}

#[test]
fn two_callers_never_share_a_key() {
    assert!(Callers::new(SANDBOX_KEY, SANDBOX_KEY).is_none());
}
