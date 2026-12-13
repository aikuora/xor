//! Projects: creating one through the operation API, and the file that remembers its id per
//! platform, `xor/.xor/project.json`. Its public interface is what this file re-exports.

mod adapters;
mod application;
mod domain;
mod ports;

pub use adapters::files::LocalFiles;
pub use adapters::operation::OperationApi;
pub use application::{ProjectsError, create, project_id};
pub use domain::NewProject;
pub use ports::{Files, PortError};
