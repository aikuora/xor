//! The rules of the event feed, without I/O: what an event of a record entry holds, in `event`;
//! who reads which events, by which cursor; the one rule every cursor follows; and how long events
//! are kept.

mod event;

pub use event::{Event, Known, event_of};
#[cfg(test)]
pub use event::{Usage, type_of};

use crate::ids::{OperatorId, ProjectId};

/// The events a page holds when the reader names no limit, and the most it may name.
pub const PAGE_DEFAULT: u32 = 100;
pub const PAGE_MAX: u32 = 500;
/// The error a cursor retention passed is answered with.
pub const GONE: &str = "events.gone";

const DAY_SECONDS: u32 = 86_400;
const RETENTION_DAYS: u32 = 30;

/// Who reads the feed: an operator, every project's events it runs, by position; or one project
/// it runs, by `seq`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reader {
    Engine(OperatorId),
    Project(OperatorId, ProjectId),
}

impl Reader {
    pub fn operator(&self) -> &OperatorId {
        match self {
            Self::Engine(operator) | Self::Project(operator, _) => operator,
        }
    }
}

/// What the feed keeps for a reader at one moment: the highest cursor retention passed, the
/// oldest event kept, and the events after a cursor, each with its own.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Kept {
    pub floor: i64,
    pub oldest: Option<i64>,
    pub events: Vec<(i64, Event)>,
}

/// What a reader gets: the events after its cursor, and the cursor to read on from; or that
/// retention passed its cursor, with the oldest one kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Read {
    Page {
        events: Vec<(i64, Event)>,
        next: i64,
    },
    Gone {
        oldest: Option<i64>,
    },
}

/// What a reader at `cursor` gets of `kept`, which holds the events after `cursor`, or after the
/// floor without one. A cursor below the floor is gone; one at it or above is answered, even with
/// nothing after it; no cursor starts at the oldest event kept.
pub fn read(cursor: Option<i64>, kept: Kept) -> Read {
    match cursor {
        Some(cursor) if cursor < kept.floor => Read::Gone {
            oldest: kept.oldest,
        },
        _ => {
            let next = kept
                .events
                .last()
                .map_or(cursor.unwrap_or(kept.floor), |(at, _)| *at);
            Read::Page {
                events: kept.events,
                next,
            }
        }
    }
}

/// How long an event is kept after it is fed: 30 days unless the operator set another, at least a
/// day.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Retention(u32);

impl Retention {
    pub fn new(seconds: u32) -> Option<Self> {
        (seconds >= DAY_SECONDS).then_some(Self(seconds))
    }

    pub fn seconds(self) -> u32 {
        self.0
    }
}

impl Default for Retention {
    fn default() -> Self {
        Self(RETENTION_DAYS * DAY_SECONDS)
    }
}

#[cfg(test)]
mod tests;
