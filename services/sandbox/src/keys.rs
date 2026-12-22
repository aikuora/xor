//! The keys that tag a project's kept compiled components. The main process draws its own from the
//! operating system at start and gives each project process only its project's, derived from it,
//! on the process's standard input, so no key is in an argument, the environment or a file, and
//! one project's key tags nothing another project's process accepts. A key drawn after a restart
//! accepts nothing kept before it.

use std::io::{self, Read};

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

    /// The key's bytes, to hand to a project process.
    pub const fn bytes(&self) -> &[u8; KEY_BYTES] {
        &self.0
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
    fn two_drawn_keys_differ() {
        assert_ne!(Key::drawn().unwrap().bytes(), Key::drawn().unwrap().bytes());
    }
}
