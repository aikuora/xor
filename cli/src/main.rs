//! `xor`, the command line a builder starts, signs in, creates and deploys projects with. Its
//! modules are `templates`, `session`, `projects` and `deploy`; this file reads the arguments and
//! runs one command.

mod commands;
mod deploy;
mod platform;
mod projects;
mod session;
mod templates;

use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};

/// Deploys Xor projects: the tools an AI can call and the connectors they call.
#[derive(Parser)]
#[command(name = "xor", version)]
struct Arguments {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Creates `xor/` in the current folder, or in FOLDER, from a template on `main` of
    /// `aikuora/xor`: the default one, or the one `--template` names or lets you pick.
    Init {
        folder: Option<PathBuf>,
        /// The template to copy. Without a name, it lists the templates to pick one with the
        /// arrow keys at a terminal, and elsewhere only prints them. The word after `-T` is a
        /// template's name, so FOLDER goes before it.
        #[arg(short = 'T', long, value_name = "NAME", num_args = 0..=1)]
        #[expect(
            clippy::option_option,
            reason = "clap tells `-T` alone from `-T NAME` this way"
        )]
        template: Option<Option<String>>,
    },
    /// Keeps a platform's operator credential in the system's keychain and makes it the platform
    /// later commands use. The credential comes from standard input, or a hidden prompt.
    Login {
        /// The platform's address, such as `https://xor.acme.example`.
        #[arg(long, value_name = "ADDRESS")]
        operator: String,
    },
    /// Removes a platform's operator credential from the system's keychain.
    Logout {
        /// The platform's address, as given to `xor login`.
        #[arg(long, value_name = "ADDRESS")]
        operator: String,
    },
    /// The projects of a platform.
    Projects {
        #[command(subcommand)]
        command: ProjectsCommand,
    },
    /// Builds the project in `xor/`, or in FOLDER, uploads it as a new version and shows what
    /// waits for a tenant admin.
    Deploy {
        folder: Option<PathBuf>,
        /// The platform to deploy to, instead of the one `xor login` chose.
        #[arg(long, value_name = "ADDRESS")]
        platform: Option<String>,
        /// The project's id, instead of the one in `xor/.xor/project.json`.
        #[arg(long, value_name = "ID")]
        project: Option<String>,
    },
}

#[derive(Subcommand)]
enum ProjectsCommand {
    /// Creates a project, prints its id and its first tenant admin's invitation, and writes the id
    /// to `xor/.xor/project.json`.
    Create {
        name: String,
        /// An OIDC issuer the project trusts to sign its people in; give it once per issuer.
        #[arg(long = "oidc", value_name = "ISSUER", required = true, num_args = 1..)]
        oidc: Vec<String>,
        /// The platform to create it on, instead of the one `xor login` chose.
        #[arg(long, value_name = "ADDRESS")]
        platform: Option<String>,
    },
}

#[tokio::main]
async fn main() -> ExitCode {
    let arguments = Arguments::parse();
    let outcome = match arguments.command {
        Command::Init { folder, template } => {
            let folder = folder.unwrap_or_else(|| PathBuf::from("."));
            let template = match &template {
                None => commands::Requested::Default,
                Some(None) => commands::Requested::Ask,
                Some(Some(name)) => commands::Requested::Named(name),
            };
            commands::init(&folder, template).await
        }
        Command::Login { operator } => commands::login(&operator),
        Command::Logout { operator } => commands::logout(&operator),
        Command::Projects {
            command:
                ProjectsCommand::Create {
                    name,
                    oidc,
                    platform,
                },
        } => commands::create_project(&name, &oidc, platform.as_deref()).await,
        Command::Deploy {
            folder,
            platform,
            project,
        } => {
            let folder = folder.unwrap_or_else(|| PathBuf::from("xor"));
            commands::deploy(&folder, platform.as_deref(), project.as_deref()).await
        }
    };
    match outcome {
        Ok(commands::Done { text, success }) => {
            let _ = std::io::stdout().lock().write_all(text.as_bytes());
            if success {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Err(error) => {
            let _ = writeln!(std::io::stderr().lock(), "xor: {error}");
            ExitCode::FAILURE
        }
    }
}
