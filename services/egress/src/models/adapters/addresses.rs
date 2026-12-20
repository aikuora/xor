//! Where each kind of model provider is reached: its official address, unless the operator replaces
//! the whole table, which every provider of a kind shares. A builder never names an address, so a
//! key never travels anywhere its kind's table does not say.

use std::collections::BTreeMap;

use link::Url;
use protocol::ProviderKind;

/// Anthropic's Messages API, which rig reaches at `/v1/messages`.
pub const ANTHROPIC: &str = "https://api.anthropic.com";
/// `OpenAI`'s Responses API, which rig reaches at `/responses` below it.
pub const OPENAI: &str = "https://api.openai.com/v1";

/// The base URL of each kind egress reaches; a kind with none is not reached.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Addresses {
    anthropic: Option<String>,
    openai: Option<String>,
}

/// A table the operator set that is not one: a kind egress does not speak, or a base URL that is
/// not http or https without a query or a fragment.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("`{0}` is not a model provider's kind with an http or https base URL")]
pub struct InvalidAddress(pub String);

impl Addresses {
    /// Each kind at its official address.
    #[must_use]
    pub fn official() -> Self {
        Self {
            anthropic: Some(ANTHROPIC.to_owned()),
            openai: Some(OPENAI.to_owned()),
        }
    }

    /// The table `bases` sets, kind to base URL, in place of the official one.
    ///
    /// # Errors
    ///
    /// The first kind that, or whose base URL, is not valid.
    pub fn replaced(bases: &BTreeMap<String, String>) -> Result<Self, InvalidAddress> {
        let mut addresses = Self {
            anthropic: None,
            openai: None,
        };
        for (kind, base) in bases {
            let invalid = || InvalidAddress(kind.clone());
            let url = Url::parse(base).map_err(|_| invalid())?;
            let plain = matches!(url.scheme(), "http" | "https")
                && url.host_str().is_some()
                && url.query().is_none()
                && url.fragment().is_none();
            if !plain {
                return Err(invalid());
            }
            let slot = match ProviderKind::parse(kind).ok_or_else(invalid)? {
                ProviderKind::Anthropic => &mut addresses.anthropic,
                ProviderKind::Openai => &mut addresses.openai,
            };
            *slot = Some(base.trim_end_matches('/').to_owned());
        }
        Ok(addresses)
    }

    /// The base URL of `kind`, if it is reached.
    #[must_use]
    pub fn of(&self, kind: ProviderKind) -> Option<&str> {
        match kind {
            ProviderKind::Anthropic => self.anthropic.as_deref(),
            ProviderKind::Openai => self.openai.as_deref(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bases(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(kind, base)| ((*kind).to_owned(), (*base).to_owned()))
            .collect()
    }

    #[test]
    fn each_kind_is_reached_at_its_official_address_unless_the_table_is_replaced() {
        let official = Addresses::official();
        assert_eq!(official.of(ProviderKind::Anthropic), Some(ANTHROPIC));
        assert_eq!(official.of(ProviderKind::Openai), Some(OPENAI));
        let replaced = Addresses::replaced(&bases(&[("openai", "http://model:8080/v1/")])).unwrap();
        assert_eq!(
            replaced.of(ProviderKind::Openai),
            Some("http://model:8080/v1")
        );
        assert_eq!(replaced.of(ProviderKind::Anthropic), None);
    }

    #[test]
    fn a_kind_egress_does_not_speak_or_an_address_that_is_no_base_is_refused() {
        for refused in [
            [("azure", "https://azure.example")],
            [("anthropic", "file:///etc")],
            [("anthropic", "https://model.example/v1?key=1")],
            [("openai", "not a url")],
        ] {
            assert!(
                Addresses::replaced(&bases(&refused)).is_err(),
                "{refused:?}"
            );
        }
    }
}
