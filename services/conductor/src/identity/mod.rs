//! Identity: who signs in to a project's `console` and how, and whom an app's end user is. It owns
//! the people a project knows, by issuer and subject; each sign-in at an OIDC provider while it is
//! under way; console's sessions, which keep the provider's tokens the browser never receives; the
//! admin acts asked in them, each performed only after a sign-in made for it; and the token
//! exchange, which trades an end user's ID token for a platform token every end user's route
//! checks. `egress` reaches the providers, `openidconnect` builds each console sign-in's request
//! and verifies its ID token, `jsonwebtoken` checks an end user's ID token and signs and checks
//! platform tokens, and tenancy says who is a project admin and which apps a project lists. Its
//! public interface is what this file re-exports.

mod adapters;
mod application;
mod domain;
mod ports;
#[cfg(test)]
pub mod tests;

pub use adapters::answers::{ProjectAdmin, console_admin};
pub use adapters::bearer::{Acting, Bearer, token_counts};
pub use adapters::egress::EgressApi;
pub use adapters::http::{EmptyBody, router as governance_router};
pub use adapters::jwt::TokenKeys;
pub use adapters::postgres::PgIdentity;
pub use adapters::tokens::{Signing, router as platform_router};
pub use application::{ActingError, ApprovalMade, Caller, Console, EndUser, approvals};
pub use domain::{Address, Lifetime, TokenLifetime};

/// Keys made at test time, never written anywhere.
#[cfg(test)]
pub mod testing {
    pub use super::adapters::jwt::testing::{ProviderKey, key_line, keys};
}
