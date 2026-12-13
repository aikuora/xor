//! The list of templates at a terminal, picked with the arrow keys and Enter.

use std::io::IsTerminal;

use super::super::domain::{DEFAULT, Template, line};
use super::super::ports::{Choose, PortError};

pub struct TerminalChoose;

impl Choose for TerminalChoose {
    /// The list is drawn on standard error and read from standard input, so both must be a
    /// terminal.
    fn interactive(&self) -> bool {
        std::io::stdin().is_terminal() && std::io::stderr().is_terminal()
    }

    fn pick(&self, templates: &[Template]) -> Result<usize, PortError> {
        let width = templates
            .iter()
            .map(|template| template.name.as_str().len())
            .max()
            .unwrap_or_default();
        let default = templates
            .iter()
            .position(|template| template.name.as_str() == DEFAULT)
            .unwrap_or_default();
        dialoguer::Select::new()
            .with_prompt("Pick a template")
            .items(templates.iter().map(|template| line(template, width)))
            .default(default)
            .interact()
            .map_err(|error| PortError(error.to_string()))
    }
}
