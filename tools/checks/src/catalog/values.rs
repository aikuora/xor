//! Values to fill the columns and arguments the probes need, from their PostgreSQL type alone.

/// The project and organization of every probe row, and the value of the policies' settings, so
/// the policies show the rows to the roles that try statements on them.
pub const PROBE_ID: &str = "00000000-0000-4000-8000-000000000001";

/// What a type's literal is made of.
enum Value {
    ProbeId,
    Fixed(&'static str),
}

/// A family of types: whether a type belongs to it, and the literal its columns get.
type Family = (fn(&str) -> bool, Value);

/// The families, in the order they are tried.
const FAMILIES: [Family; 6] = [
    (is_identifier, Value::ProbeId),
    (is_number, Value::Fixed("1")),
    (is_time, Value::Fixed("now()")),
    (|type_name| type_name == "boolean", Value::Fixed("false")),
    (
        |type_name| type_name == "bytea",
        Value::Fixed("'\\x00'::bytea"),
    ),
    (
        |type_name| type_name.ends_with("[]") || type_name.starts_with("json"),
        Value::Fixed("'{}'"),
    ),
];

/// A SQL literal of the type `format_type` names, or `None` when the probes cannot invent one.
pub fn literal(type_name: &str) -> Option<String> {
    let (_, value) = FAMILIES.iter().find(|(belongs, _)| belongs(type_name))?;
    Some(match value {
        Value::ProbeId => format!("'{PROBE_ID}'"),
        Value::Fixed(text) => (*text).to_owned(),
    })
}

fn is_identifier(type_name: &str) -> bool {
    matches!(type_name, "uuid" | "text" | "name" | "citext") || type_name.starts_with("character")
}

fn is_number(type_name: &str) -> bool {
    matches!(
        type_name,
        "smallint" | "integer" | "bigint" | "numeric" | "real" | "double precision"
    )
}

fn is_time(type_name: &str) -> bool {
    type_name.starts_with("timestamp") || type_name == "date"
}

/// A string as a SQL literal, its quotes doubled.
pub fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

#[cfg(test)]
mod tests {
    use super::{literal, quoted};

    #[test]
    fn known_types_get_a_literal() {
        assert_eq!(literal("integer").as_deref(), Some("1"));
        assert_eq!(
            literal("timestamp with time zone").as_deref(),
            Some("now()")
        );
        assert_eq!(
            literal("character varying(64)").as_deref(),
            Some("'00000000-0000-4000-8000-000000000001'")
        );
    }

    #[test]
    fn an_unknown_type_gets_none() {
        assert_eq!(literal("tsvector"), None);
        assert_eq!(literal(""), None);
    }

    #[test]
    fn quotes_are_doubled() {
        assert_eq!(quoted("1 year"), "'1 year'");
        assert_eq!(quoted("it's"), "'it''s'");
    }
}
