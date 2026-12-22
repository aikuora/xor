//! Interface trees: the declarative tree a person is shown, kept by the platform with its version,
//! which an app draws with its own components and answers by a node and that version. An approval's
//! tree is built once, from its step's declaration, its facts and the texts the builder wrote; it is
//! shown in the session whose run waits, or through the approval's route, and neither the model nor
//! a tool writes it. Its schema in the platform API is generated from its types. Its public
//! interface is what this file re-exports.

mod adapters;
mod application;
mod domain;
mod ports;

pub use adapters::postgres::PgTrees;
pub use application::{newest_tree, show_tree};
pub use domain::{Action, InterfaceTree, Shown, Travel, example_tree, shown_facts};
