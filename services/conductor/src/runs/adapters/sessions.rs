//! The sessions a run's end moves, before any module keeps sessions: no run is started by one, so
//! none is told.

use std::future::ready;

use crate::database::Work;
use crate::ids::{AgentSessionId, ProjectId};

use super::super::ports::{Pending, Sessions};

/// The sessions of a platform that keeps none yet.
pub struct Sessionless;

impl Sessions for Sessionless {
    fn run_ended<'a>(
        &'a self,
        _work: &'a mut Work,
        _project: &'a ProjectId,
        _step: (&'a AgentSessionId, &'a str),
    ) -> Pending<'a, ()> {
        Box::pin(ready(Ok(())))
    }
}
