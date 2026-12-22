use super::*;

const RUN_BYTES: usize = 256;

fn limits() -> RunLimits {
    RunLimits {
        time_millis: 1,
        memory_bytes: RUN_BYTES,
    }
}

fn admission(runs: usize, memory_bytes: usize) -> Admission {
    Admission::new(Parallelism::new(runs, memory_bytes, limits()).unwrap())
}

/// How many runs `admission` takes before it refuses one.
fn fill(admission: &mut Admission) -> usize {
    let mut taken = 0;
    while admission.admit() {
        taken += 1;
    }
    taken
}

#[test]
fn bounds_that_admit_no_run_are_refused() {
    assert_eq!(
        Parallelism::new(0, RUN_BYTES, limits()),
        Err(NoRunFits::NoSlot)
    );
    assert_eq!(
        Parallelism::new(4, RUN_BYTES - 1, limits()),
        Err(NoRunFits::BudgetBelowOneRun)
    );
    assert_eq!(
        Parallelism::new(4, 0, limits()),
        Err(NoRunFits::BudgetBelowOneRun)
    );
    assert!(Parallelism::new(1, RUN_BYTES, limits()).is_ok());
}

#[test]
fn the_slots_bound_the_runs_when_the_budget_holds_more() {
    let mut admission = admission(3, 10 * RUN_BYTES);
    assert_eq!(fill(&mut admission), 3);
    assert_eq!(admission.in_flight(), 3);
}

#[test]
fn the_budget_bounds_the_runs_when_its_rest_cannot_hold_a_whole_run() {
    let mut admission = admission(10, 2 * RUN_BYTES + RUN_BYTES / 2);
    assert_eq!(fill(&mut admission), 2);
    assert_eq!(admission.in_flight(), 2);
}

#[test]
fn a_run_that_ends_frees_its_slot_and_its_memory_for_one_more() {
    for mut admission in [admission(2, 10 * RUN_BYTES), admission(10, 2 * RUN_BYTES)] {
        assert_eq!(fill(&mut admission), 2);
        admission.release();
        assert_eq!(admission.in_flight(), 1);
        assert!(admission.admit());
        assert!(!admission.admit());
    }
}

#[test]
fn releasing_with_none_in_flight_frees_nothing_it_never_reserved() {
    let mut admission = admission(2, 2 * RUN_BYTES);
    admission.release();
    assert_eq!(admission.in_flight(), 0);
    assert_eq!(fill(&mut admission), 2);
}
