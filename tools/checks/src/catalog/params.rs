use std::collections::BTreeMap;
use std::path::Path;

use serde::Deserialize;

use crate::error::CheckError;

// The standard allows exactly these exceptions to per-project row-level security: in the
// databases of `conductor` and `vault`, every table carries `project_id`, except
// `operator_credential`, `seal` and `feed_floor`, which no project can read (row-level security
// forced with a policy that allows only the role of the unit that uses them); and `event`, the
// engine's event feed, carries `project_id` but has its row-level security forced on
// `operator_id`, so an operator reads the events of every project it runs and of no other.

/// The tables the standards let go without `project_id`, readable by one role only.
const RESTRICTABLE: [&str; 3] = ["operator_credential", "seal", "feed_floor"];
/// The tables the standards let isolate their rows by the operator that runs each project, and the
/// setting their policy reads the current operator from.
const BY_OPERATOR: [(&str, &str); 1] = [("event", "xor.operator_id")];

/// What the check needs to know about a unit's database that its migrations do not say.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Params {
    /// The role that owns the tables and runs the migrations.
    pub migration_role: String,
    /// The role the unit's application connects with.
    pub application_role: String,
    /// The only role allowed to delete record entries, and only once their retention expires.
    /// This and the next three are given only by a unit that keeps the action record, all four
    /// together.
    #[serde(default)]
    pub retention_role: Option<String>,
    /// Tables without `project_id`, each readable by a single role.
    pub restricted_tables: BTreeMap<String, String>,
    /// How long a record entry is kept, as a PostgreSQL interval.
    #[serde(default)]
    pub retention_period: Option<String>,
    /// The column of `record_entry` that holds when the entry was written.
    #[serde(default)]
    pub entry_time_column: Option<String>,
    /// The function that erases a person's personal data and content from the record.
    #[serde(default)]
    pub erasure_function: Option<String>,
    /// The settings the row-level security policies read the current project and organization from.
    pub project_setting: String,
    pub org_setting: String,
    /// The functions that tell which projects have work waiting, when the unit has any.
    #[serde(default)]
    pub work_functions: Vec<WorkFunction>,
    /// Tables isolated by the operator that runs each project rather than by the project, each
    /// with the setting its policy reads the operator from.
    #[serde(default)]
    pub operator_tables: BTreeMap<String, String>,
    /// The function that deletes the event feed's events older than its retention, which runs
    /// with its owner's rights and only the application role calls, when the unit has a feed.
    #[serde(default)]
    pub expiry_function: Option<String>,
}

/// What the check needs to know about a unit's action record.
pub struct Record<'a> {
    pub retention_role: &'a str,
    pub retention_period: &'a str,
    pub entry_time_column: &'a str,
    pub erasure_function: &'a str,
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

    /// The action record's parameters, when the unit keeps one.
    pub fn record(&self) -> Option<Record<'_>> {
        Some(Record {
            retention_role: self.retention_role.as_deref()?,
            retention_period: self.retention_period.as_deref()?,
            entry_time_column: self.entry_time_column.as_deref()?,
            erasure_function: self.erasure_function.as_deref()?,
        })
    }

    /// Names are written into SQL, so each must be a plain identifier.
    fn validate(&self) -> Result<(), String> {
        let record = [
            &self.retention_role,
            &self.retention_period,
            &self.entry_time_column,
            &self.erasure_function,
        ];
        if record.iter().any(|value| value.is_some()) && self.record().is_none() {
            return Err("the record's four parameters come together or not at all".to_owned());
        }
        let identifiers = [&self.migration_role, &self.application_role]
            .into_iter()
            .chain(&self.retention_role)
            .chain(&self.entry_time_column)
            .chain(&self.erasure_function);
        let restricted = self
            .restricted_tables
            .iter()
            .flat_map(|(table, role)| [table, role])
            .chain(self.operator_tables.keys())
            .chain(&self.expiry_function);
        let work = self.work_functions.iter().flat_map(|function| {
            [&function.name, &function.owner]
                .into_iter()
                .chain(&function.columns)
        });
        if let Some(name) = identifiers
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
        if let Some((table, setting)) = self
            .operator_tables
            .iter()
            .find(|(table, setting)| !BY_OPERATOR.contains(&(table.as_str(), setting.as_str())))
        {
            return Err(format!(
                "`{table}` cannot be isolated by the operator through `{setting}`"
            ));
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
        let mut roles: Vec<&str> = [&self.migration_role, &self.application_role]
            .into_iter()
            .chain(&self.retention_role)
            .chain(self.restricted_tables.values())
            .chain(self.work_functions.iter().map(|function| &function.owner))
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

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::Params;

    fn parsed(extra: &serde_json::Value) -> Result<Params, String> {
        let mut text = json!({
            "migration_role": "xor_migrator",
            "application_role": "xor_app",
            "restricted_tables": {},
            "project_setting": "xor.project_id",
            "org_setting": "xor.org_id"
        });
        text.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        let params: Params = serde_json::from_value(text).map_err(|error| error.to_string())?;
        params.validate().map(|()| params)
    }

    #[test]
    fn a_unit_without_a_record_gives_none_of_its_parameters() {
        let params = parsed(&json!({})).unwrap();
        assert!(params.record().is_none());
        assert_eq!(params.roles(), ["xor_app", "xor_migrator"]);
    }

    #[test]
    fn only_the_feed_floor_is_restricted_and_only_the_feed_isolated_by_its_operator() {
        let feed = json!({
            "restricted_tables": {"feed_floor": "xor_app"},
            "operator_tables": {"event": "xor.operator_id"},
            "expiry_function": "expire_events"
        });
        assert!(parsed(&feed).is_ok());
        for wrong in [
            json!({"restricted_tables": {"feed_head": "xor_app"}}),
            json!({"operator_tables": {"project_note": "xor.operator_id"}}),
            json!({"operator_tables": {"event": "xor.project_id"}}),
            json!({"expiry_function": "expire events"}),
        ] {
            assert!(parsed(&wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn the_record_parameters_come_together() {
        let record = json!({
            "retention_role": "xor_retention",
            "retention_period": "1 year",
            "entry_time_column": "recorded_at",
            "erasure_function": "erase_record_content"
        });
        let params = parsed(&record).unwrap();
        assert_eq!(params.record().unwrap().retention_role, "xor_retention");
        assert!(params.roles().contains(&"xor_retention"));
        let partial = json!({"retention_role": "xor_retention"});
        assert!(parsed(&partial).is_err());
    }
}
