//! Sessions' turns before any module keeps sessions: no session has a model step under way, so the
//! record refuses every model call, and no turn waits to be queued again.

use std::future::ready;

use crate::database::Work;
use crate::ids::{AgentSessionId, ProjectId};

use super::super::domain::SessionStep;
use super::super::ports::{Pending, Turns};

/// The turns of a platform that keeps no sessions yet.
pub struct NoSessions;

impl Turns for NoSessions {
    fn current_model_step<'a>(
        &'a self,
        _work: &'a mut Work,
        _project: &'a ProjectId,
        _session: &'a AgentSessionId,
    ) -> Pending<'a, Option<(SessionStep, String)>> {
        Box::pin(ready(Ok(None)))
    }

    fn requeue<'a>(
        &'a self,
        _work: &'a mut Work,
        _project: &'a ProjectId,
        _session: &'a AgentSessionId,
    ) -> Pending<'a, ()> {
        Box::pin(ready(Ok(())))
    }
}

#[cfg(test)]
pub mod testing {
    //! Turns a test sets: the model step under way in each session, and each session queued again.

    use std::collections::HashMap;
    use std::future::ready;
    use std::sync::Mutex;

    use crate::database::Work;
    use crate::ids::{AgentSessionId, ProjectId};

    use super::super::super::domain::SessionStep;
    use super::super::super::ports::{Pending, Turns};

    #[derive(Default)]
    pub struct FakeTurns {
        steps: Mutex<HashMap<String, (String, String)>>,
        requeued: Mutex<Vec<String>>,
    }

    impl FakeTurns {
        /// `session`'s running turn has the model step `step` of `agent` under way.
        pub fn under_way(&self, session: &str, step: &str, agent: &str) {
            let under_way = (step.to_owned(), agent.to_owned());
            self.steps
                .lock()
                .unwrap()
                .insert(session.to_owned(), under_way);
        }

        /// Each session queued again, in order.
        pub fn requeued(&self) -> Vec<String> {
            self.requeued.lock().unwrap().clone()
        }
    }

    impl Turns for FakeTurns {
        fn current_model_step<'a>(
            &'a self,
            _work: &'a mut Work,
            _project: &'a ProjectId,
            session: &'a AgentSessionId,
        ) -> Pending<'a, Option<(SessionStep, String)>> {
            let steps = self.steps.lock().unwrap();
            let current = steps.get(session.as_str()).and_then(|(step, agent)| {
                SessionStep::model(step).map(|step| (step, agent.clone()))
            });
            Box::pin(ready(Ok(current)))
        }

        fn requeue<'a>(
            &'a self,
            _work: &'a mut Work,
            _project: &'a ProjectId,
            session: &'a AgentSessionId,
        ) -> Pending<'a, ()> {
            self.requeued.lock().unwrap().push(session.to_string());
            Box::pin(ready(Ok(())))
        }
    }
}
