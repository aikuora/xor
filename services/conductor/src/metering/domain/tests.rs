use protocol::Usage;

use crate::ids::PersonId;

use super::period::Moment;
use super::*;

fn counted(usage: &Usage) -> Vec<(&'static str, u64)> {
    model_tokens(usage)
        .into_iter()
        .map(|each| (each.kind.as_str(), each.count))
        .collect()
}

#[test]
fn an_anthropic_call_meters_its_input_with_cache_reads_and_writes_inside() {
    // 100 new tokens, 900 read from the cache and 50 written to it, as rig reports them.
    let usage = Usage {
        input_tokens: Some(1050),
        cached_input_tokens: Some(900),
        cache_creation_input_tokens: Some(50),
        ..Usage::default()
    };
    assert_eq!(
        counted(&usage),
        [("input", 1050), ("cache_read", 900), ("cache_write", 50)]
    );
}

#[test]
fn an_openai_call_meters_its_output_with_reasoning_inside_and_no_cache_write() {
    let usage = Usage {
        input_tokens: Some(1000),
        output_tokens: Some(300),
        cached_input_tokens: Some(900),
        cache_creation_input_tokens: Some(0),
        reasoning_tokens: Some(200),
    };
    assert_eq!(
        counted(&usage),
        [
            ("input", 1000),
            ("output", 300),
            ("cache_read", 900),
            ("reasoning", 200)
        ]
    );
}

#[test]
fn a_call_that_reported_nothing_meters_nothing() {
    let zero = Usage {
        input_tokens: Some(0),
        output_tokens: Some(0),
        ..Usage::default()
    };
    assert_eq!(counted(&Usage::default()), Vec::new());
    assert_eq!(counted(&zero), Vec::new());
}

#[test]
fn each_kind_names_its_meter_and_reads_back_only_with_it() {
    let named: Vec<(&str, &str)> = Kind::ALL
        .into_iter()
        .map(|kind| (kind.meter().as_str(), kind.as_str()))
        .collect();
    assert_eq!(
        named,
        [
            ("model_tokens", "input"),
            ("model_tokens", "output"),
            ("model_tokens", "cache_read"),
            ("model_tokens", "cache_write"),
            ("model_tokens", "reasoning"),
            ("executions", "tool_call"),
            ("executions", "external_call"),
            ("compute", "milliseconds"),
        ]
    );
    for kind in Kind::ALL {
        assert_eq!(
            Kind::parse(kind.meter().as_str(), kind.as_str()),
            Some(kind)
        );
    }
    assert_eq!(Kind::parse("compute", "tool_call"), None);
    assert_eq!(Kind::parse("executions", "input"), None);
    let meters: Vec<Meter> = Kind::ALL.into_iter().map(Kind::meter).collect();
    for meter in Meter::ALL {
        assert!(meters.contains(&meter), "{meter:?} has no kind");
    }
}

#[test]
fn an_execution_counts_one() {
    assert_eq!(
        execution(Execution::ToolCall),
        Quantity {
            kind: Kind::ToolCall,
            count: 1
        }
    );
    assert_eq!(execution(Execution::ExternalCall).kind, Kind::ExternalCall);
}

#[test]
fn an_attempts_compute_is_its_time_in_whole_milliseconds_rounded_up() {
    let milliseconds = |micros| compute(micros).map(|quantity| quantity.count);
    assert_eq!(milliseconds(2400), Some(3));
    assert_eq!(milliseconds(2000), Some(2));
    assert_eq!(milliseconds(1), Some(1));
    assert_eq!(milliseconds(0), None);
    assert_eq!(milliseconds(u64::MAX), Some(u64::MAX / 1000 + 1));
    assert_eq!(
        compute(5).map(|quantity| quantity.kind),
        Some(Kind::Milliseconds)
    );
}

#[test]
fn a_moment_is_an_rfc_3339_date_and_time_with_its_offset() {
    for text in [
        "2026-12-01T00:00:00Z",
        "2026-12-01T09:30:00-03:00",
        "2026-12-01T09:30:00.25+05:30",
        "2024-02-29T23:59:59.123456789Z",
        "0001-01-01T00:00:00Z",
    ] {
        assert_eq!(
            Moment::parse(text).map(|moment| moment.as_str().to_owned()),
            Some(text.to_owned()),
            "{text}"
        );
    }
    for text in [
        "",
        "2026-12-01",
        "2026-12-01 00:00:00Z",
        "2026-12-01t00:00:00z",
        "2026-12-01T00:00:00",
        "2026-13-01T00:00:00Z",
        "2026-00-01T00:00:00Z",
        "2026-02-29T00:00:00Z",
        "1900-02-29T00:00:00Z",
        "2026-04-31T00:00:00Z",
        "0000-01-01T00:00:00Z",
        "2026-12-01T24:00:00Z",
        "2026-12-01T00:60:00Z",
        "2026-12-01T00:00:60Z",
        "2026-12-01T00:00:00.Z",
        "2026-12-01T00:00:00.1234567890Z",
        "2026-12-01T00:00:00+24:00",
        "2026-12-01T00:00:00+0300",
        "2026-12-01T00:00:00+03:00:00",
        "+026-12-01T00:00:00Z",
        "2026-1٢-01T00:00:00Z",
        "now",
    ] {
        assert_eq!(Moment::parse(text), None, "{text}");
    }
}

#[test]
fn a_period_runs_from_its_first_moment_to_a_later_one_whatever_their_offsets() {
    let period = Period::parse("2026-12-01T00:00:00Z", "2027-01-01T00:00:00Z").unwrap();
    assert_eq!(period.from.as_str(), "2026-12-01T00:00:00Z");
    assert_eq!(period.to.as_str(), "2027-01-01T00:00:00Z");
    // 09:00 at -03:00 is noon in UTC, after 11:00 in UTC, though it reads earlier.
    assert!(Period::parse("2026-12-01T11:00:00Z", "2026-12-01T09:00:00-03:00").is_some());
    assert!(Period::parse("2026-12-01T09:00:00-03:00", "2026-12-01T11:00:00Z").is_none());
    assert!(Period::parse("2026-12-01T12:00:00Z", "2026-12-01T09:00:00-03:00").is_none());
    assert!(Period::parse("2026-12-01T12:00:00Z", "2026-12-01T12:00:00.000000001Z").is_some());
    assert!(Period::parse("2026-03-01T00:00:00Z", "2026-02-28T23:59:59Z").is_none());
    assert!(Period::parse("2026-12-01T00:00:00Z", "soon").is_none());
}

#[test]
fn the_totals_sum_each_kind_over_its_people() {
    let person = PersonId::parse("4b2e8d1c-6a3f-4e9b-8c7d-2f1a0e9b8c7d").unwrap();
    let rows = vec![
        (Kind::Input, Some(person.clone()), 100),
        (Kind::Input, None, 20),
        (Kind::ToolCall, Some(person.clone()), 2),
        (Kind::Milliseconds, Some(person.clone()), 6),
    ];
    let totals = totals(rows);
    let summed: Vec<(Kind, u64, usize)> = totals
        .iter()
        .map(|total| (total.kind, total.quantity, total.people.len()))
        .collect();
    assert_eq!(
        summed,
        [
            (Kind::Input, 120, 2),
            (Kind::ToolCall, 2, 1),
            (Kind::Milliseconds, 6, 1)
        ]
    );
    assert_eq!(totals[0].people, [(Some(person), 100), (None, 20)]);
    assert_eq!(super::totals(Vec::new()), Vec::new());
}
