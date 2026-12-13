//! Templates from GitHub's archive of `main` of `aikuora/xor`: each `examples/<name>/xor/` is a
//! template, so a change merged there reaches the next `xor init` with no release of anything.

use std::collections::BTreeMap;
use std::io::Read;

use flate2::read::GzDecoder;
use link::{Link, Outgoing};
use tar::EntryType;
use tokio::sync::OnceCell;

use super::super::domain::{FilePath, Template, TemplateFile, TemplateName, one_line};
use super::super::ports::{PortError, Templates};

/// Where GitHub serves repositories' archives.
pub const BASE: &str = "https://codeload.github.com";
/// The archive of `main`, a gzipped tar whose single top folder holds the repository.
const ARCHIVE: &str = "/aikuora/xor/tar.gz/refs/heads/main";
/// The largest archive downloaded; it is about 350 KB.
const DOWNLOAD_MAX_BYTES: usize = 32 * 1024 * 1024;
const OK: u16 = 200;

/// How much of an archive is read before it is refused.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub downloaded_bytes: usize,
    pub unpacked_bytes: u64,
    pub entries: usize,
}

/// The limits of GitHub's archive.
const LIMITS: Limits = Limits {
    downloaded_bytes: DOWNLOAD_MAX_BYTES,
    unpacked_bytes: 128 * 1024 * 1024,
    entries: 5_000,
};

/// Each template's files, by name.
type Contents = BTreeMap<TemplateName, Vec<TemplateFile>>;

pub struct GitHubArchive {
    link: Link,
    limits: Limits,
    contents: OnceCell<Contents>,
}

impl GitHubArchive {
    /// Templates from the archive `link` reaches, `link` being based at [`BASE`] outside tests,
    /// downloading at most 32 MiB.
    pub fn new(link: Link) -> Self {
        Self::with_limits(link, LIMITS)
    }

    fn with_limits(link: Link, limits: Limits) -> Self {
        Self {
            link: link.with_answer_limit(limits.downloaded_bytes),
            limits,
            contents: OnceCell::new(),
        }
    }

    /// The archive's templates, downloaded once per command.
    async fn contents(&self) -> Result<&Contents, PortError> {
        self.contents
            .get_or_try_init(|| async {
                let outgoing = Outgoing {
                    method: "GET",
                    path: ARCHIVE,
                    bearer: None,
                    body: None,
                };
                let answer = self.link.send(outgoing).await.map_err(|error| {
                    PortError(format!("the templates could not be downloaded: {error}"))
                })?;
                if answer.status != OK {
                    return Err(PortError(format!(
                        "GitHub answered {} for the templates' archive",
                        answer.status
                    )));
                }
                read(&answer.body, self.limits)
            })
            .await
    }
}

impl Templates for GitHubArchive {
    async fn list(&self) -> Result<Vec<Template>, PortError> {
        Ok(self
            .contents()
            .await?
            .iter()
            .map(|(name, files)| Template {
                name: name.clone(),
                description: description(files),
            })
            .collect())
    }

    async fn files(&self, name: &TemplateName) -> Result<Option<Vec<TemplateFile>>, PortError> {
        Ok(self.contents().await?.get(name).cloned())
    }
}

/// The description in a template's `package.json`, as one line.
fn description(files: &[TemplateFile]) -> String {
    files
        .iter()
        .find(|file| file.path.to_string() == "package.json")
        .and_then(|file| serde_json::from_slice::<serde_json::Value>(&file.bytes).ok())
        .and_then(|manifest| manifest["description"].as_str().map(one_line))
        .unwrap_or_default()
}

/// The template and the path below its `xor/` of an archive's entry, when it is one:
/// `<top>/examples/<name>/xor/<path>`, never an absolute path.
fn place(entry: &str) -> Option<(TemplateName, FilePath)> {
    let mut names = entry.splitn(5, '/');
    names.next().filter(|top| !top.is_empty())?;
    if names.next()? != "examples" {
        return None;
    }
    let name = TemplateName::parse(names.next()?).ok()?;
    if names.next()? != "xor" {
        return None;
    }
    Some((name, FilePath::parse(names.next()?)?))
}

/// A reader that fails once more than its limit has been read through it.
struct Bounded<R> {
    inner: R,
    left: u64,
}

impl<R: Read> Read for Bounded<R> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        let count = self.inner.read(buffer)?;
        self.left = self
            .left
            .checked_sub(count as u64)
            .ok_or_else(|| std::io::Error::other("the archive unpacks past its limit"))?;
        Ok(count)
    }
}

/// Every template in a gzipped tar archive: the regular files under `examples/<name>/xor/` whose
/// path holds only plain names; any other entry is skipped. A template is kept only with its
/// `package.json`.
fn read(archive: &[u8], limits: Limits) -> Result<Contents, PortError> {
    let failed = |error: std::io::Error| PortError(format!("the templates' archive: {error}"));
    let unpacked = Bounded {
        inner: GzDecoder::new(archive),
        left: limits.unpacked_bytes,
    };
    let mut entries = tar::Archive::new(unpacked);
    let mut contents = Contents::new();
    for (index, entry) in entries.entries().map_err(failed)?.enumerate() {
        if index >= limits.entries {
            return Err(PortError(format!(
                "the templates' archive holds more than {} entries",
                limits.entries
            )));
        }
        let mut entry = entry.map_err(failed)?;
        if entry.header().entry_type() != EntryType::Regular {
            continue;
        }
        let Some((name, path)) = std::str::from_utf8(&entry.path_bytes())
            .ok()
            .and_then(place)
        else {
            continue;
        };
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).map_err(failed)?;
        contents
            .entry(name)
            .or_default()
            .push(TemplateFile { path, bytes });
    }
    contents.retain(|_, files| {
        files
            .iter()
            .any(|file| file.path.to_string() == "package.json")
    });
    Ok(contents)
}

#[cfg(test)]
mod tests;
