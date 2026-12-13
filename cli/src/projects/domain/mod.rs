//! A project to create, and `.xor/project.json`, which holds a project's id per platform address.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Where a project's folder keeps its ids, below the folder.
pub const PROJECT_FILE: &str = ".xor/project.json";
/// The longest project name the operation API accepts.
const NAME_MAX_CHARS: usize = 64;
/// The most identity providers a project may trust.
const ISSUERS_MAX: usize = 8;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Refusal {
    #[error("a project's name has 1 to 64 characters")]
    Name,
    #[error("give 1 to 8 `--oidc` issuers, each an `https://` URL")]
    Issuers,
    #[error("`{0}` is not a project id")]
    ProjectId(String),
    #[error("{0} is not a project file: {1}")]
    File(String, String),
}

/// A project to create: its name and the OIDC issuers it trusts, as the operation API takes them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NewProject {
    pub name: String,
    pub oidc: Vec<String>,
}

impl NewProject {
    pub fn parse(name: &str, oidc: &[String]) -> Result<Self, Refusal> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > NAME_MAX_CHARS {
            return Err(Refusal::Name);
        }
        let issuers = !oidc.is_empty()
            && oidc.len() <= ISSUERS_MAX
            && oidc
                .iter()
                .all(|issuer| issuer.len() > "https://".len() && issuer.starts_with("https://"));
        if !issuers {
            return Err(Refusal::Issuers);
        }
        Ok(Self {
            name: name.to_owned(),
            oidc: oidc.to_vec(),
        })
    }
}

/// Whether `text` is a project id, a UUID, so it can name a path of the platform's APIs.
pub fn is_project_id(text: &str) -> bool {
    let groups: Vec<&str> = text.split('-').collect();
    groups.iter().map(|group| group.len()).eq([8, 4, 4, 4, 12])
        && groups
            .iter()
            .all(|group| group.chars().all(|c| c.is_ascii_hexdigit()))
}

/// The contents of `.xor/project.json`: each platform address and the project's id there.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectFile {
    pub projects: BTreeMap<String, String>,
}

impl ProjectFile {
    pub fn read(path: &str, text: &str) -> Result<Self, Refusal> {
        serde_json::from_str(text)
            .map_err(|error| Refusal::File(path.to_owned(), error.to_string()))
    }

    /// The file's text: indented JSON with a final newline.
    pub fn text(&self) -> String {
        let json = serde_json::to_string_pretty(self).unwrap_or_default();
        format!("{json}\n")
    }

    /// The id kept for `address`, when it is a project id.
    pub fn id(&self, address: &str) -> Result<Option<String>, Refusal> {
        match self.projects.get(address) {
            Some(id) if is_project_id(id) => Ok(Some(id.clone())),
            Some(id) => Err(Refusal::ProjectId(id.clone())),
            None => Ok(None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01";

    #[test]
    fn a_project_needs_a_name_and_https_issuers() {
        let oidc = vec!["https://accounts.acme.example".to_owned()];
        assert_eq!(NewProject::parse(" notes ", &oidc).unwrap().name, "notes");
        assert_eq!(NewProject::parse("", &oidc), Err(Refusal::Name));
        assert_eq!(
            NewProject::parse(&"n".repeat(65), &oidc),
            Err(Refusal::Name)
        );
        assert_eq!(NewProject::parse("notes", &[]), Err(Refusal::Issuers));
        let plain = vec!["http://accounts.acme.example".to_owned()];
        assert_eq!(NewProject::parse("notes", &plain), Err(Refusal::Issuers));
        assert_eq!(
            NewProject::parse("notes", &vec![oidc[0].clone(); 9]),
            Err(Refusal::Issuers)
        );
    }

    #[test]
    fn the_project_file_holds_an_id_per_address() {
        let mut file = ProjectFile::default();
        file.projects
            .insert("http://127.0.0.1:8080".to_owned(), ID.to_owned());
        let text = file.text();
        assert_eq!(
            text,
            format!("{{\n  \"projects\": {{\n    \"http://127.0.0.1:8080\": \"{ID}\"\n  }}\n}}\n")
        );
        let read = ProjectFile::read("project.json", &text).unwrap();
        assert_eq!(read.id("http://127.0.0.1:8080"), Ok(Some(ID.to_owned())));
        assert_eq!(read.id("https://xor.acme.example"), Ok(None));
    }

    #[test]
    fn a_project_file_that_is_not_one_or_holds_no_id_is_refused() {
        assert!(ProjectFile::read("project.json", "[]").is_err());
        let file = ProjectFile::read("p", r#"{"projects": {"http://a": "../x"}}"#).unwrap();
        assert_eq!(
            file.id("http://a"),
            Err(Refusal::ProjectId("../x".to_owned()))
        );
        assert!(is_project_id(ID));
        assert!(!is_project_id("0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a0g"));
    }
}
