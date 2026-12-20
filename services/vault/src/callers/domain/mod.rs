//! The units that call vault, each known by the hash of its service key, so a key is compared
//! without being kept.

/// A unit that calls vault.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Caller {
    /// Stores and deletes sealed credentials, and reads each project's public key.
    Conductor,
    /// Opens one credential for a call or a code exchange.
    Egress,
}

/// The hash of a service key.
#[derive(Clone, PartialEq, Eq)]
pub struct KeyHash(pub Vec<u8>);

/// Every caller, by the hash of its key.
#[derive(Clone)]
pub struct Callers {
    known: [(Caller, KeyHash); 2],
}

impl Callers {
    /// The callers with these keys' hashes; `None` when both are the same key, which could not
    /// tell one caller from the other.
    pub fn new(conductor: KeyHash, egress: KeyHash) -> Option<Self> {
        (conductor != egress).then_some(Self {
            known: [(Caller::Conductor, conductor), (Caller::Egress, egress)],
        })
    }

    /// The caller whose key hashes to `presented`, if any.
    pub fn identify(&self, presented: &KeyHash) -> Option<Caller> {
        self.known
            .iter()
            .find(|(_, hash)| hash == presented)
            .map(|(caller, _)| *caller)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hash(byte: u8) -> KeyHash {
        KeyHash(vec![byte; 32])
    }

    #[test]
    fn a_caller_is_known_by_its_keys_hash_only() {
        let callers = Callers::new(hash(1), hash(2)).unwrap();
        assert_eq!(callers.identify(&hash(1)), Some(Caller::Conductor));
        assert_eq!(callers.identify(&hash(2)), Some(Caller::Egress));
        assert_eq!(callers.identify(&hash(3)), None);
    }

    #[test]
    fn two_callers_never_share_a_key() {
        assert!(Callers::new(hash(1), hash(1)).is_none());
    }
}
