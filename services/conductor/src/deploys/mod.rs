//! Deploys: each version a builder uploads, its build in `sandbox`, the manifest it reports read
//! into the project format, and the changes it makes to what was approved, which wait for a
//! project admin. Its public interface is what this file re-exports.

mod adapters;
mod application;
mod domain;
mod ports;
#[cfg(test)]
mod tests;

pub use adapters::console::router as platform_router;
pub use adapters::http::router as deploy_router;
pub use adapters::postgres::PgDeploys;
#[cfg(test)]
pub use adapters::schema::project_schema;
pub use adapters::work::router as internal_router;
#[cfg_attr(
    not(test),
    expect(
        unused_imports,
        reason = "the record route and the agent loop read it once they exist"
    )
)]
pub use application::newest_agent;
pub use application::{newest_uses, newest_uses_in};
