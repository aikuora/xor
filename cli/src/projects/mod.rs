//! Projects: creating one through the operation API with the OIDC providers it trusts, each
//! client's secret sealed so only the platform's credential store opens it, and the file that
//! remembers its id per platform, `xor/.xor/project.json`. Its public interface is what this file
//! re-exports.

mod adapters;
mod application;
mod domain;
mod ports;

pub use adapters::files::LocalFiles;
pub use adapters::hpke::HpkeSealer;
pub use adapters::operation::OperationApi;
pub use adapters::prompt::TerminalSecrets;
pub use application::{Ports, ProjectsError, create, project_id};
pub use domain::{NewProject, pair};
pub use ports::{Files, PortError};
