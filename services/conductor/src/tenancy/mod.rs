//! Tenancy: the operator's credential, the projects an operator makes, the identity providers each
//! trusts with the platform's client id there and whether its client secret is stored, the
//! invitation of its first project admin and the project admins who redeemed one, and the
//! credentials that let a builder deploy it for an hour. `vault` keeps each client secret, sealed
//! for the project's key; tenancy reaches it through the `CredentialStore` port. Its public
//! interface is what this file re-exports.

mod adapters;
mod application;
mod domain;
mod ports;
#[cfg(test)]
mod tests;

pub use adapters::http::router as operation_router;
pub use adapters::postgres::PgTenancy;
/// What signing in to a project's console asks of tenancy.
pub use application::{
    SignInRefusal, is_project_admin, open_invitation, redeem, sign_in_client, trusted_issuers,
};
pub use application::{
    TenancyError, deploy_allowed, install, operated, project_admins, project_name,
};
pub use domain::Issuers;
