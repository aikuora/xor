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
    #[error("cannot use the file {path}: {source}")]
    File { path: String, source: io::Error },
    #[error("invalid {path}: {detail}")]
    InvalidConfig { path: String, detail: String },
    #[error("the catalog check's database failed: {0}")]
    Database(String),
    #[error("cannot work out the SDK's next release: {0}")]
    NextRelease(String),
}

impl CheckError {
    pub fn file(path: &std::path::Path, source: io::Error) -> Self {
        Self::File {
            path: path.display().to_string(),
            source,
        }
    }
}
