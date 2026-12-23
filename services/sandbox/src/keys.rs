//! A project process's keys. The main process gives each project process only its project's, on
//! the process's standard input, so no key is in an argument, the environment or a file:
//! - the key that tags the project's kept compiled components, derived from the main process's
//!   own, drawn from the operating system at start, so one project's key tags nothing another
//!   project's process accepts, and a key drawn after a restart accepts nothing kept before it;
//! - the project's own key to `conductor`, derived from `sandbox`'s key to `conductor`, which only
//!   the main process holds, so `conductor` takes it only on its project's routes.

use std::io::{self, Read};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hmac::{Hmac, KeyInit as _, Mac as _};
use sha2::Sha256;

/// The bytes of every key.
pub const KEY_BYTES: usize = 32;
/// SHA-256's block, which HMAC fills with zeros after a shorter key.
const BLOCK_BYTES: usize = 64;
/// The operating system's random source.
const RANDOM: &str = "/dev/urandom";

/// HMAC-SHA256, which tags with a key.
pub type Tagger = Hmac<Sha256>;

/// A key of `KEY_BYTES`, which nothing prints.
#[derive(Clone)]
pub struct Key([u8; KEY_BYTES]);

impl Key {
    /// A new key from the operating system's random source, since no random-number library is
    /// agreed.
    pub fn drawn() -> io::Result<Self> {
        let mut key = [0; KEY_BYTES];
        std::fs::File::open(RANDOM)?.read_exact(&mut key)?;
        Ok(Self(key))
    }

    /// Exactly `KEY_BYTES` from `source`, which must end after them, as a project process's
    /// standard input does once the main process wrote its key.
    pub fn read(mut source: impl Read) -> io::Result<Self> {
        let mut key = [0; KEY_BYTES];
        source.read_exact(&mut key)?;
        if source.read(&mut [0; 1])? != 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "more than a key",
            ));
        }
        Ok(Self(key))
    }

    /// The key of `project`: the HMAC-SHA256 of its id under this key.
    pub fn of_project(&self, project: &str) -> Self {
        let tag = self.tagger().chain_update(project.as_bytes()).finalize();
        let mut key = [0; KEY_BYTES];
        key.copy_from_slice(&tag.into_bytes());
        Self(key)
    }

    /// An HMAC-SHA256 under this key. The key is given as the whole block HMAC fills it to, the
    /// same MAC through the constructor that cannot fail.
    pub fn tagger(&self) -> Tagger {
        let mut block = [0; BLOCK_BYTES];
        block[..KEY_BYTES].copy_from_slice(&self.0);
        Tagger::new(&block.into())
    }

    /// The key's bytes, which only tests see: a project process gets them through `ProjectKeys`.
    #[cfg(test)]
    pub const fn bytes(&self) -> &[u8; KEY_BYTES] {
        &self.0
    }

    /// The key as a bearer credential: its bytes in unpadded base64url.
    pub fn bearer(&self) -> String {
        URL_SAFE_NO_PAD.encode(self.0)
    }
}

/// `sandbox`'s key to `conductor`, as the main process reads it from its file: the root of every
/// project's own key to `conductor`, which derives the same ones.
pub struct ConductorRoot(Tagger);

impl ConductorRoot {
    /// The root that is `key`, the text of its file; `None` if HMAC refuses it, which it does for
    /// no length.
    pub fn new(key: &str) -> Option<Self> {
        Tagger::new_from_slice(key.as_bytes()).ok().map(Self)
    }

    /// The own key of `project` to `conductor`: the HMAC-SHA256 of its id, as text, under the root.
    pub fn of_project(&self, project: &str) -> Key {
        let tag = self.0.clone().chain_update(project.as_bytes()).finalize();
        let mut key = [0; KEY_BYTES];
        key.copy_from_slice(&tag.into_bytes());
        Key(key)
    }
}

/// What a project process gets on its standard input: the key that tags its kept components, then
/// its project's own key to `conductor`.
pub struct ProjectKeys {
    pub kept: Key,
    pub conductor: Key,
}

