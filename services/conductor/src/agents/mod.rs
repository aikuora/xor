//! Agents: an app's sessions with the agents of its project's newest version, each a sequence of
//! durable events, and the loop that takes each turn as far as it goes: it asks the model through
//! `egress`, runs the tools it chooses through the same Grant and approval as any tool call, and
//! keeps where it stands, so a turn survives the replica that took it. Its public interface is
//! this file; it owns `session` and `session_event` and reaches the other modules only through
//! theirs.

mod adapters;
mod application;
mod domain;
mod ports;

pub use adapters::egress::EgressModels;
pub use adapters::operation::router as operation_router;
pub use adapters::platform_router;
pub use adapters::postgres::PgAgents;
pub use adapters::serve::serve_turns;
pub use adapters::stream::{LiveTextBody, Streams};
pub use adapters::turns::SessionTurns;

#[cfg(test)]
mod tests;
