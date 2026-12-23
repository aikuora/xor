//! Running a project's runs at once: take each while one more is admitted, run its tool as a task
//! of its own, and report how it ended as soon as it ends.

use std::sync::Arc;
use std::time::Instant;

use tokio::task::JoinSet;

use super::domain::{Admission, Finished, Parallelism, Work};
use super::ports::{CallRoute, Egress, Exits, PortError, ToolRuntime, WorkSource};

/// The ports running work needs, apart so the use case takes them as one.
pub struct Ports<W, T, C, E> {
    pub work: W,
    pub runtime: T,
    pub exits: Exits<C, E>,
}

/// A project process's runs in flight, each a task of its own, within its bounds.
pub struct Running<W, T, C, E> {
    ports: Arc<Ports<W, T, C, E>>,
    admission: Admission,
    tasks: JoinSet<()>,
}

impl<W, T, C, E> Running<W, T, C, E>
where
    W: WorkSource + 'static,
    T: ToolRuntime + 'static,
    C: CallRoute,
    E: Egress,
{
    pub fn new(ports: Ports<W, T, C, E>, bounds: Parallelism) -> Self {
        Self {
            ports: Arc::new(ports),
            admission: Admission::new(bounds),
            tasks: JoinSet::new(),
        }
    }

    /// Frees the room of every run that ended, then takes runs from `conductor` while one more is
    /// admitted, each started as a task of its own; how many it took. A run that is not admitted
    /// is not asked for, so it stays queued in `conductor` until one ends.
    ///
    /// # Errors
    ///
    /// When `conductor` could not be asked; the runs taken before keep running.
    pub async fn take(&mut self) -> Result<usize, PortError> {
        while self.tasks.try_join_next().is_some() {
            self.admission.release();
        }
        let mut taken = 0;
        while self.admission.admit() {
            let next = self.ports.work.next().await;
            let Ok(Some(work)) = next else {
                self.admission.release();
                return next.map(|_| taken);
            };
            let ports = Arc::clone(&self.ports);
            self.tasks.spawn(async move {
                // A report that fails leaves the run where conductor holds it.
                let _reported = run_one(&ports, work).await;
            });
            taken += 1;
        }
        Ok(taken)
    }

    /// Waits for a run in flight to end, and frees its room; with none in flight, it never
    /// returns.
    pub async fn ended(&mut self) {
        if self.tasks.join_next().await.is_some() {
            self.admission.release();
        } else {
            std::future::pending::<()>().await;
        }
    }

    /// How many runs are in flight.
    pub fn in_flight(&self) -> usize {
        self.admission.in_flight()
    }
}

/// Runs `work`'s tool and reports how its attempt ended, with its time from taking it.
///
/// A tool that cannot be loaded, fails, or is stopped at its limits fails its run, so a run handed
/// out is always reported; one stopped at a call reports what that call says.
async fn run_one<W: WorkSource, T: ToolRuntime, C: CallRoute, E: Egress>(
    ports: &Ports<W, T, C, E>,
    work: Work,
) -> Result<(), PortError> {
    let taken = Instant::now();
    let ran = ports.runtime.run(&work, ports.exits.clone()).await;
    let run_micros = u64::try_from(taken.elapsed().as_micros()).unwrap_or(u64::MAX);
    let finished = match ran {
        Ok(run) => Finished::of(run, run_micros),
        Err(failure) => Finished::failed(&failure.0, run_micros),
    };
    ports.work.report(&work.run_id, finished).await
}

#[cfg(test)]
mod tests;
