//! What `xor init` needs: where templates come from, a way to pick one, and the folder it writes.

use std::path::Path;

use super::domain::{Template, TemplateFile, TemplateName};

/// Why a port could not do its part.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct PortError(pub String);

/// Where templates come from.
pub trait Templates {
    /// Every template, with the feature it shows.
    async fn list(&self) -> Result<Vec<Template>, PortError>;

    /// A template's files, or `None` when there is no template of that name.
    async fn files(&self, name: &TemplateName) -> Result<Option<Vec<TemplateFile>>, PortError>;
}

/// A list to pick one template from, as the credential has its prompt.
pub trait Choose {
    /// Whether someone is there to pick: standard input and the prompt's output are a terminal.
    fn interactive(&self) -> bool;

    /// The index, in `templates`, of the one picked.
    fn pick(&self, templates: &[Template]) -> Result<usize, PortError>;
}

/// The builder's folder, where the template becomes `xor/`.
pub trait Folder {
    /// Whether anything exists at `path`.
    fn exists(&self, path: &Path) -> Result<bool, PortError>;

    /// Creates `project` and writes the files below it, refusing a `project` that exists and
    /// leaving nothing behind when a file cannot be written.
    fn create(&self, project: &Path, files: &[TemplateFile]) -> Result<(), PortError>;
}
