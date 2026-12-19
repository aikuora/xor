//! Identity: who signs in to a project's `console` and how. It owns the people a project knows, by
//! issuer and subject; each sign-in at an OIDC provider while it is under way; console's sessions,
//! which keep the provider's tokens the browser never receives; and the admin acts asked in them,
//! each performed only after a sign-in made for it. `egress` reaches the providers, `openidconnect`
//! builds each request and verifies each ID token, and tenancy says who is a project admin. Its
//! public interface is what this file re-exports.

mod adapters;
mod application;
mod domain;
mod ports;
#[cfg(test)]
pub mod tests;

pub use adapters::answers::{ProjectAdmin, console_admin};
pub use adapters::egress::EgressApi;
pub use adapters::http::{EmptyBody, router as platform_router};
pub use adapters::postgres::PgIdentity;
pub use application::{ApprovalMade, Console, approvals};
pub use domain::{Address, Lifetime};
