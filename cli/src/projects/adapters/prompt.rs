//! Each provider's client secret from standard input: a hidden prompt per provider at a terminal,
//! or one line per provider, in the order the `--oidc` options were given, when it is piped, as in
//! scripts and CI.

use std::io::{BufRead, IsTerminal, Read};

use super::super::ports::{PortError, Secrets};

/// The most read from piped input for one secret; a client secret is far shorter.
const PIPED_MAX_BYTES: u64 = 4096;

pub struct TerminalSecrets;

impl Secrets for TerminalSecrets {
    fn client_secret(&self, issuer: &str) -> Result<String, PortError> {
        let failed = |error: &dyn std::fmt::Display| PortError(error.to_string());
        if std::io::stdin().is_terminal() {
            return dialoguer::Password::new()
                .with_prompt(format!("Client secret of {issuer}"))
                .interact()
                .map_err(|error| failed(&error));
        }
        let mut line = String::new();
        let read = std::io::stdin()
            .lock()
            .take(PIPED_MAX_BYTES)
            .read_line(&mut line)
            .map_err(|error| failed(&error))?;
        if read == 0 {
            return Err(PortError(
                "standard input ended: give one client secret per line, in the order of the `--oidc` options".to_owned(),
            ));
        }
        Ok(line)
    }
}
