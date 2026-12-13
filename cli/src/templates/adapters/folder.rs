//! The builder's folder on disk, where a template becomes `xor/`.

use std::io::ErrorKind;
use std::path::Path;

use super::super::domain::TemplateFile;
use super::super::ports::{Folder, PortError};

pub struct LocalFolder;

impl LocalFolder {
    fn write(project: &Path, files: &[TemplateFile]) -> std::io::Result<()> {
        for file in files {
            let path = file
                .path
                .names()
                .iter()
                .fold(project.to_owned(), |path, name| path.join(name));
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(&path, &file.bytes)?;
        }
        Ok(())
    }
}

impl Folder for LocalFolder {
    fn exists(&self, path: &Path) -> Result<bool, PortError> {
        match std::fs::symlink_metadata(path) {
            Ok(_) => Ok(true),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
            Err(error) => Err(PortError(format!("{}: {error}", path.display()))),
        }
    }

    fn create(&self, project: &Path, files: &[TemplateFile]) -> Result<(), PortError> {
        let failed = |error: std::io::Error| PortError(format!("{}: {error}", project.display()));
        if let Some(folder) = project.parent() {
            std::fs::create_dir_all(folder).map_err(failed)?;
        }
        // `create_dir` refuses a folder that appeared since it was checked, so nothing in it is
        // ever overwritten.
        std::fs::create_dir(project).map_err(|error| {
            if error.kind() == ErrorKind::AlreadyExists {
                PortError(format!("{} already exists", project.display()))
            } else {
                failed(error)
            }
        })?;
        Self::write(project, files).map_err(|error| {
            let reason = failed(error);
            match std::fs::remove_dir_all(project) {
                Ok(()) => reason,
                Err(left) => PortError(format!("{reason}; it could not be removed: {left}")),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::templates::domain::FilePath;

    fn scratch(test: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("xor-cli-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        folder
    }

    fn file(path: &str, text: &str) -> TemplateFile {
        TemplateFile {
            path: FilePath::parse(path).unwrap(),
            bytes: text.as_bytes().to_vec(),
        }
    }

    #[test]
    fn a_template_becomes_xor_in_a_folder_made_for_it() {
        let folder = scratch("folder-created");
        let project = folder.join("acme/xor");
        assert_eq!(LocalFolder.exists(&project), Ok(false));
        let files = [
            file("package.json", "{}"),
            file("tools/add-note.ts", "export {};"),
        ];
        LocalFolder.create(&project, &files).unwrap();
        assert_eq!(LocalFolder.exists(&project), Ok(true));
        let written = std::fs::read_to_string(project.join("tools/add-note.ts")).unwrap();
        assert_eq!(written, "export {};");
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn an_existing_xor_is_never_written_into() {
        let folder = scratch("folder-existing");
        let project = folder.join("xor");
        std::fs::create_dir_all(&project).unwrap();
        std::fs::write(project.join("mine.ts"), "kept").unwrap();
        let refused = LocalFolder.create(&project, &[file("mine.ts", "replaced")]);
        assert_eq!(
            refused,
            Err(PortError(format!("{} already exists", project.display())))
        );
        assert_eq!(
            std::fs::read_to_string(project.join("mine.ts")).unwrap(),
            "kept"
        );
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_file_that_cannot_be_written_leaves_no_xor_behind() {
        let folder = scratch("folder-failed");
        let project = folder.join("xor");
        let clashing = [
            file("tools", "a file"),
            file("tools/add-note.ts", "below a file"),
        ];
        assert!(LocalFolder.create(&project, &clashing).is_err());
        assert_eq!(LocalFolder.exists(&project), Ok(false));
        std::fs::remove_dir_all(folder).unwrap();
    }
}
