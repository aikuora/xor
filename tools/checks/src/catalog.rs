//! The architecture checks of migrations: every table is isolated by project and organization
//! with forced row-level security, the application role cannot bypass it, and the action record
//! can only be appended to. Each unit's migrations run in a real PostgreSQL, then the catalog is
//! read and the forbidden statements are tried.

mod database;
mod functions;
mod inspect;
mod params;
mod probes;
mod roles;
mod values;

use std::path::{Path, PathBuf};

use crate::error::CheckError;
use crate::violation::Violation;

use params::Params;

pub const RULE: &str = "catalog";

/// One rule a unit's database breaks, named so a failure says which rule broke.
pub struct Finding {
    pub rule: &'static str,
    pub message: String,
}

pub fn finding(rule: &'static str, message: impl Into<String>) -> Finding {
    Finding {
        rule,
        message: message.into(),
    }
}

/// A unit with migrations, and the parameters of its check.
struct Unit {
    name: String,
    migrations: PathBuf,
    params: Params,
}

pub fn run(root: &Path) -> Result<Vec<Violation>, CheckError> {
    let units = discover(root)?;
    if units.is_empty() {
        return Ok(Vec::new());
    }
    let runtime =
        tokio::runtime::Runtime::new().map_err(|error| CheckError::Database(error.to_string()))?;
    runtime.block_on(async {
        let mut violations = Vec::new();
        for unit in &units {
            violations.extend(judge(unit).await?);
        }
        Ok(violations)
    })
}

async fn judge(unit: &Unit) -> Result<Vec<Violation>, CheckError> {
    let database = database::Database::start(&unit.params).await?;
    database
        .migrate(&unit.migrations, &unit.params.migration_role)
        .await?;
    let location = format!("services/{}/migrations", unit.name);
    let mut found = inspect::run(&database, &unit.params).await?;
    found.extend(functions::run(&database, &unit.params).await?);
    found.extend(probes::run(&database, &unit.params).await?);
    Ok(found
        .into_iter()
        .map(|found| Violation::new(&location, 0, found.rule, found.message))
        .collect())
}

/// Every `services/<unit>/migrations/`, with its `services/<unit>/catalog.json`.
fn discover(root: &Path) -> Result<Vec<Unit>, CheckError> {
    let services = root.join("services");
    if !services.is_dir() {
        return Ok(Vec::new());
    }
    let entries =
        std::fs::read_dir(&services).map_err(|error| CheckError::file(&services, error))?;
    let mut units = Vec::new();
    for entry in entries {
        let folder = entry
            .map_err(|error| CheckError::file(&services, error))?
            .path();
        let migrations = folder.join("migrations");
        if migrations.is_dir() {
            units.push(Unit {
                name: folder
                    .file_name()
                    .map_or_default(|name| name.to_string_lossy().into_owned()),
                params: Params::read(&folder.join("catalog.json"))?,
                migrations,
            });
        }
    }
    units.sort_by(|left, right| left.name.cmp(&right.name));
    Ok(units)
}
