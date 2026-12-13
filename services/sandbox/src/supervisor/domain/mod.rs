//! The supervisor's rule, without I/O: each project with work gets one process, and a project whose
//! process still runs gets no other.

use std::collections::BTreeSet;

/// The projects to start a process for: each with work, once, whose process is not running, and
/// whose id is a UUID, since it becomes an argument of the process.
pub fn to_start(with_work: &[String], running: &BTreeSet<String>) -> Vec<String> {
    let mut chosen = BTreeSet::new();
    for project in with_work {
        let project = project.to_ascii_lowercase();
        if protocol::is_uuid(&project) && !running.contains(&project) {
            chosen.insert(project);
        }
    }
    chosen.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIRST: &str = "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01";
    const SECOND: &str = "5d0c7a52-8e1f-4b3a-9c6d-2e7f1a0b3c94";

    fn ids(list: &[&str]) -> Vec<String> {
        list.iter().map(|id| (*id).to_owned()).collect()
    }

    #[test]
    fn each_project_with_work_gets_its_own_process_once() {
        let running = BTreeSet::new();
        assert_eq!(
            to_start(&ids(&[FIRST, SECOND, FIRST]), &running),
            ids(&[FIRST, SECOND])
        );
    }

    #[test]
    fn a_project_whose_process_runs_gets_no_other() {
        let running = BTreeSet::from([FIRST.to_owned()]);
        assert_eq!(to_start(&ids(&[FIRST, SECOND]), &running), ids(&[SECOND]));
        let shouted = FIRST.to_ascii_uppercase();
        assert_eq!(to_start(&ids(&[&shouted]), &running), Vec::<String>::new());
    }

    #[test]
    fn an_id_that_is_not_a_uuid_starts_nothing() {
        let running = BTreeSet::new();
        assert_eq!(
            to_start(&ids(&["--help", "../x", ""]), &running),
            Vec::<String>::new()
        );
    }
}
