//! Files on the builder's disk.

use std::io::ErrorKind;
use std::path::Path;

use super::super::ports::{Files, PortError};

pub struct LocalFiles;

impl Files for LocalFiles {
    fn read(&self, path: &Path) -> Result<Option<String>, PortError> {
        match std::fs::read_to_string(path) {
            Ok(text) => Ok(Some(text)),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
            Err(error) => Err(PortError(format!(
                "{} could not be read: {error}",
                path.display()
            ))),
        }
    }

    fn write(&self, path: &Path, text: &str) -> Result<(), PortError> {
        let failed = |error: std::io::Error| PortError(format!("{}: {error}", path.display()));
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder).map_err(failed)?;
        }
        std::fs::write(path, text).map_err(failed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_written_with_its_folders_and_read_back() {
        let folder = std::env::temp_dir().join(format!("xor-cli-files-{}", std::process::id()));
        let path = folder.join(".xor/project.json");
        assert_eq!(LocalFiles.read(&path), Ok(None));
        LocalFiles.write(&path, "{}\n").unwrap();
        assert_eq!(LocalFiles.read(&path), Ok(Some("{}\n".to_owned())));
        std::fs::remove_dir_all(folder).unwrap();
    }
}
