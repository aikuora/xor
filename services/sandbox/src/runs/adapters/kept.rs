//! A project's compiled component, kept in the project's own folder, so a project process started
//! after idling loads it instead of compiling, and without reading the component again. A kept file
//! is named by the SHA-256 of the project's component and of Wasmtime's compatibility hash, and
//! holds the HMAC-SHA256, under the project's key, of that name and the compiled bytes, then those
//! bytes. A file is deserialized only once its tag checks, so only bytes this sandbox compiled for
//! this project and an engine like this one, since it started, ever load; any other is removed, and
//! the component compiled and kept again. The folder holds only the file kept last.

use std::hash::{Hash as _, Hasher};
use std::io::{self, Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use hmac::Mac as _;
use sha2::{Digest as _, Sha256};
use wasmtime::Engine;
use wasmtime::component::Component;

use crate::digest::{hex, sha256};
use crate::keys::{Key, Tagger};

/// The bytes of the tag a kept file starts with.
const TAG_BYTES: usize = 32;
/// The largest kept file read: a compiled component is a fraction of it, so a larger one is not
/// this sandbox's.
const KEPT_MAX_BYTES: u64 = 512 * 1024 * 1024;
/// What a kept file is called while it is written, before it is renamed into place.
const PARTIAL: &str = "partial";

/// The kept components of one project.
#[derive(Clone)]
pub struct Kept {
    folder: PathBuf,
    key: Key,
    /// Held while a file is kept and the others removed: two runs that compile at once would
    /// otherwise each remove the other's file, and the folder would keep none.
    keeping: Arc<Mutex<()>>,
}

impl Kept {
    /// The kept components of the project whose own folder is `folder`, tagged with its `key`.
    pub fn new(folder: PathBuf, key: Key) -> Self {
        Self {
            folder,
            key,
            keeping: Arc::new(Mutex::new(())),
        }
    }

    /// Removes everything in `folder`, every project's kept components, as the main process does
    /// at start before any project process: its key is new, so nothing kept before could load, and
    /// a tag that fails after is never a leftover. A link is removed, never followed.
    pub fn empty(folder: &Path) -> io::Result<()> {
        for entry in std::fs::read_dir(folder)? {
            let entry = entry?;
            if entry.file_type()?.is_dir() {
                std::fs::remove_dir_all(entry.path())?;
            } else {
                std::fs::remove_file(entry.path())?;
            }
        }
        Ok(())
    }

    /// `component`, the bytes of the project's component, ready to run in `engine`: its kept file
    /// when that loads; otherwise compiled, then kept.
    pub fn load(&self, engine: &Engine, component: &[u8]) -> wasmtime::Result<Component> {
        let digest = sha256(component);
        match self.find(engine, &digest) {
            Some(kept) => Ok(kept),
            None => self.compile(engine, &digest, component),
        }
    }

    /// The component whose SHA-256 is `digest`, in lowercase hexadecimal, from its kept file, when
    /// one is kept for `engine` and loads.
    pub fn find(&self, engine: &Engine, digest: &str) -> Option<Component> {
        self.found(engine, &name(engine, digest)?)
    }

    /// `component` compiled for `engine`, then kept under `digest`, which the caller checked is its
    /// SHA-256, in lowercase hexadecimal.
    pub fn compile(
        &self,
        engine: &Engine,
        digest: &str,
        component: &[u8],
    ) -> wasmtime::Result<Component> {
        let compiled = Component::new(engine, component)?;
        if let Some(name) = name(engine, digest) {
            // A component that cannot be kept still runs; the next process compiles it again.
            let _kept = self.keep(&name, &compiled);
        }
        Ok(compiled)
    }

    /// The component kept as `name`, when its file's tag checks and it deserializes. A file that
    /// does not is removed, so it is never read again.
    fn found(&self, engine: &Engine, name: &str) -> Option<Component> {
        let path = self.folder.join(name);
        let loaded = read(&path).ok().and_then(|file| {
            let checked = self.checked(name, &file)?;
            deserialize(engine, checked).ok()
        });
        if loaded.is_none() {
            // Nothing there is fine, and a file that cannot be removed is replaced by the keep
            // that follows.
            let _removed = std::fs::remove_file(&path);
        }
        loaded
    }

    /// The compiled bytes of `file` when its tag is the one the project's key makes over `name`
    /// and them.
    fn checked<'a>(&self, name: &str, file: &'a [u8]) -> Option<Checked<'a>> {
        let (tag, compiled) = file.split_at_checked(TAG_BYTES)?;
        self.tagger(name, compiled).verify_slice(tag).ok()?;
        Some(Checked(compiled))
    }

    fn tagger(&self, name: &str, compiled: &[u8]) -> Tagger {
        self.key
            .tagger()
            .chain_update(name.as_bytes())
            .chain_update(compiled)
    }

    /// Keeps `component` as `name`, then removes every other file of the project's folder, so
    /// earlier versions do not pile up.
    fn keep(&self, name: &str, component: &Component) -> io::Result<()> {
        let compiled = component.serialize().map_err(io::Error::other)?;
        let _keeping = self.keeping.lock().unwrap_or_else(PoisonError::into_inner);
        self.write(name, &compiled)?;
        for entry in std::fs::read_dir(&self.folder)? {
            let entry = entry?;
            if entry.file_name() != name {
                std::fs::remove_file(entry.path())?;
            }
        }
        Ok(())
    }

    /// Writes the file of `name`: its tag, then `compiled`, written whole beside it and renamed
    /// into place, so no process reads it half written.
    fn write(&self, name: &str, compiled: &[u8]) -> io::Result<()> {
        let tag = self.tagger(name, compiled).finalize().into_bytes();
        std::fs::create_dir_all(&self.folder)?;
        let partial = self.folder.join(format!("{name}.{PARTIAL}"));
        let mut file = std::fs::File::create(&partial)?;
        file.write_all(&tag)?;
        file.write_all(compiled)?;
        drop(file);
        std::fs::rename(&partial, self.folder.join(name))
    }
}

