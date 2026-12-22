//! The version release-please gives a package's next release: from the messages of the commits
//! since its last release that touch the package, and the rules `release-please-config.json` sets,
//! as its `node` release type does with its default versioning.

use serde_json::Value;

use super::version::{Bump, Version};

const SECTIONS: &str = "changelog-sections";
const BUMP_MINOR_PRE_MAJOR: &str = "bump-minor-pre-major";
const BUMP_PATCH_FOR_MINOR_PRE_MAJOR: &str = "bump-patch-for-minor-pre-major";

/// The types the changelog shows when the configuration lists no sections: those of the
/// conventional commits preset release-please writes its changelog with.
const DEFAULT_SHOWN: [&str; 5] = ["feat", "feature", "fix", "perf", "revert"];
/// The types release-please's versioning counts as a feature.
const FEATURES: [&str; 2] = ["feat", "feature"];
const BREAKING_FOOTERS: [&str; 2] = ["BREAKING CHANGE:", "BREAKING-CHANGE:"];

pub struct Rules {
    bump_minor_pre_major: bool,
    bump_patch_for_minor_pre_major: bool,
    /// The types the changelog shows. release-please makes no release whose changelog would be
    /// empty, so a release needs a commit of one of them or a breaking change, which the
    /// changelog always shows.
    shown: Vec<String>,
}

impl Rules {
    /// A package's own setting replaces the file's top-level one, as in release-please; a bump
    /// setting is on only when it is `true`.
    pub fn read(config: &Value, package: &Value) -> Self {
        let setting = |key: &str| package.get(key).or_else(|| config.get(key));
        let enabled = |key: &str| setting(key).and_then(Value::as_bool) == Some(true);
        let shown = match setting(SECTIONS).and_then(Value::as_array) {
            Some(sections) => sections
                .iter()
                .filter(|section| section["hidden"].as_bool() != Some(true))
                .filter_map(|section| section["type"].as_str())
                .map(str::to_owned)
                .collect(),
            None => DEFAULT_SHOWN.map(str::to_owned).to_vec(),
        };
        Self {
            bump_minor_pre_major: enabled(BUMP_MINOR_PRE_MAJOR),
            bump_patch_for_minor_pre_major: enabled(BUMP_PATCH_FOR_MINOR_PRE_MAJOR),
            shown,
        }
    }

    fn shows(&self, kind: &str) -> bool {
        self.shown.iter().any(|shown| shown == kind)
    }
}

/// A commit as release-please's parser reads its message: its type, and whether it breaks.
struct Change<'a> {
    kind: &'a str,
    breaking: bool,
}

/// The version after `current`, or `None` when no commit makes a release.
pub fn next_version(
    current: Version,
    messages: &[impl AsRef<str>],
    rules: &Rules,
) -> Option<Version> {
    let changes: Vec<Change<'_>> = messages
        .iter()
        .filter_map(|message| change(message.as_ref()))
        .collect();
    let releases = changes
        .iter()
        .any(|change| change.breaking || rules.shows(change.kind));
    releases.then(|| current.bump(part(current, &changes, rules)))
}

