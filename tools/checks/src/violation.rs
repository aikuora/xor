use std::fmt;

/// One breach of a rule, located in a file of the judged repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Violation {
    /// The file, relative to the repository's root.
    pub path: String,
    /// The 1-based line, or 0 when the breach belongs to the whole file.
    pub line: usize,
    /// The rule's name, stable so tests and people can search for it.
    pub rule: String,
    pub message: String,
}

impl Violation {
    pub fn new(path: &str, line: usize, rule: &str, message: impl Into<String>) -> Self {
        Self {
            path: path.to_owned(),
            line,
            rule: rule.to_owned(),
            message: message.into(),
        }
    }
}

impl fmt::Display for Violation {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{}:{}: {}: {}",
            self.path, self.line, self.rule, self.message
        )
    }
}
