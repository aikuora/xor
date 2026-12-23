//! What egress keeps of each provider, and when it asks the provider again. A provider's endpoints
//! and key set are kept 5 minutes; a key id the kept set lacks makes egress ask again, but a
//! provider is asked at most once a minute, so tokens naming unknown keys cannot make egress fetch
//! without end, and a provider that fails is not asked on every request.

use serde_json::{Map, Value};

use super::discovery::Endpoints;

/// How long a provider's endpoints and key set are kept, in seconds.
pub const KEPT_SECONDS: u64 = 5 * 60;
/// The least time between two fetches from one provider, in seconds.
pub const REFETCH_SECONDS: u64 = 60;

/// A moment on the clock's own scale, in whole seconds; only the time between two moments means
/// anything.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Moment(pub u64);

impl Moment {
    /// The seconds from `earlier` to this moment, none when `earlier` is later.
    fn since(self, earlier: Self) -> u64 {
        self.0.saturating_sub(earlier.0)
    }
}

/// A provider's JSON Web Key Set as it published it: an object whose `keys` is an array.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeySet(Map<String, Value>);

impl KeySet {
    #[must_use]
    pub fn new(document: Map<String, Value>) -> Option<Self> {
        document
            .get("keys")
            .is_some_and(Value::is_array)
            .then_some(Self(document))
    }

    /// Whether a key of the set has the key id `kid`.
    pub fn has(&self, kid: &str) -> bool {
        self.0
            .get("keys")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .any(|key| key.get("kid").and_then(Value::as_str) == Some(kid))
    }

    pub fn into_document(self) -> Map<String, Value> {
        self.0
    }
}

/// A provider's endpoints and key set, fetched at one moment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Known {
    pub endpoints: Endpoints,
    pub keys: KeySet,
    pub fetched: Moment,
}

/// What to do for one request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// Answer what is kept.
    Kept(Known),
    /// Fetch from the provider.
    Fetch,
    /// Answer that the provider cannot be asked now: nothing fresh is kept, and it was asked less
    /// than a minute ago.
    Wait,
}

/// What egress keeps of one provider: what it last fetched, and when it last asked.
#[derive(Debug, Default)]
pub struct Cache {
    known: Option<Known>,
    asked: Option<Moment>,
}

impl Cache {
    /// The step for a request at `now`, naming `kid` when a token to verify named a key. What is
    /// kept is answered while it is fresh and holds that key; otherwise the provider is asked,
    /// unless it was asked less than a minute ago, when what is kept is answered while it is fresh.
    #[must_use]
    pub fn step(&self, kid: Option<&str>, now: Moment) -> Step {
        let fresh = self
            .known
            .as_ref()
            .filter(|known| now.since(known.fetched) < KEPT_SECONDS);
        if let Some(known) = fresh
            && kid.is_none_or(|kid| known.keys.has(kid))
        {
            return Step::Kept(known.clone());
        }
        let recent = self
            .asked
            .is_some_and(|asked| now.since(asked) < REFETCH_SECONDS);
        match (recent, fresh) {
            (false, _) => Step::Fetch,
            (true, Some(known)) => Step::Kept(known.clone()),
            (true, None) => Step::Wait,
        }
    }

    /// Notes that the provider is asked at `now`, whatever it answers.
    pub fn asked(&mut self, now: Moment) {
        self.asked = Some(now);
    }

    pub fn keep(&mut self, known: Known) {
        self.known = Some(known);
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::discovery::{ClientAuth, SignIn};
    use super::*;

    fn keys(kids: &[&str]) -> KeySet {
        let keys: Vec<Value> = kids.iter().map(|kid| json!({"kid": kid})).collect();
        let Value::Object(document) = json!({"keys": keys}) else {
            unreachable!()
        };
        KeySet::new(document).unwrap()
    }

    fn known(at: u64) -> Known {
        Known {
            endpoints: Endpoints {
                sign_in: Some(SignIn {
                    authorization: "https://accounts.example/authorize".to_owned(),
                    token: "/token".to_owned(),
                    token_endpoint: "https://accounts.example/token".to_owned(),
                    auth: ClientAuth::Basic,
                }),
                keys: "/keys".to_owned(),
            },
            keys: keys(&["one"]),
            fetched: Moment(at),
        }
    }

    /// A cache that fetched at `at`.
    fn fetched(at: u64) -> Cache {
        let mut cache = Cache::default();
        cache.asked(Moment(at));
        cache.keep(known(at));
        cache
    }

    #[test]
    fn a_key_set_is_an_object_whose_keys_is_an_array() {
        assert!(keys(&["one", "two"]).has("two"));
        assert!(!keys(&["one"]).has("two"));
        for refused in [json!({}), json!({"keys": {}}), json!({"keys": "one"})] {
            let Value::Object(document) = refused else {
                unreachable!()
            };
            assert!(KeySet::new(document).is_none());
        }
    }

    #[test]
    fn nothing_kept_is_fetched() {
        assert_eq!(Cache::default().step(None, Moment(0)), Step::Fetch);
    }

    #[test]
    fn what_is_kept_lasts_five_minutes() {
        let cache = fetched(1000);
        assert_eq!(
            cache.step(None, Moment(1000 + 299)),
            Step::Kept(known(1000))
        );
        assert_eq!(
            cache.step(Some("one"), Moment(1299)),
            Step::Kept(known(1000))
        );
        assert_eq!(cache.step(None, Moment(1000 + 300)), Step::Fetch);
    }

    #[test]
    fn an_unknown_key_id_fetches_at_most_once_a_minute() {
        let cache = fetched(1000);
        for second in [1000, 1030, 1059] {
            assert_eq!(
                cache.step(Some("rotated"), Moment(second)),
                Step::Kept(known(1000)),
                "{second}"
            );
        }
        assert_eq!(cache.step(Some("rotated"), Moment(1060)), Step::Fetch);
    }

    #[test]
    fn a_key_the_provider_removed_is_answered_for_at_most_five_minutes() {
        let cache = fetched(1000);
        assert_eq!(
            cache.step(Some("one"), Moment(1299)),
            Step::Kept(known(1000))
        );
        assert_eq!(cache.step(Some("one"), Moment(1300)), Step::Fetch);
        let mut failing = fetched(1000);
        failing.asked(Moment(1290));
        assert_eq!(failing.step(Some("one"), Moment(1300)), Step::Wait);
    }

    #[test]
    fn a_provider_that_failed_is_not_asked_again_within_a_minute() {
        let mut cache = Cache::default();
        cache.asked(Moment(0));
        assert_eq!(cache.step(None, Moment(59)), Step::Wait);
        assert_eq!(cache.step(None, Moment(60)), Step::Fetch);
        let mut stale = fetched(0);
        stale.asked(Moment(400));
        assert_eq!(stale.step(None, Moment(420)), Step::Wait);
    }

    #[test]
    fn a_clock_that_goes_back_counts_no_time() {
        let cache = fetched(1000);
        assert_eq!(
            cache.step(Some("rotated"), Moment(10)),
            Step::Kept(known(1000))
        );
    }
}
