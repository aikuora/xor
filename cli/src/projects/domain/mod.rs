//! A project to create with the OIDC providers it trusts, and `.xor/project.json`, which holds a
//! project's id per platform address.

mod providers;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

pub use providers::{ClientSecret, ISSUERS_MAX, Provider, pair};

/// Where a project's folder keeps its ids, below the folder.
pub const PROJECT_FILE: &str = ".xor/project.json";
/// The longest project name the operation API accepts.
const NAME_MAX_CHARS: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Refusal {
    #[error("a project's name has 1 to 64 characters")]
    Name,
    #[error(
        "give 1 to 8 `--oidc` issuers, each an `https://` URL, or an `http://localhost` one where the platform allows it, named once"
    )]
    Issuers,
    #[error("each `--oidc <issuer>` takes the `--client-id <id>` that follows it")]
    Pairs,
    #[error("`{0}` is not a client id: give 1 to 255 printable characters without spaces")]
    ClientId(String),
    #[error("the client secret of {0} is empty, over 1 KiB or holds a control character")]
    Secret(String),
    #[error("`{0}` is not a project id")]
    ProjectId(String),
    #[error("{0} is not a project file: {1}")]
    File(String, String),
}

/// A project to create: its name and the OIDC providers it trusts, as the operation API takes them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NewProject {
    pub name: String,
    pub oidc: Vec<Provider>,
}

impl NewProject {
    /// A name and 1 to 8 providers, each an issuer named once with its client id.
    pub fn parse(name: &str, providers: &[(String, String)]) -> Result<Self, Refusal> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > NAME_MAX_CHARS {
            return Err(Refusal::Name);
        }
        if providers.is_empty() || providers.len() > ISSUERS_MAX {
            return Err(Refusal::Issuers);
        }
        let oidc = providers
            .iter()
            .map(|(issuer, client_id)| Provider::parse(issuer, client_id))
            .collect::<Result<Vec<_>, _>>()?;
        let mut issuers: Vec<&str> = oidc
            .iter()
            .map(|provider| provider.issuer.as_str())
            .collect();
        issuers.sort_unstable();
        issuers.dedup();
        if issuers.len() != oidc.len() {
            return Err(Refusal::Issuers);
        }
        Ok(Self {
            name: name.to_owned(),
            oidc,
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

    fn providers(issuers: &[&str]) -> Vec<(String, String)> {
        issuers
            .iter()
            .map(|issuer| ((*issuer).to_owned(), "xor-client".to_owned()))
            .collect()
    }

    #[test]
    fn a_project_needs_a_name_and_https_issuers_each_with_its_client_id() {
        let oidc = providers(&["https://accounts.acme.example"]);
        let project = NewProject::parse(" notes ", &oidc).unwrap();
        assert_eq!(project.name, "notes");
        assert_eq!(
            serde_json::to_value(&project).unwrap(),
            serde_json::json!({"name": "notes", "oidc": [
                {"issuer": "https://accounts.acme.example", "client_id": "xor-client"}
            ]})
        );
        assert_eq!(NewProject::parse("", &oidc), Err(Refusal::Name));
        assert_eq!(
            NewProject::parse(&"n".repeat(65), &oidc),
            Err(Refusal::Name)
        );
        for refused in [
            providers(&[]),
            providers(&["http://accounts.acme.example"]),
            providers(&["https://a.example", "https://a.example"]),
            providers(&["https://a.example"; 9]),
        ] {
            assert_eq!(NewProject::parse("notes", &refused), Err(Refusal::Issuers));
        }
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
