//! Sandbox's configuration, read from the environment and checked before it asks for work.

use std::path::PathBuf;
use std::time::Duration;

use ::config::{SettingError, Settings, invalid};

use crate::runs::{NoRunFits, Parallelism, RUN_LIMITS};

const CONDUCTOR_URL: &str = "XOR_SANDBOX_CONDUCTOR_URL";
const EGRESS_URL: &str = "XOR_SANDBOX_EGRESS_URL";
const TOOLS: &str = "XOR_SANDBOX_TOOLS";
const COMPILED: &str = "XOR_SANDBOX_COMPILED";
const POLL_MILLIS: &str = "XOR_SANDBOX_POLL_MILLIS";
const NODE: &str = "XOR_SANDBOX_NODE";
const COMPILER: &str = "XOR_SANDBOX_COMPILER";
const WIT: &str = "XOR_SANDBOX_WIT";
const PROJECT_RUNS: &str = "XOR_SANDBOX_PROJECT_RUNS";
const PROJECT_MEMORY_MIB: &str = "XOR_SANDBOX_PROJECT_MEMORY_MIB";
const DEFAULT_POLL: Duration = Duration::from_millis(100);
/// Room for the 50 tool calls at once a project must be able to make, and some to spare.
const DEFAULT_PROJECT_RUNS: usize = 64;
/// Every default run's whole memory limit, so by default memory bounds no fewer runs than slots do.
const DEFAULT_PROJECT_MEMORY_MIB: usize = DEFAULT_PROJECT_RUNS * (RUN_LIMITS.memory_bytes / MIB);
const MIB: usize = 1024 * 1024;
const RUNS_EXPECTED: &str = "a whole number of runs, at least 1";
const MEMORY_EXPECTED: &str = "a whole number of MiB, at least one run's memory limit";

pub struct Config {
    /// `conductor`'s internal listener, where work is handed out.
    pub conductor_url: String,
    /// `egress`, where a run's call goes.
    pub egress_url: String,
    /// The folder of components placed for projects with no version, each `<project>.wasm`, when
    /// one is set: only the walking skeleton's fixture runs from it.
    pub tools: Option<PathBuf>,
    /// The folder where each project's compiled component is kept, in a folder of its own.
    pub compiled: PathBuf,
    /// How long to wait before asking again when there is no work.
    pub poll: Duration,
    /// The Node binary builds compile with.
    pub node: PathBuf,
    /// `compile.mjs`, beside the `node_modules` that hold `ComponentizeJS`.
    pub compiler: PathBuf,
    /// The tool interface a build's component is compiled against.
    pub wit: PathBuf,
    /// How many runs a project process holds at once, and the memory they reserve together.
    pub parallelism: Parallelism,
}

impl Config {
    pub fn read(
        settings: &Settings<impl Fn(&str) -> Option<String>>,
    ) -> Result<Self, SettingError> {
        Ok(Self {
            node: existing(settings, NODE, Kind::File)?,
            compiler: existing(settings, COMPILER, Kind::File)?,
            wit: existing(settings, WIT, Kind::File)?,
            conductor_url: settings.required(CONDUCTOR_URL)?,
            egress_url: settings.required(EGRESS_URL)?,
            tools: tools(settings)?,
            compiled: compiled(settings)?,
            poll: poll(settings)?,
            parallelism: parallelism(settings)?,
        })
    }
}

/// The bounds on a project process's runs: `DEFAULT_PROJECT_RUNS` and `DEFAULT_PROJECT_MEMORY_MIB`
/// for a setting that is missing, and refused when they would admit no run.
fn parallelism(
    settings: &Settings<impl Fn(&str) -> Option<String>>,
) -> Result<Parallelism, SettingError> {
    let runs = whole(settings, PROJECT_RUNS, DEFAULT_PROJECT_RUNS, RUNS_EXPECTED)?;
    let mib = whole(
        settings,
        PROJECT_MEMORY_MIB,
        DEFAULT_PROJECT_MEMORY_MIB,
        MEMORY_EXPECTED,
    )?;
    let memory_bytes = mib
        .checked_mul(MIB)
        .ok_or_else(|| invalid(PROJECT_MEMORY_MIB, MEMORY_EXPECTED))?;
    Parallelism::new(runs, memory_bytes, RUN_LIMITS).map_err(|refused| match refused {
        NoRunFits::NoSlot => invalid(PROJECT_RUNS, RUNS_EXPECTED),
        NoRunFits::BudgetBelowOneRun => invalid(PROJECT_MEMORY_MIB, MEMORY_EXPECTED),
    })
}

