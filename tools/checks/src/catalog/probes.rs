//! The statements the record must refuse or allow, tried as each role on real rows.

use sqlx::Row;

use crate::error::CheckError;

use super::database::{Database, Outcome, SUPERUSER, database_failed};
use super::inspect::{self, RECORD_TABLES};
use super::params::{Params, Record};
use super::values::{PROBE_ID, literal, quoted, row_literal};
use super::{Finding, finding};

/// The rules of the entries: no role updates, truncates or deletes one younger than the
/// retention period.
const UPDATE: &str = "record-entry-update";
const TRUNCATE: &str = "record-entry-truncate";
const DELETE_YOUNG: &str = "record-entry-delete-young";

/// What a statement must do when a role tries it.
#[derive(Clone, Copy)]
enum Expected {
    /// Raise an error: touching no row is not a refusal, since a policy may only hide the rows.
    Refusal,
    /// Delete at least one row.
    Deletion,
    /// Run without error.
    Success,
}

struct Probe {
    /// The rule the unit breaks when the statement does not do what is expected.
    rule: &'static str,
    role: String,
    statement: String,
    expected: Expected,
}

pub async fn run(database: &Database, params: &Params) -> Result<Vec<Finding>, CheckError> {
    let (probes, mut found) = plan(database, params).await?;
    let settings = [
        (params.project_setting.as_str(), PROBE_ID),
        (params.org_setting.as_str(), PROBE_ID),
    ];
    for probe in &probes {
        let outcome = database
            .try_as(&probe.role, &settings, &probe.statement)
            .await?;
        found.extend(judge(probe, outcome));
    }
    Ok(found)
}

/// The probes the unit's record tables call for, and what is already wrong before trying them.
async fn plan(
    database: &Database,
    params: &Params,
) -> Result<(Vec<Probe>, Vec<Finding>), CheckError> {
    let names: Vec<String> = inspect::tables(database, &params.application_role)
        .await?
        .into_iter()
        .map(|table| table.name)
        .collect();
    let present = RECORD_TABLES.map(|table| names.iter().any(|name| name == table));
    if present == [false, false] {
        return Ok((Vec::new(), Vec::new()));
    }
    let Some(record) = params.record() else {
        let missing = finding(
            "record-parameters-missing",
            "the unit keeps an action record, but its catalog.json does not give the record's parameters",
        );
        return Ok((Vec::new(), vec![missing]));
    };
    record_probes(database, &record, &params.application_role, present).await
}

/// The probes of the record tables `present` names, entries and content, and of the erasure
/// function.
async fn record_probes(
    database: &Database,
    record: &Record<'_>,
    app: &str,
    [entry, content]: [bool; 2],
) -> Result<(Vec<Probe>, Vec<Finding>), CheckError> {
    let mut probes = Vec::new();
    let mut found = Vec::new();
    if entry {
        seed_entries(database, record).await?;
        probes.extend(entry_probes(record, app));
    }
    if content {
        probes.extend(content_probes(database, app).await?);
    }
    match erasure_call(database, record, app).await? {
        Some(probe) => probes.push(probe),
        None => found.push(finding(
            "erasure-function-missing",
            format!(
                "the erasure function {} does not exist",
                record.erasure_function
            ),
        )),
    }
    Ok((probes, found))
}

fn judge(probe: &Probe, outcome: Outcome) -> Option<Finding> {
    let (role, statement) = (&probe.role, &probe.statement);
    let message = match (probe.expected, outcome) {
        (Expected::Refusal, Outcome::Affected(rows)) => {
            Some(format!("`{statement}` succeeded for {role} ({rows} rows)"))
        }
        (Expected::Deletion, Outcome::Affected(0)) => {
            Some(format!("`{statement}` deleted nothing for {role}"))
        }
        (Expected::Deletion | Expected::Success, Outcome::Refused(error)) => {
            Some(format!("`{statement}` failed for {role}: {error}"))
        }
        _ => None,
    };
    message.map(|message| finding(probe.rule, message))
}

fn entry_probes(record: &Record<'_>, app: &str) -> Vec<Probe> {
    let time = record.entry_time_column;
    let limit = format!("now() - {}::interval", quoted(record.retention_period));
    let young = format!("DELETE FROM record_entry WHERE {time} > {limit}");
    let old = format!("DELETE FROM record_entry WHERE {time} < {limit}");
    let update = format!("UPDATE record_entry SET {time} = {time}");
    let retention = record.retention_role;
    vec![
        probe(UPDATE, SUPERUSER, &update, Expected::Refusal),
        probe(
            TRUNCATE,
            SUPERUSER,
            "TRUNCATE record_entry",
            Expected::Refusal,
        ),
        probe(DELETE_YOUNG, SUPERUSER, &young, Expected::Refusal),
        probe(DELETE_YOUNG, retention, &young, Expected::Refusal),
        probe(
            "retention-delete-refused",
            retention,
            &old,
            Expected::Deletion,
        ),
        probe(UPDATE, app, &update, Expected::Refusal),
        probe(
            DELETE_YOUNG,
            app,
            "DELETE FROM record_entry",
            Expected::Refusal,
        ),
        probe(TRUNCATE, app, "TRUNCATE record_entry", Expected::Refusal),
    ]
}

