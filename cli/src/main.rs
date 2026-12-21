//! `xor`, the command line a builder starts, signs in, creates and deploys projects with, and reads
//! their agent sessions' traces with. Its modules are `templates`, `session`, `projects`, `deploy`
//! and `traces`; this file reads the arguments and runs one command.

mod commands;
mod deploy;
mod platform;
mod projects;
mod session;
mod templates;
mod traces;

use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{ArgMatches, CommandFactory, FromArgMatches, Parser, Subcommand};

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
    /// waits for a project admin.
    Deploy {
        folder: Option<PathBuf>,
        /// The platform to deploy to, instead of the one `xor login` chose.
        #[arg(long, value_name = "ADDRESS")]
        platform: Option<String>,
        /// The project's id, instead of the one in `xor/.xor/project.json`.
        #[arg(long, value_name = "ID")]
        project: Option<String>,
    },
    /// Lists a project's newest agent sessions, newest first: each one's id, agent, state and
    /// when it was opened.
    Sessions {
        /// How many sessions to show, from 1 to 100; the platform shows 20 without it.
        #[arg(long, value_name = "COUNT", value_parser = clap::value_parser!(u8).range(1..=i64::from(traces::MOST_SESSIONS)))]
        limit: Option<u8>,
        /// The platform to ask, instead of the one `xor login` chose.
        #[arg(long, value_name = "ADDRESS")]
        platform: Option<String>,
        /// The project's id, instead of the one in `xor/.xor/project.json`.
        #[arg(long, value_name = "ID")]
        project: Option<String>,
    },
    /// Shows a session's trace: each turn's model steps and tool calls with their state, timings,
    /// provider, model, tokens, finish reason and error code, never what was written or read.
    Trace {
        /// The session's id, as `xor sessions` lists it.
        session: String,
        /// The platform to ask, instead of the one `xor login` chose.
        #[arg(long, value_name = "ADDRESS")]
        platform: Option<String>,
        /// The project's id, instead of the one in `xor/.xor/project.json`.
        #[arg(long, value_name = "ID")]
        project: Option<String>,
    },
}

#[derive(Subcommand)]
enum ProjectsCommand {
    /// Creates a project trusting each `--oidc` issuer with the `--client-id` that follows it,
    /// stores each provider's client secret sealed so only the platform's credential store opens
    /// it, prints the project's id and its first project admin's invitation, and writes the id to
    /// `xor/.xor/project.json`. Each client secret is read at a hidden prompt, or, when standard
    /// input is not a terminal, one per line in the order of the `--oidc` options.
    Create {
        name: String,
        /// An OIDC issuer the project trusts to sign its people in; give it once per issuer,
        /// each followed by its `--client-id`.
        #[arg(long = "oidc", value_name = "ISSUER", required = true)]
        oidc: Vec<String>,
        /// The platform's client id at the `--oidc` issuer just before it.
        #[arg(long = "client-id", value_name = "ID", required = true)]
        client_id: Vec<String>,
        /// The platform to create it on, instead of the one `xor login` chose.
        #[arg(long, value_name = "ADDRESS")]
        platform: Option<String>,
    },
}

/// The values of the option `id` of `xor projects create`, each with its position among the
/// arguments, so each `--oidc` is paired with the `--client-id` that follows it.
fn positioned(matches: &ArgMatches, id: &str, values: Vec<String>) -> Vec<(usize, String)> {
    let create = matches
        .subcommand_matches("projects")
        .and_then(|projects| projects.subcommand_matches("create"));
    let positions = create.and_then(|create| create.indices_of(id));
    positions.into_iter().flatten().zip(values).collect()
}

/// Runs the command the arguments name.
async fn run(arguments: Arguments, matches: &ArgMatches) -> anyhow::Result<commands::Done> {
    match arguments.command {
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
                    client_id,
                    platform,
                },
        } => {
            let issuers = positioned(matches, "oidc", oidc);
            let client_ids = positioned(matches, "client_id", client_id);
            commands::create_project(&name, &issuers, &client_ids, platform.as_deref()).await
        }
        Command::Deploy {
            folder,
            platform,
            project,
        } => {
            let folder = folder.unwrap_or_else(|| PathBuf::from("xor"));
            commands::deploy(&folder, platform.as_deref(), project.as_deref()).await
        }
        Command::Sessions {
            limit,
            platform,
            project,
        } => commands::sessions(limit, platform.as_deref(), project.as_deref()).await,
        Command::Trace {
            session,
            platform,
            project,
        } => commands::trace(&session, platform.as_deref(), project.as_deref()).await,
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    let matches = Arguments::command().get_matches();
    let arguments = Arguments::from_arg_matches(&matches).unwrap_or_else(|error| error.exit());
    let outcome = run(arguments, &matches).await;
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

#[cfg(test)]
mod tests {
    use super::*;

    /// The issuers and client ids `xor projects create` was given, paired as the command pairs them.
    fn paired(arguments: &[&str]) -> Result<Vec<(String, String)>, String> {
        let words = ["xor", "projects", "create", "notes"]
            .iter()
            .chain(arguments);
        let matches = Arguments::command()
            .try_get_matches_from(words)
            .map_err(|error| error.to_string())?;
        let parsed = Arguments::from_arg_matches(&matches).map_err(|error| error.to_string())?;
        let Command::Projects {
            command: ProjectsCommand::Create {
                oidc, client_id, ..
            },
        } = parsed.command
        else {
            return Err("not `projects create`".to_owned());
        };
        let issuers = positioned(&matches, "oidc", oidc);
        let client_ids = positioned(&matches, "client_id", client_id);
        projects::pair(&issuers, &client_ids).map_err(|refusal| refusal.to_string())
    }

    #[test]
    fn each_oidc_takes_the_client_id_that_follows_it() {
        let given = [
            "--oidc",
            "https://a.example",
            "--client-id",
            "a-client",
            "--platform",
            "http://127.0.0.1:8080",
            "--oidc",
            "https://b.example",
            "--client-id",
            "b-client",
        ];
        let pairs = paired(&given).unwrap();
        assert_eq!(
            pairs,
            [
                ("https://a.example".to_owned(), "a-client".to_owned()),
                ("https://b.example".to_owned(), "b-client".to_owned()),
            ]
        );
    }

    #[test]
    fn options_out_of_their_pairs_are_refused() {
        for given in [
            &["--client-id", "a-client", "--oidc", "https://a.example"][..],
            &[
                "--oidc",
                "https://a.example",
                "--oidc",
                "https://b.example",
                "--client-id",
                "a-client",
                "--client-id",
                "b-client",
            ][..],
            &["--oidc", "https://a.example"][..],
        ] {
            assert!(paired(given).is_err(), "{given:?}");
        }
    }

    #[test]
    fn sessions_takes_a_limit_from_1_to_100() {
        let parsed = |limit: &str| {
            let words = ["xor", "sessions", "--limit", limit];
            Arguments::try_parse_from(words).map(|parsed| match parsed.command {
                Command::Sessions { limit, .. } => limit,
                _ => None,
            })
        };
        assert_eq!(parsed("1").unwrap(), Some(1));
        assert_eq!(parsed("100").unwrap(), Some(100));
        for refused in ["0", "101", "-1", "many"] {
            assert!(parsed(refused).is_err(), "{refused}");
        }
    }
}
