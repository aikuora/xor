//! Runs the devtools the repository pins, from any folder.

use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use crate::error::CheckError;

/// The repository whose `.prototools` pins the tools: the one this crate belongs to. proto's shims
/// resolve a tool from the configuration of the folder they run in, so a fixture copied to a
/// temporary folder would find none; the tools are located from here and run by their path.
const REPOSITORY: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

/// The absolute path of a tool pinned in `.prototools`.
pub fn pinned(tool: &str) -> Result<PathBuf, CheckError> {
    let output = command_output(
        Command::new("proto")
            .args(["bin", tool, "--reporter", "text"])
            .current_dir(REPOSITORY),
        "proto",
    )?;
    if !output.status.success() {
        return Err(CheckError::MissingTool {
            tool: tool.to_owned(),
        });
    }
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .rev()
        .find_map(path_in_line)
        .ok_or_else(|| CheckError::MissingTool {
            tool: tool.to_owned(),
        })
}

/// Runs `program` in `folder` and returns its output, whatever its exit status.
pub fn run<I, S>(program: &Path, args: I, folder: &Path) -> Result<Output, CheckError>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let name = program.file_name().map_or_else(
        || program.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    );
    command_output(Command::new(program).args(args).current_dir(folder), &name)
}

/// Runs `tool` as the `PATH` finds it, from the repository this crate belongs to, so proto's shim
/// runs the version `.prototools` pins whatever root is judged. Unlike [`pinned`], a program put
/// ahead on the `PATH` replaces it, as a stand-in for a service the tool asks over the network.
pub fn run_on_path<I, S>(tool: &str, args: I) -> Result<Output, CheckError>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    run(Path::new(tool), args, Path::new(REPOSITORY))
}

/// The last lines of a failed tool's output, enough to see why it failed.
pub fn failure_detail(output: &Output) -> String {
    const SHOWN_LINES: usize = 20;
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let lines: Vec<&str> = text.lines().collect();
    lines[lines.len().saturating_sub(SHOWN_LINES)..].join("\n")
}

fn command_output(command: &mut Command, tool: &str) -> Result<Output, CheckError> {
    command.output().map_err(|error| match error.kind() {
        io::ErrorKind::NotFound => CheckError::MissingTool {
            tool: tool.to_owned(),
        },
        _ => CheckError::Tool {
            tool: tool.to_owned(),
            detail: error.to_string(),
        },
    })
}

/// The line that names the tool's binary, an absolute path that exists.
fn path_in_line(line: &str) -> Option<PathBuf> {
    let path = PathBuf::from(line.trim());
    (path.is_absolute() && path.exists()).then_some(path)
}
