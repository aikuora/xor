//! A released version, `MAJOR.MINOR.PATCH`, and the ranges of it the examples write. No semver
//! library is agreed for Rust, so only the forms the examples use are read: a caret range and an
//! exact version. Any other form is left to the registry.

use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version {
    major: u64,
    minor: u64,
    patch: u64,
}

/// The part of a version a release raises; the parts after it start again at 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bump {
    Major,
    Minor,
    Patch,
}

impl Version {
    /// Exactly `MAJOR.MINOR.PATCH`, with no pre-release or build, and no leading zero, as npm
    /// requires of each number.
    pub fn parse(text: &str) -> Option<Self> {
        let mut numbers = text.split('.').map(number);
        let version = Self {
            major: numbers.next()??,
            minor: numbers.next()??,
            patch: numbers.next()??,
        };
        numbers.next().is_none().then_some(version)
    }

    pub fn is_pre_major(self) -> bool {
        self.major == 0
    }

    pub fn bump(self, part: Bump) -> Self {
        match part {
            Bump::Major => Self {
                major: self.major + 1,
                minor: 0,
                patch: 0,
            },
            Bump::Minor => Self {
                minor: self.minor + 1,
                patch: 0,
                ..self
            },
            Bump::Patch => Self {
                patch: self.patch + 1,
                ..self
            },
        }
    }
}

impl fmt::Display for Version {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// Whether `version` satisfies `range`, as npm reads a caret range `^X.Y.Z` or an exact version;
/// `None` for any other form, which this check does not read.
pub fn satisfies(range: &str, version: Version) -> Option<bool> {
    match range.strip_prefix('^') {
        Some(base) => Version::parse(base).map(|base| within_caret(base, version)),
        None => Version::parse(range).map(|exact| exact == version),
    }
}

/// A caret range allows the changes that keep its left-most non-zero number: `^0.0.z` only that
/// patch, `^0.y.z` up to the next minor, `^x.y.z` up to the next major.
fn within_caret(base: Version, version: Version) -> bool {
    version >= base
        && match (base.major, base.minor) {
            (0, 0) => version == base,
            (0, minor) => version.major == 0 && version.minor == minor,
            (major, _) => version.major == major,
        }
}

fn number(text: &str) -> Option<u64> {
    let digits = !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    let leading_zero = text.len() > 1 && text.starts_with('0');
    if digits && !leading_zero {
        text.parse().ok()
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::{Bump, Version, satisfies};

    fn version(text: &str) -> Version {
        Version::parse(text).unwrap()
    }

    #[test]
    fn a_version_is_three_numbers_without_leading_zeros() {
        assert_eq!(version("12.3.40").to_string(), "12.3.40");
        for invalid in [
            "",
            "1.2",
            "1.2.3.4",
            "1.x.0",
            "v1.2.3",
            "01.2.3",
            "1.2.3-rc.1",
            " 1.2.3",
        ] {
            assert_eq!(Version::parse(invalid), None, "{invalid}");
        }
    }

    #[test]
    fn a_bump_raises_one_part_and_resets_those_after_it() {
        let current = version("1.4.7");
        assert_eq!(current.bump(Bump::Major), version("2.0.0"));
        assert_eq!(current.bump(Bump::Minor), version("1.5.0"));
        assert_eq!(current.bump(Bump::Patch), version("1.4.8"));
    }

    #[test]
    fn a_caret_below_one_with_a_minor_allows_up_to_the_next_minor() {
        assert_eq!(satisfies("^0.2.0", version("0.2.0")), Some(true));
        assert_eq!(satisfies("^0.2.0", version("0.2.9")), Some(true));
        assert_eq!(satisfies("^0.2.1", version("0.2.0")), Some(false));
        assert_eq!(satisfies("^0.2.0", version("0.3.0")), Some(false));
        assert_eq!(satisfies("^0.2.0", version("0.1.9")), Some(false));
        assert_eq!(satisfies("^0.2.0", version("1.2.0")), Some(false));
    }

    #[test]
    fn a_caret_on_zero_zero_allows_only_that_patch() {
        assert_eq!(satisfies("^0.0.3", version("0.0.3")), Some(true));
        assert_eq!(satisfies("^0.0.3", version("0.0.4")), Some(false));
        assert_eq!(satisfies("^0.0.3", version("0.1.0")), Some(false));
    }

    #[test]
    fn a_caret_from_one_allows_up_to_the_next_major() {
        assert_eq!(satisfies("^1.2.3", version("1.2.3")), Some(true));
        assert_eq!(satisfies("^1.2.3", version("1.9.0")), Some(true));
        assert_eq!(satisfies("^1.2.3", version("1.2.2")), Some(false));
        assert_eq!(satisfies("^1.2.3", version("2.0.0")), Some(false));
    }

    #[test]
    fn an_exact_version_allows_only_itself() {
        assert_eq!(satisfies("0.2.0", version("0.2.0")), Some(true));
        assert_eq!(satisfies("0.2.0", version("0.2.1")), Some(false));
    }

    #[test]
    fn any_other_range_form_is_not_read() {
        for range in [
            "~0.2.0",
            ">=0.1.0",
            "^0.2",
            "0.x",
            "*",
            "workspace:*",
            "^0.2.0-rc.1",
            "^0.1.0 || ^0.2.0",
        ] {
            assert_eq!(satisfies(range, version("0.2.0")), None, "{range}");
        }
    }
}
