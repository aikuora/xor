use std::collections::BTreeMap;
use std::path::Path;

use serde::Deserialize;

use crate::error::CheckError;

/// The tables the standards let go without `project_id`, readable by one role only.
const RESTRICTABLE: [&str; 2] = ["operator_credential", "seal"];

/// What the check needs to know about a unit's database that its migrations do not say.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Params {
    /// The role that owns the tables and runs the migrations.
    pub migration_role: String,
    /// The role the unit's application connects with.
    pub application_role: String,
    /// The only role allowed to delete record entries, and only once their retention expires.
    pub retention_role: String,
    /// Tables without `project_id`, each readable by a single role.
    pub restricted_tables: BTreeMap<String, String>,
    /// How long a record entry is kept, as a PostgreSQL interval.
    pub retention_period: String,
    /// The column of `record_entry` that holds when the entry was written.
    pub entry_time_column: String,
    /// The function that erases a person's personal data and content from the record.
    pub erasure_function: String,
    /// The settings the row-level security policies read the current project and organization from.
    pub project_setting: String,
    pub org_setting: String,
    /// The function that tells which projects have work waiting, when the unit has one.
    #[serde(default)]
    pub work_function: Option<WorkFunction>,
}

/// A function that runs with its owner's rights across every project, so it must stay narrow:
/// it returns only project ids, its owner reads only the columns it names, and only the
/// application role calls it.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkFunction {
    pub name: String,
    /// The role that owns it, through whose own policies it reads.
    pub owner: String,
    /// The only columns its owner may read, and only read.
    pub columns: Vec<String>,
}

impl Params {
    pub fn read(path: &Path) -> Result<Self, CheckError> {
        let text = std::fs::read_to_string(path).map_err(|error| CheckError::file(path, error))?;
        let params: Self =
            serde_json::from_str(&text).map_err(|error| invalid(path, &error.to_string()))?;
        params.validate().map_err(|detail| invalid(path, &detail))?;
        Ok(params)
    }

    /// Names are written into SQL, so each must be a plain identifier.
    fn validate(&self) -> Result<(), String> {
        let identifiers = [
            &self.migration_role,
            &self.application_role,
            &self.retention_role,
            &self.entry_time_column,
            &self.erasure_function,
        ];
        let restricted = self
            .restricted_tables
            .iter()
            .flat_map(|(table, role)| [table, role]);
        let work = self.work_function.iter().flat_map(|function| {
            [&function.name, &function.owner]
                .into_iter()
                .chain(&function.columns)
        });
        if let Some(name) = identifiers
            .into_iter()
            .chain(restricted)
            .chain(work)
            .find(|name| !is_identifier(name))
        {
            return Err(format!("`{name}` is not a plain identifier"));
        }
        // Only these tables may go without `project_id`; any other would weaken the isolation
        // between projects.
        if let Some(table) = self
            .restricted_tables
            .keys()
            .find(|table| !RESTRICTABLE.contains(&table.as_str()))
        {
            return Err(format!("`{table}` cannot be a restricted table"));
        }
        let settings = [&self.project_setting, &self.org_setting];
        if let Some(name) = settings
            .into_iter()
            .find(|name| !name.split('.').all(is_identifier))
        {
            return Err(format!("`{name}` is not a setting name"));
        }
        Ok(())
    }

    /// Every role the migrations may grant to, each once.
    pub fn roles(&self) -> Vec<&str> {
        let mut roles: Vec<&str> = [
            &self.migration_role,
            &self.application_role,
            &self.retention_role,
        ]
        .into_iter()
        .chain(self.restricted_tables.values())
        .chain(self.work_function.iter().map(|function| &function.owner))
        .map(String::as_str)
        .collect();
        roles.sort_unstable();
        roles.dedup();
        roles
    }
}

pub fn is_identifier(name: &str) -> bool {
    let mut characters = name.chars();
    characters
        .next()
        .is_some_and(|first| first.is_ascii_lowercase() || first == '_')
        && characters.all(|character| {
            character.is_ascii_lowercase() || character.is_ascii_digit() || character == '_'
        })
}

fn invalid(path: &Path, detail: &str) -> CheckError {
    CheckError::InvalidConfig {
        path: path.display().to_string(),
        detail: detail.to_owned(),
    }
}
