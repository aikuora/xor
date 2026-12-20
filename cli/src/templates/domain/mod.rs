//! A template: its name, the feature its description says, its files, and the texts `xor init`
//! prints.

use std::fmt::Write;
use std::path::{Path, PathBuf};

/// The template `xor init` copies when none is named.
pub const DEFAULT: &str = "starter";
/// The folder a template becomes, below the folder `xor init` is given.
pub const PROJECT_FOLDER: &str = "xor";
/// The longest name a template may have.
const NAME_MAX: usize = 64;

/// A name that cannot be a template's.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("`{0}` is not a template's name: lowercase letters, digits and `-`, at most 64")]
pub struct InvalidName(pub String);

/// A template's name: one folder of `examples/`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct TemplateName(String);

impl TemplateName {
    pub fn parse(text: &str) -> Result<Self, InvalidName> {
        let valid = !text.is_empty()
            && text.len() <= NAME_MAX
            && !text.starts_with('-')
            && text
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-');
        if valid {
            Ok(Self(text.to_owned()))
        } else {
            Err(InvalidName(text.to_owned()))
        }
    }

    pub fn default_template() -> Self {
        Self(DEFAULT.to_owned())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for TemplateName {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.pad(&self.0)
    }
}

/// A template and the feature it shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Template {
    pub name: TemplateName,
    pub description: String,
}

/// A path below `xor/` made only of plain names, so a file can never land outside it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct FilePath(Vec<String>);

impl FilePath {
    /// The path of `text`, separated by `/`, or `None` when it is empty, absolute, or holds `.`,
    /// `..`, an empty name, a character that means a path elsewhere on some system, or a control
    /// character, since `xor init` prints each path and an archive must not draw on the terminal.
    pub fn parse(text: &str) -> Option<Self> {
        let names: Vec<String> = text.split('/').map(str::to_owned).collect();
        let plain = |name: &String| {
            !name.is_empty()
                && name != "."
                && name != ".."
                && !name.contains(['\\', ':'])
                && !name.chars().any(char::is_control)
        };
        names.iter().all(plain).then_some(Self(names))
    }

    pub fn names(&self) -> &[String] {
        &self.0
    }
}

impl std::fmt::Display for FilePath {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0.join("/"))
    }
}

/// One file of a template.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemplateFile {
    pub path: FilePath,
    pub bytes: Vec<u8>,
}

/// A template's description as one line of text: its first line, without control characters.
pub fn one_line(description: &str) -> String {
    description
        .lines()
        .next()
        .unwrap_or_default()
        .chars()
        .filter(|character| !character.is_control())
        .collect::<String>()
        .trim()
        .to_owned()
}

/// One template's line: its name and the feature it shows.
pub fn line(template: &Template, width: usize) -> String {
    format!("{:<width$}  {}", template.name, template.description)
}

/// One line per template, by name.
pub fn list(templates: &[Template]) -> String {
    let width = templates
        .iter()
        .map(|template| template.name.as_str().len())
        .max()
        .unwrap_or_default();
    let mut sorted: Vec<&Template> = templates.iter().collect();
    sorted.sort_by(|left, right| left.name.cmp(&right.name));
    sorted
        .into_iter()
        .fold(String::new(), |mut text, template| {
            let _ = writeln!(text, "{}", line(template, width));
            text
        })
}

/// What `xor init` prints once it created `xor/` in `folder`: each file, then the next commands.
pub fn created(folder: &Path, template: &TemplateName, files: &[FilePath]) -> String {
    let project = if folder == Path::new(".") {
        PathBuf::from(PROJECT_FOLDER)
    } else {
        folder.join(PROJECT_FOLDER)
    };
    let mut text = format!(
        "Created {} from the {template} template:\n",
        project.display()
    );
    let mut sorted: Vec<&FilePath> = files.iter().collect();
    sorted.sort();
    for file in sorted {
        let _ = writeln!(text, "  {}", project.join(file.to_string()).display());
    }
    text.push_str("Next:\n");
    if folder != Path::new(".") {
        let _ = writeln!(text, "  cd {}", shell_word(&folder.display().to_string()));
    }
    text.push_str(
        "  pnpm --dir xor install\n  \
         xor login --operator <address>\n  \
         xor projects create <name> --oidc <issuer> --client-id <id>\n  \
         xor deploy\n",
    );
    text
}

/// `text` as one word a shell reads as it is: unchanged when no shell gives its characters a
/// meaning, otherwise between single quotes, so a copied `cd` works with any folder.
fn shell_word(text: &str) -> String {
    const PLAIN: &str = "._/-+@%=,:";
    let plain = !text.is_empty()
        && text
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || PLAIN.contains(character));
    if plain {
        text.to_owned()
    } else {
        format!("'{}'", text.replace('\'', r"'\''"))
    }
}

#[cfg(test)]
mod tests;
