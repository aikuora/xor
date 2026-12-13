//! `xor`'s configuration folder, which keeps the address of the platform later commands use in a
//! file of its own: `$XDG_CONFIG_HOME/xor`, else `%APPDATA%\xor` on Windows, else `~/.config/xor`.

use std::io::ErrorKind;
use std::path::PathBuf;

use super::super::ports::{Choice, PortError};

/// The file that holds the current platform's address.
const PLATFORM_FILE: &str = "platform";

pub struct ConfigFolder {
    folder: PathBuf,
}

impl ConfigFolder {
    pub fn new(folder: PathBuf) -> Self {
        Self { folder }
    }

    /// The folder the environment names.
    pub fn from_environment() -> Result<Self, PortError> {
        let set = |name: &str| std::env::var_os(name).filter(|value| !value.is_empty());
        let base = set("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| {
                cfg!(windows)
                    .then(|| set("APPDATA"))
                    .flatten()
                    .map(PathBuf::from)
            })
            .or_else(|| std::env::home_dir().map(|home| home.join(".config")))
            .ok_or_else(|| PortError("no configuration folder: set XDG_CONFIG_HOME".to_owned()))?;
        Ok(Self::new(base.join("xor")))
    }
}

impl Choice for ConfigFolder {
    fn current(&self) -> Result<Option<String>, PortError> {
        let path = self.folder.join(PLATFORM_FILE);
        match std::fs::read_to_string(&path) {
            Ok(text) => Ok(Some(text.trim().to_owned()).filter(|address| !address.is_empty())),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
            Err(error) => Err(PortError(format!("{}: {error}", path.display()))),
        }
    }

    fn choose(&self, address: &str) -> Result<(), PortError> {
        let path = self.folder.join(PLATFORM_FILE);
        let failed = |error: std::io::Error| PortError(format!("{}: {error}", path.display()));
        std::fs::create_dir_all(&self.folder).map_err(failed)?;
        std::fs::write(&path, format!("{address}\n")).map_err(failed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_chosen_platform_is_kept_in_the_folder() {
        let folder = std::env::temp_dir().join(format!("xor-cli-config-{}", std::process::id()));
        let config = ConfigFolder::new(folder.join("xor"));
        assert_eq!(config.current(), Ok(None));
        config.choose("http://127.0.0.1:8080").unwrap();
        assert_eq!(
            config.current(),
            Ok(Some("http://127.0.0.1:8080".to_owned()))
        );
        let text = std::fs::read_to_string(folder.join("xor/platform")).unwrap();
        assert_eq!(text, "http://127.0.0.1:8080\n");
        std::fs::remove_dir_all(folder).unwrap();
    }
}
