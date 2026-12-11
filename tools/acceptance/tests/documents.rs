//! The repository's documents hold the items each must hold: the README, the contributing guide,
//! the pull request template, the Renovate configuration and the license.

mod common;

use std::fs;

use anyhow::{Context, Result, ensure};
use common::{RepositoryClone, command, run_success};
use serde_json::Value;

const README: &str = "README.md";
const README_COMMANDS: [&str; 3] = [
    "proto install && moon run repo:setup",
    "moon run repo:check",
    "moon run repo:format",
];
// Each line that names a Mac prerequisite must also give its minimum version.
const MAC_PREREQUISITES: [(&str, &str); 3] =
    [("colima", "0.10.3"), ("lima", "2.3.1"), ("docker", "29.10")];
const HOMEBREW: &str = "brew";
const PRODUCT_NAME: &str = "Xor";
const EMPTY_SECTIONS: [&str; 2] = ["units", "documentation"];
const SAYS_NONE: [&str; 3] = ["none", "no ", "not yet"];

const CONTRIBUTING: &str = "CONTRIBUTING.md";
const SIGN_OFF: &str = "git commit -s";
const UNTIL_RELEASE: &str = "first public release";

const TEMPLATE: &str = ".github/pull_request_template.md";
const TEMPLATE_SECTIONS: [&str; 5] = [
    "what changes",
    "why",
    "how it was verified",
    "risks",
    "checklist",
];
const CHECKLIST: &str = "checklist";
const UNCHECKED_BOX: &str = "- [ ]";
// What each of the three boxes promises, one word or phrase per box.
const CHECKLIST_PROMISES: [&str; 3] = ["conventional commit", "readme", "secret"];

const RENOVATE: &str = "renovate.json";
const RENOVATE_PRESETS: [&str; 2] = ["config:recommended", ":semanticCommitScopeDisabled"];
const WEEKLY_PRESET: &str = "schedule:weekly";
const MONDAY: &str = "monday";
const MANAGERS: [&str; 3] = ["cargo", "npm", "github-actions"];
const RENOVATE_VALIDATOR: [&str; 4] = [
    "--package=renovate@45.30.2",
    "dlx",
    "renovate-config-validator",
    "--strict",
];

const LICENSE: &str = "LICENSE";
const APACHE_LICENSE_URL: &str = "https://www.apache.org/licenses/LICENSE-2.0.txt";

#[test]
fn readme_says_what_xor_is_how_to_prepare_the_mac_and_how_to_run_it() -> Result<()> {
    let clone = RepositoryClone::create("readme")?;
    let readme = read(&clone, README)?;
    let title = readme
        .lines()
        .find(|line| line.starts_with("# "))
        .unwrap_or_default();
    let introduction = section(&readme, |heading| heading.starts_with("# "));
    ensure!(
        !introduction.trim().is_empty()
            && (title.contains(PRODUCT_NAME) || introduction.contains(PRODUCT_NAME)),
        "README.md must open by saying what {PRODUCT_NAME} is"
    );
    for (tool, version) in MAC_PREREQUISITES {
        let named = readme.lines().any(|line| {
            let line = line.to_lowercase();
            line.contains(tool) && line.contains(version)
        });
        ensure!(named, "README.md must name {tool} at least {version}");
    }
    ensure!(
        readme.contains(HOMEBREW),
        "README.md must install the Mac prerequisites with Homebrew"
    );
    for documented in README_COMMANDS {
        ensure!(
            readme.lines().any(|line| line.trim() == documented),
            "README.md must give `{documented}` as a command on its own line"
        );
    }
    Ok(())
}

#[test]
fn readme_has_units_and_documentation_sections_that_say_there_is_none() -> Result<()> {
    let clone = RepositoryClone::create("readme-sections")?;
    let readme = read(&clone, README)?;
    for name in EMPTY_SECTIONS {
        let body = section(&readme, |heading| {
            heading.starts_with("## ") && heading.to_lowercase().contains(name)
        })
        .to_lowercase();
        ensure!(
            SAYS_NONE.iter().any(|none| body.contains(none)),
            "README.md must have a {name} section that says there is none, found {body:?}"
        );
    }
    Ok(())
}

#[test]
fn contributing_guide_limits_contributions_until_the_first_release_and_asks_for_sign_off()
-> Result<()> {
    let clone = RepositoryClone::create("contributing")?;
    let guide = read(&clone, CONTRIBUTING)?;
    let paragraphs: Vec<String> = guide.split("\n\n").map(str::to_lowercase).collect();
    let said = |terms: &[&str]| {
        paragraphs
            .iter()
            .any(|paragraph| terms.iter().all(|term| paragraph.contains(term)))
    };
    ensure!(
        said(&["issues", "disabled", UNTIL_RELEASE]),
        "CONTRIBUTING.md must say Issues are disabled until the {UNTIL_RELEASE}"
    );
    ensure!(
        said(&["pull requests", "collaborators", UNTIL_RELEASE]),
        "CONTRIBUTING.md must say pull requests are limited to collaborators until the {UNTIL_RELEASE}"
    );
    ensure!(
        guide.contains(SIGN_OFF),
        "CONTRIBUTING.md must ask for the sign-off `{SIGN_OFF}`"
    );
    Ok(())
}

