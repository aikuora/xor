//! The operator credential from standard input: a hidden prompt at a terminal, or its first line
//! when it is piped, as in scripts and CI.

use std::io::{BufRead, IsTerminal, Read};

use super::super::ports::{PortError, Prompt};

/// The most read from piped input; a credential is far shorter.
const PIPED_MAX_BYTES: u64 = 4096;

pub struct TerminalPrompt;

impl Prompt for TerminalPrompt {
    fn credential(&self, address: &str) -> Result<String, PortError> {
        let failed = |error: &dyn std::fmt::Display| PortError(error.to_string());
        if std::io::stdin().is_terminal() {
            return dialoguer::Password::new()
                .with_prompt(format!("Operator credential of {address}"))
                .interact()
                .map_err(|error| failed(&error));
        }
        let mut line = String::new();
        std::io::stdin()
            .lock()
            .take(PIPED_MAX_BYTES)
            .read_line(&mut line)
            .map_err(|error| failed(&error))?;
        Ok(line)
    }
}
