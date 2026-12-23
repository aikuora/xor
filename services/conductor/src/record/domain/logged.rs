//! An entry as others may read it once it is recorded: what it records, about what and by whom,
//! with its number in its project's chain and when it was recorded, and never what may hold
//! content or personal data: no path, no issuer and no subject, and its content only by its id.

/// A recorded entry, with every id and declared name it names.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Logged {
    pub id: i64,
    pub seq: i64,
    /// The kind, by the name the record keeps it by.
    pub kind: String,
    /// When it was recorded, in RFC 3339 and UTC.
    pub recorded_at: String,
    pub ids: Named,
    /// The id of its content, kept apart, which only the governance API reads.
    pub content: Option<i64>,
    /// The run's call it records, by its place among the run's calls.
    pub sequence: Option<i32>,
    pub names: Declared,
    pub outcome: Option<String>,
    pub finish: Option<String>,
    /// The version of the interface tree and the node an approval was answered with.
    pub tree: Option<(i32, String)>,
}

/// The engine's ids an entry names, people by the engine's opaque ids.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Named {
    pub run: Option<String>,
    pub step: Option<String>,
    pub person: Option<String>,
    pub asked_by: Option<String>,
    pub approved_by: Option<String>,
    pub operator: Option<String>,
    pub version: Option<String>,
    pub revocation: Option<String>,
    pub session: Option<String>,
    pub session_step: Option<String>,
}

/// The names the builder declared that an entry names.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Declared {
    pub agent: Option<String>,
    pub connector: Option<String>,
    pub method: Option<String>,
    /// The model provider's declared name, and the API it speaks.
    pub provider: Option<(String, String)>,
    pub model: Option<String>,
}