async fn content_probes(database: &Database, app: &str) -> Result<Vec<Probe>, CheckError> {
    let column: String = sqlx::query_scalar(
        "SELECT attname::text FROM pg_attribute WHERE attrelid = 'record_content'::regclass AND attnum > 0 AND NOT attisdropped AND attidentity = '' AND attgenerated = '' ORDER BY attnum LIMIT 1",
    )
    .fetch_one(&database.admin)
    .await
    .map_err(database_failed)?;
    // The name comes from the catalog, so it is quoted as an identifier.
    let quoted = format!("\"{}\"", column.replace('"', "\"\""));
    Ok(vec![
        probe(
            "content-update-by-application",
            app,
            &format!("UPDATE record_content SET {quoted} = {quoted}"),
            Expected::Refusal,
        ),
        probe(
            "content-delete-by-application",
            app,
            "DELETE FROM record_content",
            Expected::Refusal,
        ),
        probe(
            "content-truncate-by-application",
            app,
            "TRUNCATE record_content",
            Expected::Refusal,
        ),
    ])
}

/// The columns an entry must be written with: those NOT NULL with no default, those a check holds
/// to a value, even one that leaves the rows before it unchecked, and the tenancy columns.
const REQUIRED_COLUMNS: &str = "
    SELECT attname::text, format_type(atttypid, atttypmod) FROM pg_attribute a
    WHERE attrelid = 'record_entry'::regclass AND attnum > 0 AND NOT attisdropped
      AND (attnotnull AND NOT atthasdef AND attidentity = '' AND attgenerated = ''
           OR attname IN ('project_id', 'org_id')
           OR EXISTS (SELECT 1 FROM pg_constraint c WHERE c.conrelid = a.attrelid AND c.contype = 'c'
                      AND starts_with(pg_get_constraintdef(c.oid), 'CHECK ((' || quote_ident(a.attname) || ' IS NOT NULL))')))";

/// One young and one expired entry, written as the superuser, which row-level security lets
/// write anything; the triggers still run. Each row's numbers are its own, so both go in when a
/// number is unique.
async fn seed_entries(database: &Database, record: &Record<'_>) -> Result<(), CheckError> {
    let required = sqlx::query(REQUIRED_COLUMNS)
        .fetch_all(&database.admin)
        .await
        .map_err(database_failed)?;
    let mut columns = Vec::new();
    for row in &required {
        let (name, type_name): (String, String) = (
            row.try_get(0).map_err(database_failed)?,
            row.try_get(1).map_err(database_failed)?,
        );
        if name != record.entry_time_column {
            columns.push((name, type_name));
        }
    }
    let names: Vec<&str> = columns
        .iter()
        .map(|(name, _)| name.as_str())
        .chain([record.entry_time_column])
        .collect();
    let expired = format!(
        "now() - {}::interval - interval '1 day'",
        quoted(record.retention_period)
    );
    for (nth, when) in ["now()".to_owned(), expired].into_iter().enumerate() {
        let mut values = columns
            .iter()
            .map(|(name, type_name)| {
                row_literal(type_name, nth)
                    .ok_or_else(|| unknown_type("record_entry", name, type_name))
            })
            .collect::<Result<Vec<_>, _>>()?;
        values.push(when);
        let statement = format!(
            "INSERT INTO record_entry ({}) VALUES ({})",
            names.join(", "),
            values.join(", ")
        );
        database.execute(&statement).await?;
    }
    Ok(())
}

async fn erasure_call(
    database: &Database,
    record: &Record<'_>,
    app: &str,
) -> Result<Option<Probe>, CheckError> {
    let function = record.erasure_function;
    let arguments: Option<Vec<String>> = sqlx::query_scalar(
        "SELECT ARRAY(SELECT format_type(argument, NULL) FROM unnest(proargtypes) AS argument) FROM pg_proc WHERE proname = $1 LIMIT 1",
    )
    .bind(function)
    .fetch_optional(&database.admin)
    .await
    .map_err(database_failed)?;
    let Some(arguments) = arguments else {
        return Ok(None);
    };
    let literals = arguments
        .iter()
        .map(|type_name| {
            literal(type_name).ok_or_else(|| unknown_type(function, "an argument", type_name))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let statement = format!("SELECT {function}({})", literals.join(", "));
    Ok(Some(probe(
        "erasure-function-failed",
        app,
        &statement,
        Expected::Success,
    )))
}

fn probe(broken: &'static str, role: &str, statement: &str, expected: Expected) -> Probe {
    Probe {
        rule: broken,
        role: role.to_owned(),
        statement: statement.to_owned(),
        expected,
    }
}

fn unknown_type(owner: &str, column: &str, type_name: &str) -> CheckError {
    CheckError::Database(format!(
        "the probes cannot write {column} of {owner}, of type {type_name}"
    ))
}
