//! The files a check judges, and which of their lines are tests.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::error::CheckError;

#[cfg(test)]
mod tests;

/// Extensions of the code the limits apply to.
const CODE_EXTENSIONS: [&str; 9] = ["rs", "ts", "tsx", "js", "jsx", "mjs", "cjs", "py", "sql"];

/// Folders no check reads: build outputs, dependencies and git's own data.
const SKIPPED_FOLDERS: [&str; 4] = [".git", "target", "node_modules", ".moon"];

/// A file of the judged repository, by its path relative to the root.
pub struct RepoFile {
    pub relative: String,
    pub absolute: PathBuf,
}

impl RepoFile {
    pub fn read(&self) -> Result<String, CheckError> {
        fs::read_to_string(&self.absolute).map_err(|error| CheckError::read(&self.absolute, error))
    }

    pub fn is_code(&self) -> bool {
        Path::new(&self.relative)
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| CODE_EXTENSIONS.contains(&extension))
    }

    /// Test files: anything in a `tests` folder, and `tests.rs` modules.
    pub fn is_test(&self) -> bool {
        let path = Path::new(&self.relative);
        path.file_name().is_some_and(|name| name == "tests.rs")
            || path
                .components()
                .any(|component| component.as_os_str() == "tests")
    }

    pub fn file_name(&self) -> &str {
        self.relative.rsplit('/').next().unwrap_or(&self.relative)
    }
}

/// Every file of the repository at `root`: those git tracks or would track when it is a
/// repository, and otherwise every file outside the skipped folders.
pub fn files(root: &Path) -> Result<Vec<RepoFile>, CheckError> {
    let relatives = if root.join(".git").exists() {
        git_files(root)?
    } else {
        let mut found = Vec::new();
        walk(root, root, &mut found)?;
        found
    };
    let mut files: Vec<RepoFile> = relatives
        .into_iter()
        .filter(|relative| {
            !relative
                .split('/')
                .any(|part| SKIPPED_FOLDERS.contains(&part))
        })
        .map(|relative| RepoFile {
            absolute: root.join(&relative),
            relative,
        })
        .filter(|file| file.absolute.is_file())
        .collect();
    files.sort_by(|left, right| left.relative.cmp(&right.relative));
    Ok(files)
}

/// The code files that are not tests: what the limits judge.
pub fn code_without_tests(root: &Path) -> Result<Vec<RepoFile>, CheckError> {
    Ok(files(root)?
        .into_iter()
        .filter(|file| file.is_code() && !file.is_test())
        .collect())
}

/// The lines of a file that are not tests.
pub fn lines_without_tests(text: &str) -> usize {
    test_lines(text).iter().filter(|is_test| !**is_test).count()
}

/// The file with every test line left empty, so the lines that stay keep their numbers.
pub fn blank_tests(text: &str) -> String {
    text.lines()
        .zip(test_lines(text))
        .map(|(line, is_test)| if is_test { "" } else { line })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Whether each line is a test: in Rust, a top-level `#[cfg(test)]` module, up to the closing
/// brace rustfmt puts in the first column.
fn test_lines(text: &str) -> Vec<bool> {
    let lines: Vec<&str> = text.lines().collect();
    let mut marks = vec![false; lines.len()];
    let mut index = 0;
    while index < lines.len() {
        let opens_module = lines
            .get(index + 1)
            .is_some_and(|next| next.starts_with("mod "));
        if lines[index].trim_end() != "#[cfg(test)]" || !opens_module {
            index += 1;
            continue;
        }
        let mut end = index + 1;
        if lines[end].trim_end().ends_with('{') {
            end = (end + 1..lines.len())
                .find(|&at| lines[at].trim_end() == "}")
                .unwrap_or(lines.len() - 1);
        }
        marks[index..=end].fill(true);
        index = end + 1;
    }
    marks
}

/// Runs `judge` over a temporary copy of the code files without tests that `keep` selects, with
/// their tests blanked, so external tools measure only the code. It gets the copy's root and the
/// files' relative paths; the copy is removed afterwards.
pub fn with_code_without_tests<T>(
    root: &Path,
    keep: impl Fn(&RepoFile) -> bool,
    judge: impl FnOnce(&Path, &[String]) -> Result<T, CheckError>,
) -> Result<T, CheckError> {
    let copy = temporary_folder()?;
    let mut relatives = Vec::new();
    for file in code_without_tests(root)?
        .into_iter()
        .filter(|file| keep(file))
    {
        let target = copy.join(&file.relative);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|error| CheckError::read(parent, error))?;
        }
        fs::write(&target, blank_tests(&file.read()?))
            .map_err(|error| CheckError::read(&target, error))?;
        relatives.push(file.relative);
    }
    let judged = judge(&copy, &relatives);
    let removed = fs::remove_dir_all(&copy).map_err(|error| CheckError::read(&copy, error));
    let result = judged?;
    removed.map(|()| result)
}

fn temporary_folder() -> Result<PathBuf, CheckError> {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos());
    let folder = std::env::temp_dir().join(format!("xor-checks-{}-{unique}", std::process::id()));
    fs::create_dir_all(&folder).map_err(|error| CheckError::read(&folder, error))?;
    Ok(folder)
}

fn git_files(root: &Path) -> Result<Vec<String>, CheckError> {
    let output = Command::new("git")
        .args([
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
        ])
        .current_dir(root)
        .output()
        .map_err(|error| CheckError::Tool {
            tool: "git".to_owned(),
            detail: error.to_string(),
        })?;
    if !output.status.success() {
        return Err(CheckError::Tool {
            tool: "git".to_owned(),
            detail: String::from_utf8_lossy(&output.stderr).into_owned(),
        });
    }
    Ok(String::from_utf8_lossy(&output.stdout)
        .split('\0')
        .filter(|relative| !relative.is_empty())
        .map(str::to_owned)
        .collect())
}

fn walk(root: &Path, folder: &Path, found: &mut Vec<String>) -> Result<(), CheckError> {
    let entries = fs::read_dir(folder).map_err(|error| CheckError::read(folder, error))?;
    for entry in entries {
        let path = entry
            .map_err(|error| CheckError::read(folder, error))?
            .path();
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default();
        if path.is_dir() && !SKIPPED_FOLDERS.contains(&name) {
            walk(root, &path, found)?;
        } else if path.is_file() {
            found.push(relative_path(root, &path));
        }
    }
    Ok(())
}

fn relative_path(root: &Path, path: &Path) -> String {
    let relative = path.strip_prefix(root).unwrap_or(path);
    relative
        .components()
        .map(|component| component.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}
