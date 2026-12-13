//! Sandbox's configuration, read from the environment and checked before it asks for work.

use std::path::PathBuf;
use std::time::Duration;

use ::config::{SettingError, Settings, invalid};

const CONDUCTOR_URL: &str = "XOR_SANDBOX_CONDUCTOR_URL";
const EGRESS_URL: &str = "XOR_SANDBOX_EGRESS_URL";
const PROJECT_ID: &str = "XOR_SANDBOX_PROJECT_ID";
const TOOLS: &str = "XOR_SANDBOX_TOOLS";
const POLL_MILLIS: &str = "XOR_SANDBOX_POLL_MILLIS";
const NODE: &str = "XOR_SANDBOX_NODE";
const COMPILER: &str = "XOR_SANDBOX_COMPILER";
const WIT: &str = "XOR_SANDBOX_WIT";
const DEFAULT_POLL: Duration = Duration::from_millis(100);

pub struct Config {
    /// `conductor`'s internal listener, where work is handed out.
    pub conductor_url: String,
    /// `egress`, where a run's call goes.
    pub egress_url: String,
    /// The one project whose work this sandbox runs.
    pub project_id: String,
    /// The folder of projects' components, each `<project>.wasm`.
    pub tools: PathBuf,
    /// How long to wait before asking again when there is no work.
    pub poll: Duration,
    /// The Node binary builds compile with.
    pub node: PathBuf,
    /// `compile.mjs`, beside the `node_modules` that hold `ComponentizeJS`.
    pub compiler: PathBuf,
    /// The tool interface a build's component is compiled against.
    pub wit: PathBuf,
}

impl Config {
    pub fn read(
        settings: &Settings<impl Fn(&str) -> Option<String>>,
    ) -> Result<Self, SettingError> {
        let project_id = settings.required(PROJECT_ID)?;
        if !protocol::is_uuid(&project_id) {
            return Err(invalid(PROJECT_ID, "a UUID"));
        }
        Ok(Self {
            node: existing(settings, NODE, Kind::File)?,
            compiler: existing(settings, COMPILER, Kind::File)?,
            wit: existing(settings, WIT, Kind::File)?,
            conductor_url: settings.required(CONDUCTOR_URL)?,
            egress_url: settings.required(EGRESS_URL)?,
            project_id: project_id.to_ascii_lowercase(),
            tools: existing(settings, TOOLS, Kind::Folder)?,
            poll: poll(settings)?,
        })
    }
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
        let folder = env!("CARGO_MANIFEST_DIR");
        let file = concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml");
        let mut pairs: BTreeMap<String, String> = [
            (CONDUCTOR_URL, "http://conductor:8081"),
            (EGRESS_URL, "http://egress:8080"),
            (PROJECT_ID, "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01"),
            (TOOLS, folder),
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
    fn a_missing_or_invalid_setting_is_refused() {
        for name in [
            CONDUCTOR_URL,
            EGRESS_URL,
            PROJECT_ID,
            TOOLS,
            NODE,
            COMPILER,
            WIT,
        ] {
            assert!(read(&[], Some(name)).is_err(), "{name}");
        }
        assert!(read(&[(POLL_MILLIS, "soon")], None).is_err());
        assert!(read(&[(TOOLS, "/no/such/folder")], None).is_err());
        assert!(read(&[(WIT, "/no/such/file.wit")], None).is_err());
        assert!(read(&[(PROJECT_ID, "0b0e7f4e-7c55")], None).is_err());
    }
}
