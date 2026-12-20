//! What a model call needs: `conductor`'s record, `vault`'s model keys and the providers.

use std::future::Future;

use protocol::{ModelCallRecord, Outcome};

use super::domain::{Ended, Key, ModelCall, ModelFailure, ModelProvider, ProviderKind, Said};

/// Why a port could not do its part: the same two ways a call's ports fail.
pub use crate::calls::PortError;

/// `conductor`'s record.
pub trait Records: Send + Sync + 'static {
    /// Records the model call before it leaves, and gives its entry; only `Ok` lets it leave.
    fn record(&self, call: &ModelCallRecord)
    -> impl Future<Output = Result<i64, PortError>> + Send;

    /// Records how the model call of `entry` ended.
    fn outcome(
        &self,
        entry: i64,
        outcome: &Outcome,
    ) -> impl Future<Output = Result<(), PortError>> + Send;
}

/// `vault`'s model keys.
pub trait Keys: Send + Sync + 'static {
    /// The key of the project's provider of that name and kind.
    fn key(
        &self,
        project_id: &str,
        provider: &ModelProvider,
    ) -> impl Future<Output = Result<Key, PortError>> + Send;
}

/// One call to a provider: its kind, the model, the key it carries, and the call.
pub struct Asking<'a> {
    pub kind: ProviderKind,
    pub model: &'a str,
    pub key: &'a Key,
    pub call: &'a ModelCall,
}

/// Who hears each thing a provider says, as it says it; it never waits.
pub trait Listener: Send + Sync {
    fn said(&self, said: Said);
}

/// What speaks each provider's API, by its kind.
pub trait Providers: Send + Sync + 'static {
    /// Whether a provider of `kind` has an address to be reached at.
    fn reaches(&self, kind: ProviderKind) -> bool;

    /// The provider's answer to `asking`, telling `listener` each piece as it arrives.
    fn complete<'a>(
        &'a self,
        asking: Asking<'a>,
        listener: &'a dyn Listener,
    ) -> impl Future<Output = Result<Ended, ModelFailure>> + Send + 'a;
}
