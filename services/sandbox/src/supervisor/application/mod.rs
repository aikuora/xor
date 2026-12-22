//! Supervising: asking which projects have work and starting a process for each that has none.

use super::domain::to_start;
use super::ports::{PortError, WorkIndex, Workers};

/// The ports supervising needs, apart so the use case takes them as one.
pub struct Ports<I, W> {
    pub index: I,
    pub workers: W,
}

/// One round: starts a process for each project with work and none running; how many it started.
pub async fn supervise<I: WorkIndex, W: Workers>(
    ports: &mut Ports<I, W>,
) -> Result<usize, PortError> {
    let with_work = ports.index.projects_with_work().await?;
    let running = ports.workers.running();
    let chosen = to_start(&with_work, &running);
    for project in &chosen {
        ports.workers.start(project).await?;
    }
    Ok(chosen.len())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::future::{Future, ready};

    use super::*;

    struct FakeIndex(Vec<String>);

    impl WorkIndex for FakeIndex {
        fn projects_with_work(
            &self,
        ) -> impl Future<Output = Result<Vec<String>, PortError>> + Send {
            ready(Ok(self.0.clone()))
        }
    }

    /// Workers that run until told they exited.
    #[derive(Default)]
    struct FakeWorkers {
        alive: BTreeSet<String>,
        started: Vec<String>,
    }

    impl Workers for FakeWorkers {
        fn running(&mut self) -> BTreeSet<String> {
            self.alive.clone()
        }

        fn start(&mut self, project: &str) -> impl Future<Output = Result<(), PortError>> + Send {
            self.alive.insert(project.to_owned());
            self.started.push(project.to_owned());
            ready(Ok(()))
        }
    }

    const FIRST: &str = "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01";
    const SECOND: &str = "5d0c7a52-8e1f-4b3a-9c6d-2e7f1a0b3c94";

    #[tokio::test]
    async fn a_project_is_started_again_only_once_its_process_exited() {
        let mut ports = Ports {
            index: FakeIndex(vec![FIRST.to_owned(), SECOND.to_owned()]),
            workers: FakeWorkers::default(),
        };
        assert_eq!(supervise(&mut ports).await.unwrap(), 2);
        assert_eq!(supervise(&mut ports).await.unwrap(), 0);
        ports.workers.alive.remove(FIRST);
        assert_eq!(supervise(&mut ports).await.unwrap(), 1);
        assert_eq!(ports.workers.started, [FIRST, SECOND, FIRST]);
    }
}
