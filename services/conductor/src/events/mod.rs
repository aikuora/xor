//! The engine's event feed: every numbered record entry, once it commits, copied as an event
//! without content and given its place in the whole engine, by one writer at a time; read by the
//! operator that runs its project, page by page or streamed, from a cursor retention has not
//! passed. Its public interface is what this file re-exports.

mod adapters;
mod application;
mod domain;
mod ports;
#[cfg(test)]
mod tests;

pub use adapters::http::router;
pub use adapters::postgres::PgEvents;
pub use adapters::stream::Feeds;
pub use adapters::writer::serve_feed;
pub use domain::Retention;