/// A breaking change raises the major, a feature the minor and anything else the patch; below
/// 1.0, each setting moves its own case one part down.
fn part(current: Version, changes: &[Change<'_>], rules: &Rules) -> Bump {
    let pre_major = current.is_pre_major();
    if changes.iter().any(|change| change.breaking) {
        if pre_major && rules.bump_minor_pre_major {
            Bump::Minor
        } else {
            Bump::Major
        }
    } else if changes.iter().any(|change| FEATURES.contains(&change.kind)) {
        if pre_major && rules.bump_patch_for_minor_pre_major {
            Bump::Patch
        } else {
            Bump::Minor
        }
    } else {
        Bump::Patch
    }
}

/// `type(scope)!: description` on the first line, the scope and `!` optional, and a breaking
/// change also by a footer; a message in any other form is no conventional commit, and
/// release-please skips it.
fn change(message: &str) -> Option<Change<'_>> {
    let mut lines = message.lines();
    let (prefix, description) = lines.next()?.split_once(':')?;
    let (prefix, marked) = match prefix.strip_suffix('!') {
        Some(prefix) => (prefix, true),
        None => (prefix, false),
    };
    let kind = match prefix.split_once('(') {
        Some((kind, scope)) => scope.ends_with(')').then_some(kind)?,
        None => prefix,
    };
    let well_formed = !kind.is_empty()
        && !kind.contains(|character: char| character.is_whitespace() || character == ')')
        && !description.trim().is_empty();
    let footer = lines.any(|line| {
        BREAKING_FOOTERS
            .iter()
            .any(|footer| line.starts_with(footer))
    });
    well_formed.then_some(Change {
        kind,
        breaking: marked || footer,
    })
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::{Rules, next_version};
    use crate::published::version::Version;

    fn version(text: &str) -> Version {
        Version::parse(text).unwrap()
    }

    /// The sections and bump setting of this repository's `release-please-config.json`.
    fn config(bump: &str) -> Value {
        json!({
            bump: true,
            "changelog-sections": [
                { "type": "feat", "section": "Features" },
                { "type": "fix", "section": "Bug Fixes" },
                { "type": "perf", "section": "Performance" },
                { "type": "revert", "section": "Reverts" },
                { "type": "chore", "section": "Miscellaneous Chores", "hidden": true },
                { "type": "docs", "section": "Documentation", "hidden": true },
                { "type": "test", "section": "Tests", "hidden": true }
            ]
        })
    }

    fn next(current: &str, messages: &[&str], config: &Value) -> Option<String> {
        let rules = Rules::read(config, &json!({}));
        next_version(version(current), messages, &rules).map(|next| next.to_string())
    }

    fn minor_pre_major() -> Value {
        config("bump-minor-pre-major")
    }

    #[test]
    fn a_feature_below_one_raises_the_minor() {
        let messages = ["fix: a bug", "feat: a feature\n\nIts body.", "docs: a page"];
        assert_eq!(
            next("0.1.0", &messages, &minor_pre_major()).as_deref(),
            Some("0.2.0")
        );
        assert_eq!(
            next("0.1.3", &["feat(sdk): a feature"], &minor_pre_major()).as_deref(),
            Some("0.2.0")
        );
    }

    #[test]
    fn a_feature_below_one_raises_the_patch_when_the_configuration_says_so() {
        let config = config("bump-patch-for-minor-pre-major");
        assert_eq!(
            next("0.1.0", &["feat: a feature"], &config).as_deref(),
            Some("0.1.1")
        );
    }

    #[test]
    fn a_breaking_change_below_one_raises_the_minor_with_bump_minor_pre_major() {
        for message in [
            "feat!: a breaking feature",
            "fix(sdk)!: a breaking fix",
            "fix: a fix\n\nBREAKING CHANGE: the old call is gone",
            "fix: a fix\n\nBREAKING-CHANGE: the old call is gone",
            "chore!: a breaking change of a type the changelog hides",
        ] {
            assert_eq!(
                next("0.1.0", &[message], &minor_pre_major()).as_deref(),
                Some("0.2.0"),
                "{message}"
            );
        }
    }

    #[test]
    fn a_breaking_change_below_one_raises_the_major_without_bump_minor_pre_major() {
        let config = config("bump-patch-for-minor-pre-major");
        assert_eq!(
            next("0.1.0", &["feat!: a breaking feature"], &config).as_deref(),
            Some("1.0.0")
        );
    }

    #[test]
    fn fixes_performance_and_reverts_raise_the_patch() {
        for message in ["fix: a bug", "perf: faster", "revert: a feature"] {
            assert_eq!(
                next("0.1.0", &[message, "test: a test"], &minor_pre_major()).as_deref(),
                Some("0.1.1"),
                "{message}"
            );
        }
    }

    #[test]
    fn hidden_unlisted_and_unconventional_commits_make_no_release() {
        let messages = [
            "chore: release main",
            "docs: a page",
            "style: spaces",
            "Merge branch 'main'",
            "feat : a space before the colon",
            "feat:",
            "feat(sdk: an unclosed scope",
        ];
        assert_eq!(next("0.1.0", &messages, &minor_pre_major()), None);
        assert_eq!(next("0.1.0", &[], &minor_pre_major()), None);
    }

    #[test]
    fn from_one_the_usual_rules_apply_whatever_the_pre_major_settings() {
        let both = json!({ "bump-minor-pre-major": true, "bump-patch-for-minor-pre-major": true, "changelog-sections": [{ "type": "feat" }, { "type": "fix" }] });
        assert_eq!(
            next("1.2.3", &["fix: a bug"], &both).as_deref(),
            Some("1.2.4")
        );
        assert_eq!(
            next("1.2.3", &["feat: a feature"], &both).as_deref(),
            Some("1.3.0")
        );
        assert_eq!(
            next("1.2.3", &["feat!: a breaking feature"], &both).as_deref(),
            Some("2.0.0")
        );
    }

    #[test]
    fn without_sections_the_preset_s_types_make_a_release() {
        assert_eq!(
            next("0.1.0", &["feat: a feature"], &json!({})).as_deref(),
            Some("0.2.0")
        );
        assert_eq!(
            next("0.1.0", &["revert: a fix"], &json!({})).as_deref(),
            Some("0.1.1")
        );
        assert_eq!(next("0.1.0", &["chore: a chore"], &json!({})), None);
    }

    #[test]
    fn a_package_s_own_setting_replaces_the_top_level_one() {
        let rules = Rules::read(
            &minor_pre_major(),
            &json!({ "bump-minor-pre-major": false }),
        );
        let next = next_version(version("0.1.0"), &["feat!: a breaking feature"], &rules);
        assert_eq!(next, Some(version("1.0.0")));
    }
}
