//! Identity: who signs in to a project's governance and how, and whom an app's end user is. It
//! owns the people a project knows, by issuer and subject; each sign-in at an OIDC provider while
//! it is under way; console's sessions, which keep the provider's tokens the browser never
//! receives; the governance clients the installer registered, the one-time codes their sign-ins
//! end with and the governance tokens those trade for, which hold no provider token; the admin
//! acts asked through either, each performed only after a sign-in made for it; and the token
//! exchange, which trades an end user's ID token for a platform token every end user's route
//! checks. A team project's admins sign in at the team issuer, with a client assertion signed with
//! the engine's own key, whose public half the operation API answers, and its role claim says who
//! they are. `egress` reaches the providers, `openidconnect` builds each sign-in's request and
//! verifies its ID token, `jsonwebtoken` checks an end user's ID token, signs and checks platform
//! and governance tokens and signs client assertions, and tenancy says who is a project admin and
//! which apps a project lists. Its public interface is what this file re-exports.

mod adapters;
mod application;
mod domain;
mod ports;
#[cfg(test)]
pub mod tests;

pub use adapters::answers::{Governor, governed};
pub use adapters::bearer::{Acting, Bearer, token_counts};
pub use adapters::clients::read_clients;
pub use adapters::egress::EgressApi;
pub use adapters::engine::{EngineKey, router as operation_router};
pub use adapters::http::{EmptyBody, router as governance_router};
pub use adapters::jwt::TokenKeys;
pub use adapters::postgres::PgIdentity;
pub use adapters::tokens::{Signing, router as platform_router};
pub use application::{
    ActingError, ApprovalMade, Caller, Console, EndUser, Governing, approvals, find_person,
};
pub use domain::{Address, Clients, Lifetime, TokenLifetime};

/// Keys made at test time, never written anywhere.
#[cfg(test)]
pub mod testing {
    pub use super::adapters::jwt::testing::{ProviderKey, key_line, keys};
}
