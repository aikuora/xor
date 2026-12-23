//! The period a project's usage is read for, from one moment up to another, and the totals of
//! its usage per kind and per person who asked.

use crate::ids::PersonId;

use super::Kind;

/// The longest moment, `YYYY-MM-DDTHH:MM:SS.nnnnnnnnn+HH:MM`.
const MOMENT_MAX: usize = 35;
/// Where a moment's date and time separate their fields.
const SEPARATORS: [(usize, u8); 5] = [(4, b'-'), (7, b'-'), (10, b'T'), (13, b':'), (16, b':')];
const SECONDS_PER_DAY: i64 = 86_400;
/// The days from 0000-03-01 to 1970-01-01 in the proleptic Gregorian calendar.
const DAYS_TO_EPOCH: i64 = 719_468;
const DAYS_PER_ERA: i64 = 146_097;

/// A moment as RFC 3339 writes it, such as `2026-12-01T00:00:00Z` or
/// `2026-12-01T09:30:00.25-03:00`, with `T` and `Z` in capitals: its text, which the store reads,
/// and its seconds and nanoseconds since the epoch in UTC, which order it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Moment {
    text: String,
    utc: (i64, u32),
}

impl Moment {
    pub fn parse(text: &str) -> Option<Self> {
        if !text.is_ascii() || text.len() > MOMENT_MAX {
            return None;
        }
        let bytes = text.as_bytes();
        let separated = SEPARATORS
            .iter()
            .all(|(index, separator)| bytes.get(*index) == Some(separator));
        if !separated {
            return None;
        }
        let days = date(text)?;
        let (nanos, rest) = fraction(text.get(19..)?)?;
        let local = days * SECONDS_PER_DAY + i64::from(time_of_day(text)?);
        Some(Self {
            text: text.to_owned(),
            utc: (local - offset(rest)?, nanos),
        })
    }

    pub fn as_str(&self) -> &str {
        &self.text
    }
}

/// A period of usage: from a moment, included, up to a later one, excluded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Period {
    pub from: Moment,
    pub to: Moment,
}

impl Period {
    /// The period from `from` to `to`, when both are moments and `from` comes first.
    pub fn parse(from: &str, to: &str) -> Option<Self> {
        let (from, to) = (Moment::parse(from)?, Moment::parse(to)?);
        (from.utc < to.utc).then_some(Self { from, to })
    }
}

/// The number written in `text` at `range`, only digits.
fn number(text: &str, range: std::ops::Range<usize>) -> Option<u32> {
    let digits = text.get(range)?;
    if digits.bytes().all(|digit| digit.is_ascii_digit()) {
        digits.parse().ok()
    } else {
        None
    }
}

/// The days from the epoch to the date `YYYY-MM-DD` that starts `text`, a day of its month in a
/// year from 1.
fn date(text: &str) -> Option<i64> {
    let (year, month, day) = (
        number(text, 0..4)?,
        number(text, 5..7)?,
        number(text, 8..10)?,
    );
    let valid = year > 0 && (1..=12).contains(&month) && (1..=days_in(year, month)).contains(&day);
    valid.then(|| days_from_civil(i64::from(year), i64::from(month), i64::from(day)))
}

fn days_in(year: u32, month: u32) -> u32 {
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// The days from 1970-01-01 to a date of the proleptic Gregorian calendar, counting each era of
/// 400 years from March, so a leap day ends its year.
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let from_march = (month + 9) % 12;
    let day_of_year = (153 * from_march + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * DAYS_PER_ERA + day_of_era - DAYS_TO_EPOCH
}

/// The seconds since midnight of the time `HH:MM:SS` at `text`'s 11th character.
fn time_of_day(text: &str) -> Option<u32> {
    let (hour, minute, second) = (
        number(text, 11..13)?,
        number(text, 14..16)?,
        number(text, 17..19)?,
    );
    (hour < 24 && minute < 60 && second < 60).then_some(hour * 3600 + minute * 60 + second)
}

/// The nanoseconds of a fraction of a second, `.` and 1 to 9 digits, that may start `text`, and
/// what follows it.
fn fraction(text: &str) -> Option<(u32, &str)> {
    let Some(digits) = text.strip_prefix('.') else {
        return Some((0, text));
    };
    let length = digits.bytes().take_while(u8::is_ascii_digit).count();
    let scale = 10_u32.checked_pow(9_u32.checked_sub(u32::try_from(length).ok()?)?)?;
    let nanos = number(digits, 0..length)?.checked_mul(scale)?;
    Some((nanos, digits.get(length..)?))
}

/// The seconds a time offset, `Z` or `±HH:MM`, puts a local time ahead of UTC.
fn offset(text: &str) -> Option<i64> {
    if text == "Z" {
        return Some(0);
    }
    let sign = match text.as_bytes().first() {
        Some(b'+') => 1,
        Some(b'-') => -1,
        _ => return None,
    };
    let shaped = text.len() == 6 && text.as_bytes().get(3) == Some(&b':');
    let (hours, minutes) = (number(text, 1..3)?, number(text, 4..6)?);
    (shaped && hours < 24 && minutes < 60).then(|| sign * i64::from(hours * 3600 + minutes * 60))
}

/// What a project used of one kind over a period, in all and per person who asked, ordered by
/// person; usage metered before people were known names none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Total {
    pub kind: Kind,
    pub quantity: u64,
    pub people: Vec<(Option<PersonId>, u64)>,
}

/// The totals of `rows`, each a kind's quantity for one person, ordered by kind: one total per
/// kind, summing its people.
pub fn totals(rows: Vec<(Kind, Option<PersonId>, u64)>) -> Vec<Total> {
    let mut totals: Vec<Total> = Vec::new();
    for (kind, person, quantity) in rows {
        match totals.last_mut() {
            Some(total) if total.kind == kind => {
                total.quantity = total.quantity.saturating_add(quantity);
                total.people.push((person, quantity));
            }
            _ => totals.push(Total {
                kind,
                quantity,
                people: vec![(person, quantity)],
            }),
        }
    }
    totals
}