/// The whole number in `name`, or `default` when it is not set.
fn whole(
    settings: &Settings<impl Fn(&str) -> Option<String>>,
    name: &str,
    default: usize,
    expected: &'static str,
) -> Result<usize, SettingError> {
    settings.optional(name).map_or(Ok(default), |text| {
        text.parse().map_err(|_| invalid(name, expected))
    })
}

/// How long to wait when there is no work: `DEFAULT_POLL` when the setting is missing.
fn poll(settings: &Settings<impl Fn(&str) -> Option<String>>) -> Result<Duration, SettingError> {
    match settings.required(POLL_MILLIS) {
        Err(_) => Ok(DEFAULT_POLL),
        Ok(text) => text
            .parse()
            .map(Duration::from_millis)
            .map_err(|_| invalid(POLL_MILLIS, "a number of milliseconds")),
    }
}

/// A setting that names a path that exists and is a folder or a file, as `kind` says.
fn existing(
    settings: &Settings<impl Fn(&str) -> Option<String>>,
    name: &str,
    kind: Kind,
) -> Result<PathBuf, SettingError> {
    let path = PathBuf::from(settings.required(name)?);
    let (exists, expected) = match kind {
        Kind::Folder => (path.is_dir(), "a folder that exists"),
        Kind::File => (path.is_file(), "a file that exists"),
    };
    exists
        .then_some(path)
        .ok_or_else(|| invalid(name, expected))
}

/// The folder of placed components, when the setting is set, which must then be a folder that
/// exists.
fn tools(
    settings: &Settings<impl Fn(&str) -> Option<String>>,
) -> Result<Option<PathBuf>, SettingError> {
    settings
        .optional(TOOLS)
        .map(|_| existing(settings, TOOLS, Kind::Folder))
        .transpose()
}

/// The compiled folder, which every start empties, so it may neither be the tools folder, when one
/// is set, nor hold it or lie inside it: a start would delete the placed components.
fn compiled(settings: &Settings<impl Fn(&str) -> Option<String>>) -> Result<PathBuf, SettingError> {
    let compiled = existing(settings, COMPILED, Kind::Folder)?;
    let Some(tools) = tools(settings)? else {
        return Ok(compiled);
    };
    let (Ok(inner), Ok(outer)) = (compiled.canonicalize(), tools.canonicalize()) else {
        return Err(invalid(COMPILED, "a folder that exists"));
    };
    if inner.starts_with(&outer) || outer.starts_with(&inner) {
        return Err(invalid(COMPILED, "a folder apart from the tools folder"));
    }
    Ok(compiled)
}

#[derive(Clone, Copy)]
enum Kind {
    Folder,
    File,
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    fn read(extra: &[(&str, &str)], skipped: Option<&str>) -> Result<Config, SettingError> {
        let tools = concat!(env!("CARGO_MANIFEST_DIR"), "/compiler");
        let compiled = concat!(env!("CARGO_MANIFEST_DIR"), "/src");
        let file = concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml");
        let mut pairs: BTreeMap<String, String> = [
            (CONDUCTOR_URL, "http://conductor:8081"),
            (EGRESS_URL, "http://egress:8080"),
            (TOOLS, tools),
            (COMPILED, compiled),
            (NODE, file),
            (COMPILER, file),
            (WIT, file),
        ]
        .iter()
        .chain(extra)
        .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
        .collect();
        if let Some(name) = skipped {
            pairs.remove(name);
        }
        Config::read(&Settings::new(move |name: &str| pairs.get(name).cloned()))
    }

