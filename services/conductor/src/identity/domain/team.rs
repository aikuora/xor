//! The team issuer's role claim, `xor_project_admin`: a list of at most 256 engine project ids, the
//! team projects whose admin the person is. The engine's client id in the token's audience names
//! this engine; a project id names a project within it, since ids are UUIDs.

use serde_json::Value;

use crate::ids::ProjectId;

/// The most project ids a role claim lists; a longer one names no project.
pub const CLAIMED_PROJECTS_MAX: usize = 256;

/// Whether `claim` names `project`: a list of at most `CLAIMED_PROJECTS_MAX` strings, one of them
/// the project's id. Anything else, an absent claim among them, names no project.
pub fn claims_project(claim: Option<&Value>, project: &ProjectId) -> bool {
    let Some(Value::Array(listed)) = claim else {
        return false;
    };
    if listed.len() > CLAIMED_PROJECTS_MAX || !listed.iter().all(Value::is_string) {
        return false;
    }
    listed
        .iter()
        .filter_map(Value::as_str)
        .filter_map(|id| ProjectId::parse(id).ok())
        .any(|id| id == *project)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const PROJECT: &str = "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01";
    const OTHER: &str = "6b1d2f0c-9a01-4c4e-9d55-0b0e7f4e7c55";

    fn names(claim: &Value) -> bool {
        claims_project(Some(claim), &ProjectId::parse(PROJECT).unwrap())
    }

    #[test]
    fn a_claim_listing_the_project_names_it_whatever_else_it_lists() {
        assert!(names(&json!([PROJECT])));
        assert!(names(&json!([OTHER, PROJECT])));
        assert!(names(&json!([PROJECT.to_uppercase()])));
        let mut full: Vec<Value> = (1..CLAIMED_PROJECTS_MAX).map(|_| json!(OTHER)).collect();
        full.push(json!(PROJECT));
        assert!(names(&Value::Array(full.clone())));
        full.push(json!(OTHER));
        assert!(!names(&Value::Array(full)));
    }

    #[test]
    fn any_other_claim_names_no_project() {
        let project = ProjectId::parse(PROJECT).unwrap();
        assert!(!claims_project(None, &project));
        for claim in [
            json!([]),
            json!([OTHER]),
            json!(PROJECT),
            json!({"projects": [PROJECT]}),
            json!([PROJECT, 1]),
            json!([[PROJECT]]),
            json!(["not-a-project", format!("{PROJECT} ")]),
            Value::Null,
        ] {
            assert!(!names(&claim), "{claim}");
        }
    }
}
