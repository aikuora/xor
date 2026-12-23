//! Deploys: each version a builder uploads, its build in `sandbox`, the component it builds, kept
//! with the version, the manifest it reports read into the project format, and the changes it
//! makes to what was approved, which wait for a project admin. Its public interface is what this
//! file re-exports.

mod adapters;
mod application;
mod domain;
mod ports;
#[cfg(test)]
mod tests;

pub use adapters::console::router as governance_router;
pub use adapters::http::router as deploy_router;
pub use adapters::postgres::PgDeploys;
#[cfg(test)]
pub use adapters::schema::project_schema;
pub use adapters::work::router as internal_router;
pub use application::{
    kept_component, newest_agent, newest_description_in, newest_providers, newest_uses,
    newest_uses_in,
};
pub use domain::{Reasoning, is_model_id, is_name};
