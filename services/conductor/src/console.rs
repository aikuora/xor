//! `console`'s built files, served from the platform's address under `/console/`: read once at
//! start from the folder the operator configures, each project's pages at `/console/<project>/`,
//! all of them the one `index.html`, whose own router draws the page. Every answer carries a
//! content security policy that lets the page run only the platform's own scripts and Trusted
//! Types, and refuses every frame.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use axum::Router;
use axum::body::Bytes;
use axum::extract::{Path as Route, State};
use axum::http::header::{
    CONTENT_SECURITY_POLICY, CONTENT_TYPE, REFERRER_POLICY, X_CONTENT_TYPE_OPTIONS, X_FRAME_OPTIONS,
};
use axum::http::{HeaderName, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;

use crate::ids::ProjectId;

/// The only sources `console` loads from, and no framing, no inline code and no other site.
pub const POLICY: &str = "default-src 'none'; script-src 'self'; style-src 'self'; font-src 'self'; img-src 'self'; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'; require-trusted-types-for 'script'; trusted-types 'none'";
/// The page every project's console path answers.
const INDEX: &str = "index.html";
const OPENER_POLICY: HeaderName = HeaderName::from_static("cross-origin-opener-policy");

/// The media type of each kind of file a build writes; any other is served as bytes.
const MEDIA: [(&str, &str); 11] = [
    ("html", "text/html; charset=utf-8"),
    ("js", "text/javascript; charset=utf-8"),
    ("mjs", "text/javascript; charset=utf-8"),
    ("css", "text/css; charset=utf-8"),
    ("json", "application/json"),
    ("svg", "image/svg+xml"),
    ("png", "image/png"),
    ("ico", "image/x-icon"),
    ("woff2", "font/woff2"),
    ("txt", "text/plain; charset=utf-8"),
    ("webmanifest", "application/manifest+json"),
];
const BYTES: &str = "application/octet-stream";

#[derive(Debug, thiserror::Error)]
pub enum ConsoleError {
    #[error("console's files cannot be read at {0}: {1}")]
    Read(String, std::io::Error),
    #[error("console's folder {0} has no index.html")]
    NoIndex(String),
}

/// One file, as it is served.
#[derive(Clone)]
struct File {
    bytes: Bytes,
    media: &'static str,
}

/// `console`'s built files, by their path below the folder.
#[derive(Clone)]
pub struct Files {
    files: Arc<BTreeMap<String, File>>,
}

fn media(path: &str) -> &'static str {
    let extension = path.rsplit_once('.').map(|(_, extension)| extension);
    MEDIA
        .iter()
        .find(|(known, _)| Some(*known) == extension)
        .map_or(BYTES, |(_, media)| media)
}

/// Every regular file below `folder`, by its path below `root` with `/` between names; links are
/// not followed, so nothing outside the folder is served.
fn walk(
    root: &Path,
    folder: &Path,
    files: &mut BTreeMap<String, File>,
) -> Result<(), ConsoleError> {
    let unreadable = |error| ConsoleError::Read(folder.display().to_string(), error);
    for entry in std::fs::read_dir(folder).map_err(unreadable)? {
        let path = entry.map_err(unreadable)?.path();
        let kind = std::fs::symlink_metadata(&path)
            .map_err(unreadable)?
            .file_type();
        if kind.is_dir() {
            walk(root, &path, files)?;
        } else if kind.is_file() {
            let name = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .components()
                .map(|part| part.as_os_str().to_string_lossy())
                .collect::<Vec<_>>()
                .join("/");
            let bytes = std::fs::read(&path).map_err(unreadable)?;
            let media = media(&name);
            files.insert(
                name,
                File {
                    bytes: Bytes::from(bytes),
                    media,
                },
            );
        }
    }
    Ok(())
}

impl Files {
    /// Reads every file below `folder`, which must hold `index.html`.
    ///
    /// # Errors
    ///
    /// When a file cannot be read, or there is no `index.html`.
    pub fn read(folder: &Path) -> Result<Self, ConsoleError> {
        let mut files = BTreeMap::new();
        walk(folder, folder, &mut files)?;
        if !files.contains_key(INDEX) {
            return Err(ConsoleError::NoIndex(folder.display().to_string()));
        }
        Ok(Self {
            files: Arc::new(files),
        })
    }

    /// The file a path below `/console/` answers: the page for a project's paths, else the file
    /// itself.
    fn find(&self, path: &str) -> Option<&File> {
        let first = path.split('/').next().unwrap_or_default();
        if ProjectId::parse(first).is_ok() {
            self.files.get(INDEX)
        } else {
            self.files.get(path)
        }
    }
}

/// The headers every file of `console` is served with.
fn served(file: &File) -> Response {
    let headers = [
        (CONTENT_TYPE, file.media),
        (CONTENT_SECURITY_POLICY, POLICY),
        (X_FRAME_OPTIONS, "DENY"),
        (OPENER_POLICY, "same-origin"),
        // A file is only ever what its media type says.
        (X_CONTENT_TYPE_OPTIONS, "nosniff"),
        // An invitation's token is in its page's address; no request from the page carries it.
        (REFERRER_POLICY, "no-referrer"),
    ];
    (headers, file.bytes.clone()).into_response()
}

async fn file(State(files): State<Files>, Route(path): Route<String>) -> Response {
    files
        .find(&path)
        .map_or_else(|| StatusCode::NOT_FOUND.into_response(), served)
}

/// The routes of `console`'s files.
pub fn router(files: Files) -> Router {
    Router::new()
        .route("/console/{*path}", get(file))
        .with_state(files)
}

#[cfg(test)]
mod tests;
