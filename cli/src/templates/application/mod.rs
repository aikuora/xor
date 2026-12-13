//! Starting a project from a template: the folder must have no `xor/`, the template is the default,
//! a named one or one picked from the list, and its files become `xor/`.

use std::path::{Path, PathBuf};

use super::domain::{FilePath, PROJECT_FOLDER, Template, TemplateName};
use super::ports::{Choose, Folder, PortError, Templates};

/// The ports `xor init` needs, apart so the use case takes them as one.
pub struct Ports<T, C, F> {
    pub templates: T,
    pub choose: C,
    pub folder: F,
}

/// Which template to copy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pick {
    Default,
    /// Picked from the list, at a terminal.
    Ask,
    Named(TemplateName),
}

/// What `xor init` did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// The template became `xor/`, with these files.
    Created {
        template: TemplateName,
        files: Vec<FilePath>,
    },
    /// Nobody was there to pick, so only the list is shown and nothing is written.
    Listed(Vec<Template>),
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum InitError {
    #[error("{0} already exists: xor init creates xor/ only in a folder that has none")]
    Exists(String),
    #[error("there is no template named {0}: xor init --template lists them")]
    NoSuchTemplate(TemplateName),
    #[error("no template was found")]
    NoTemplates,
    #[error("{0}")]
    Port(#[from] PortError),
}

/// What asking gave: the template picked, or only the list when nobody is there to pick.
enum Asked {
    Picked(TemplateName),
    Listed(Vec<Template>),
}

async fn ask(templates: &impl Templates, choose: &impl Choose) -> Result<Asked, InitError> {
    let found = templates.list().await?;
    if found.is_empty() {
        return Err(InitError::NoTemplates);
    }
    if !choose.interactive() {
        return Ok(Asked::Listed(found));
    }
    let index = choose.pick(&found)?;
    found
        .get(index)
        .map(|picked| Asked::Picked(picked.name.clone()))
        .ok_or_else(|| PortError(format!("no template is number {index}")).into())
}

/// Copies the template into `folder`'s new `xor/`, or lists the templates when it has to ask and
/// nobody is there to answer.
pub async fn init<T: Templates, C: Choose, F: Folder>(
    ports: &Ports<T, C, F>,
    folder: &Path,
    pick: &Pick,
) -> Result<Outcome, InitError> {
    let project: PathBuf = folder.join(PROJECT_FOLDER);
    if ports.folder.exists(&project)? {
        return Err(InitError::Exists(project.display().to_string()));
    }
    let name = match pick {
        Pick::Default => TemplateName::default_template(),
        Pick::Named(name) => name.clone(),
        Pick::Ask => match ask(&ports.templates, &ports.choose).await? {
            Asked::Picked(name) => name,
            Asked::Listed(found) => return Ok(Outcome::Listed(found)),
        },
    };
    let files = ports
        .templates
        .files(&name)
        .await?
        .ok_or_else(|| InitError::NoSuchTemplate(name.clone()))?;
    ports.folder.create(&project, &files)?;
    Ok(Outcome::Created {
        template: name,
        files: files.into_iter().map(|file| file.path).collect(),
    })
}

#[cfg(test)]
mod tests;