    #[test]
    fn a_complete_configuration_is_read() {
        let config = read(&[], None).unwrap();
        assert_eq!(config.poll, DEFAULT_POLL);
        let config = read(&[(POLL_MILLIS, "250")], None).unwrap();
        assert_eq!(config.poll, Duration::from_millis(250));
    }

    #[test]
    fn without_a_tools_folder_no_component_is_placed() {
        let tools = concat!(env!("CARGO_MANIFEST_DIR"), "/compiler");
        assert_eq!(read(&[], None).unwrap().tools, Some(PathBuf::from(tools)));
        assert_eq!(read(&[], Some(TOOLS)).unwrap().tools, None);
        assert_eq!(read(&[(TOOLS, "")], None).unwrap().tools, None);
    }

    fn bounds(runs: usize, memory_mib: usize) -> Parallelism {
        Parallelism::new(runs, memory_mib * MIB, RUN_LIMITS).unwrap()
    }

    #[test]
    fn a_missing_bound_on_a_projects_runs_takes_its_default() {
        assert_eq!(
            (DEFAULT_PROJECT_RUNS, DEFAULT_PROJECT_MEMORY_MIB),
            (64, 16_384)
        );
        let defaults = bounds(64, 16_384);
        assert_eq!(read(&[], None).unwrap().parallelism, defaults);
        let empty = [(PROJECT_RUNS, ""), (PROJECT_MEMORY_MIB, "")];
        assert_eq!(read(&empty, None).unwrap().parallelism, defaults);
        let set = [(PROJECT_RUNS, "100"), (PROJECT_MEMORY_MIB, "512")];
        assert_eq!(read(&set, None).unwrap().parallelism, bounds(100, 512));
        let one = [(PROJECT_RUNS, "1"), (PROJECT_MEMORY_MIB, "256")];
        assert_eq!(read(&one, None).unwrap().parallelism, bounds(1, 256));
    }

    #[test]
    fn bounds_on_a_projects_runs_that_are_not_whole_or_admit_no_run_are_refused() {
        for (name, text) in [
            (PROJECT_RUNS, "many"),
            (PROJECT_RUNS, "1.5"),
            (PROJECT_RUNS, "-1"),
            (PROJECT_RUNS, "0"),
            (PROJECT_MEMORY_MIB, "16GiB"),
            (PROJECT_MEMORY_MIB, "0.5"),
            (PROJECT_MEMORY_MIB, "-256"),
            (PROJECT_MEMORY_MIB, "0"),
            (PROJECT_MEMORY_MIB, "255"),
            (PROJECT_MEMORY_MIB, "99999999999999999999"),
            (PROJECT_MEMORY_MIB, "17592186044416"),
        ] {
            let expected = if name == PROJECT_RUNS {
                RUNS_EXPECTED
            } else {
                MEMORY_EXPECTED
            };
            assert_eq!(
                read(&[(name, text)], None).err(),
                Some(invalid(name, expected)),
                "{name}={text}"
            );
        }
    }

    #[test]
    fn a_missing_or_invalid_setting_is_refused() {
        for name in [CONDUCTOR_URL, EGRESS_URL, COMPILED, NODE, COMPILER, WIT] {
            assert!(read(&[], Some(name)).is_err(), "{name}");
        }
        assert!(read(&[(POLL_MILLIS, "soon")], None).is_err());
        assert!(read(&[(TOOLS, "/no/such/folder")], None).is_err());
        let file = concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml");
        assert!(read(&[(COMPILED, file)], None).is_err());
        assert!(read(&[(WIT, "/no/such/file.wit")], None).is_err());
    }

    #[test]
    fn a_compiled_folder_that_is_holds_or_lies_in_the_tools_folder_is_refused() {
        let root = env!("CARGO_MANIFEST_DIR");
        let inside = concat!(env!("CARGO_MANIFEST_DIR"), "/src");
        for (tools, compiled) in [(inside, inside), (inside, root), (root, inside)] {
            let read = read(&[(TOOLS, tools), (COMPILED, compiled)], None);
            assert!(read.is_err(), "{tools} and {compiled}");
        }
    }
}
