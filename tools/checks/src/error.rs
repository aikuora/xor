use std::io;

/// Why a check could not judge the repository. A check that cannot run never passes.
#[derive(Debug, thiserror::Error)]
pub enum CheckError {
    #[error("unknown check `{0}`")]
    UnknownCheck(String),
    #[error("{tool} is not installed: run the repository's setup command")]
    MissingTool { tool: String },
    #[error("{tool} could not run: {detail}")]
    Tool { tool: String, detail: String },
    #[error("cannot read {path}: {source}")]
    Read { path: String, source: io::Error },
    #[error("invalid {path}: {detail}")]
    InvalidConfig { path: String, detail: String },
    #[error("the database of the catalog check is unavailable: {0}")]
    Database(String),
}

impl CheckError {
    pub fn read(path: &std::path::Path, source: io::Error) -> Self {
        Self::Read {
            path: path.display().to_string(),
            source,
        }
    }
}
