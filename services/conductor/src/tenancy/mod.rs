//! Tenancy: the operator's credential, the projects an operator makes, the identity providers each
//! trusts with the platform's client id there and whether its client secret is stored, the
//! invitation of its first tenant admin, and the credentials that let a builder deploy it for an
//! hour. `vault` keeps each client secret, sealed for the project's key; tenancy reaches it through
//! the `CredentialStore` port. Its public interface is what this file re-exports.

mod adapters;
mod application;
mod domain;
mod ports;
#[cfg(test)]
mod tests;

pub use adapters::http::router as operation_router;
pub use adapters::postgres::PgTenancy;
pub use adapters::vault::VaultApi;
/// What signing in through one of a project's providers asks of tenancy.
#[cfg_attr(
    not(test),
    expect(
        unused_imports,
        reason = "console's sign-in, not served yet, is its caller"
    )
)]
pub use application::{SignInRefusal, sign_in_client};
pub use application::{deploy_allowed, install, tenant_admins};