#[test]
fn pull_request_template_has_five_sections_and_three_boxes() -> Result<()> {
    let clone = RepositoryClone::create("template")?;
    let template = read(&clone, TEMPLATE)?;
    let headings: Vec<String> = template
        .lines()
        .filter(|line| line.starts_with('#'))
        .map(|line| line.trim_start_matches('#').trim().to_lowercase())
        .collect();
    ensure!(
        headings == TEMPLATE_SECTIONS,
        "the template's sections must be {TEMPLATE_SECTIONS:?}, found {headings:?}"
    );
    let checklist = section(&template, |heading| {
        heading.starts_with('#') && heading.to_lowercase().contains(CHECKLIST)
    });
    let boxes: Vec<String> = checklist
        .lines()
        .filter(|line| line.trim_start().starts_with(UNCHECKED_BOX))
        .map(str::to_lowercase)
        .collect();
    ensure!(
        boxes.len() == CHECKLIST_PROMISES.len(),
        "the checklist must have {} boxes, found {boxes:?}",
        CHECKLIST_PROMISES.len()
    );
    for promise in CHECKLIST_PROMISES {
        ensure!(
            boxes.iter().any(|checkbox| checkbox.contains(promise)),
            "a box of the checklist must be about {promise:?}"
        );
    }
    Ok(())
}

#[test]
fn renovate_runs_weekly_on_monday_with_one_pull_request_per_manager() -> Result<()> {
    let clone = RepositoryClone::create("renovate")?;
    let config: Value = serde_json::from_str(&read(&clone, RENOVATE)?)?;
    let extends = strings(config.get("extends"));
    for preset in RENOVATE_PRESETS {
        ensure!(
            extends.contains(&preset),
            "renovate.json must extend {preset}"
        );
    }
    let on_monday = extends.contains(&WEEKLY_PRESET)
        || strings(config.get("schedule"))
            .iter()
            .any(|entry| entry.to_lowercase().contains(MONDAY));
    ensure!(on_monday, "renovate.json must run weekly on Monday");
    let rules = config
        .get("packageRules")
        .and_then(Value::as_array)
        .map_or_default(Vec::as_slice);
    for rule in rules.iter().filter(|rule| rule.get("groupName").is_some()) {
        ensure!(
            strings(rule.get("matchManagers")).len() == 1,
            "a group must hold one manager only, found {rule}"
        );
    }
    for manager in MANAGERS {
        let grouped = rules.iter().any(|rule| {
            rule.get("groupName").is_some() && strings(rule.get("matchManagers")) == [manager]
        });
        ensure!(
            grouped,
            "renovate.json must group the {manager} updates into one pull request"
        );
    }
    Ok(())
}

#[test]
fn renovate_validator_accepts_the_configuration() -> Result<()> {
    let clone = RepositoryClone::create("renovate-validator")?;
    run_success(command("pnpm", clone.path()).args(RENOVATE_VALIDATOR))?;
    Ok(())
}

#[test]
fn license_is_byte_identical_to_the_apache_license() -> Result<()> {
    let clone = RepositoryClone::create("license")?;
    let license = fs::read(clone.path().join(LICENSE)).context("reading LICENSE")?;
    let download = command("curl", clone.path())
        .args(["--fail", "--silent", "--show-error", "--location"])
        .arg(APACHE_LICENSE_URL)
        .output()
        .context("starting curl")?;
    ensure!(
        download.status.success(),
        "downloading {APACHE_LICENSE_URL} failed: {}",
        String::from_utf8_lossy(&download.stderr)
    );
    ensure!(
        license == download.stdout,
        "LICENSE must be byte-identical to {APACHE_LICENSE_URL}"
    );
    Ok(())
}

fn read(clone: &RepositoryClone, path: &str) -> Result<String> {
    fs::read_to_string(clone.path().join(path)).with_context(|| format!("reading {path}"))
}

// The lines after the first heading that `opens` accepts, up to the next heading of any level.
fn section(document: &str, opens: impl Fn(&str) -> bool) -> String {
    document
        .lines()
        .skip_while(|line| !opens(line))
        .skip(1)
        .take_while(|line| !line.starts_with('#'))
        .fold(String::new(), |mut body, line| {
            body.push_str(line);
            body.push('\n');
            body
        })
}

fn strings(value: Option<&Value>) -> Vec<&str> {
    value
        .and_then(Value::as_array)
        .map_or_default(|items| items.iter().filter_map(Value::as_str).collect())
}
