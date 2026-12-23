//! Tenancy: the operator's credential, the projects an operator makes, each governed through
//! invitations or by the builder's team, the identity providers each trusts with the platform's
//! client id there and whether its client secret is stored, the invitation of an invitation
//! project's first project admin and the project admins who redeemed one, a team project's admins
//! by the team issuer's role claim, the credentials that let a builder deploy it for an hour, each
//! naming the person it deploys for or no one, whom identity finds or adds, and the apps each
//! provider lists, which end users reach the project through. `vault` keeps each client secret,
//! sealed for the project's key; tenancy reaches it through the `CredentialStore` port. Its public
//! interface is what this file re-exports.

mod adapters;
mod application;
mod domain;
mod ports;
#[cfg(test)]
mod tests;

pub use adapters::console::router as governance_router;
pub use adapters::http::{operated_by, operated_project, operating, router as operation_router};
pub use adapters::postgres::{PgTenancy, operator_of};
/// What signing in to a project's console asks of tenancy.
pub use application::{
    SignInRefusal, is_project_admin, is_team_project, keep_claim, open_invitation, redeem,
    sign_in_client, trusted_issuers,
};
/// What the apps a project trusts are, as acts add and remove them and the token exchange knows
/// them.
pub use application::{add_app, app_added, authenticated_app, remove_app};
pub use application::{deploy_credential, install, project_admins, project_name};
pub use domain::{AppRefusal, Issuers, Provider, is_app};