impl ProjectKeys {
    /// Exactly both keys from `source`, which must end after them, as a project process's standard
    /// input does once the main process wrote them.
    pub fn read(mut source: impl Read) -> io::Result<Self> {
        let mut kept = [0; KEY_BYTES];
        source.read_exact(&mut kept)?;
        let conductor = Key::read(source)?;
        Ok(Self {
            kept: Key(kept),
            conductor,
        })
    }

    /// Both keys' bytes, in the order `read` takes them.
    pub fn bytes(&self) -> [u8; 2 * KEY_BYTES] {
        let mut bytes = [0; 2 * KEY_BYTES];
        bytes[..KEY_BYTES].copy_from_slice(&self.kept.0);
        bytes[KEY_BYTES..].copy_from_slice(&self.conductor.0);
        bytes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIRST: &str = "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01";
    const SECOND: &str = "5d0c7a52-8e1f-4b3a-9c6d-2e7f1a0b3c94";

    fn key(byte: u8) -> Key {
        Key::read(&[byte; KEY_BYTES][..]).unwrap()
    }

    #[test]
    fn a_project_process_reads_exactly_one_key() {
        assert_eq!(key(7).bytes(), &[7; KEY_BYTES]);
        assert!(Key::read(&[7; KEY_BYTES - 1][..]).is_err());
        assert!(Key::read(&[7; KEY_BYTES + 1][..]).is_err());
        assert!(Key::read(&[][..]).is_err());
    }

    #[test]
    fn each_project_gets_its_own_key_from_the_main_one() {
        let main = key(1);
        assert_eq!(
            main.of_project(FIRST).bytes(),
            main.of_project(FIRST).bytes()
        );
        assert_ne!(
            main.of_project(FIRST).bytes(),
            main.of_project(SECOND).bytes()
        );
        assert_ne!(
            main.of_project(FIRST).bytes(),
            key(2).of_project(FIRST).bytes()
        );
        assert_ne!(main.of_project(FIRST).bytes(), main.bytes());
    }

    #[test]
    fn the_tagger_is_hmac_sha256_under_the_key_itself() {
        let main = key(9);
        let plain = Tagger::new_from_slice(main.bytes()).unwrap();
        assert_eq!(
            main.tagger().chain_update(FIRST).finalize().into_bytes(),
            plain.chain_update(FIRST).finalize().into_bytes()
        );
    }

    #[test]
    fn a_project_process_reads_exactly_its_two_keys_in_order() {
        let keys = ProjectKeys {
            kept: key(4),
            conductor: key(5),
        };
        let read = ProjectKeys::read(&keys.bytes()[..]).unwrap();
        assert_eq!(read.kept.bytes(), &[4; KEY_BYTES]);
        assert_eq!(read.conductor.bytes(), &[5; KEY_BYTES]);
        assert!(ProjectKeys::read(&[4; KEY_BYTES][..]).is_err());
        assert!(ProjectKeys::read(&[4; 2 * KEY_BYTES - 1][..]).is_err());
        assert!(ProjectKeys::read(&[4; 2 * KEY_BYTES + 1][..]).is_err());
    }

    #[test]
    fn a_project_s_key_to_conductor_is_the_hmac_of_its_id_under_sandbox_s_key() {
        let root = ConductorRoot::new("sandbox-work-key").unwrap();
        let expected = Tagger::new_from_slice(b"sandbox-work-key")
            .unwrap()
            .chain_update(FIRST.as_bytes())
            .finalize()
            .into_bytes();
        assert_eq!(root.of_project(FIRST).bytes()[..], expected[..]);
        assert_ne!(
            root.of_project(FIRST).bytes(),
            root.of_project(SECOND).bytes()
        );
        assert_eq!(
            root.of_project(FIRST).bearer(),
            URL_SAFE_NO_PAD.encode(expected)
        );
        assert_eq!(root.of_project(FIRST).bearer().len(), 43);
    }

    #[test]
    fn two_drawn_keys_differ() {
        assert_ne!(Key::drawn().unwrap().bytes(), Key::drawn().unwrap().bytes());
    }
}