/// Compiled bytes whose tag checked: what this sandbox serialized for this project, with an
/// engine of the compatibility hash their name holds, since it started.
#[derive(Clone, Copy)]
struct Checked<'a>(&'a [u8]);

/// The component `checked` holds.
#[expect(
    unsafe_code,
    reason = "Wasmtime runs deserialized bytes as native code without checking them; these passed a tag only this sandbox's key for this project makes, over the bytes it serialized itself and a name holding its engine's compatibility hash"
)]
fn deserialize(engine: &Engine, checked: Checked<'_>) -> wasmtime::Result<Component> {
    // SAFETY: `Checked` is made only by `Kept::checked`, once the tag proves these are the bytes
    // `Component::serialize` gave in this sandbox for this project, in an engine whose
    // compatibility hash is the one in their name; Wasmtime refuses any other engine's itself.
    unsafe { Component::deserialize(engine, checked.0) }
}

/// The name of the kept file for `engine` of the component whose SHA-256 is `digest`: that SHA-256
/// and the one of the engine's compatibility hash, in lowercase hex, apart by `-`; none when
/// `digest` is not 64 lowercase hexadecimal digits. Every name has the same length, so a name and
/// the bytes after it in a tag cannot be read another way, and none leads out of the folder.
fn name(engine: &Engine, digest: &str) -> Option<String> {
    if !protocol::is_sha256(digest) {
        return None;
    }
    let mut compatibility = Sha256Hasher::default();
    engine
        .precompile_compatibility_hash()
        .hash(&mut compatibility);
    Some(format!("{digest}-{}", hex(&compatibility.0.finalize())))
}

/// A `Hasher` that passes every byte it is given to SHA-256, so a `Hash` gives the same digest in
/// every process, as no seeded hasher does.
#[derive(Default)]
struct Sha256Hasher(Sha256);

impl Hasher for Sha256Hasher {
    fn write(&mut self, bytes: &[u8]) {
        self.0.update(bytes);
    }

    fn finish(&self) -> u64 {
        let digest = self.0.clone().finalize();
        let mut first = [0; 8];
        first.copy_from_slice(&digest[..8]);
        u64::from_le_bytes(first)
    }
}

/// The file at `path`, refused when it is over `KEPT_MAX_BYTES`.
fn read(path: &Path) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(KEPT_MAX_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > KEPT_MAX_BYTES {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "too large"));
    }
    Ok(bytes)
}
