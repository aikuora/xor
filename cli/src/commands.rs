//! Each command: the adapters it needs, its use case, and the text it prints.

use std::path::Path;
use std::time::Duration;

use link::Link;

use crate::deploy::{self, PlatformApi, Pnpm, Sleep};
use crate::projects::{self, HpkeSealer, LocalFiles, NewProject, OperationApi, TerminalSecrets};
use crate::session::{self, ConfigFolder, Session, SystemKeychain, TerminalPrompt};
use crate::templates::{
    self, GitHubArchive, LocalFolder, Outcome, Pick, TemplateName, TerminalChoose,
};
use crate::traces::{self, SessionId};

/// The folder whose project file names the project when `--project` does not.
const PROJECT_FOLDER: &str = "xor";

/// The pause between reads of a version that builds.
const POLL: Duration = Duration::from_secs(1);

/// What a command prints, and whether it succeeded.
pub struct Done {
    pub text: String,
    pub success: bool,
}

impl Done {
    fn success(text: String) -> Self {
        Self {
            text,
            success: true,
        }
    }
}

/// The template `xor init` was asked for, its name not yet checked.
pub enum Requested<'a> {
    Default,
    Ask,
    Named(&'a str),
}

/// Copies the template into `folder`'s new `xor/`, or lists the templates.
pub async fn init(folder: &Path, template: Requested<'_>) -> anyhow::Result<Done> {
    let pick = match template {
        Requested::Default => Pick::Default,
        Requested::Ask => Pick::Ask,
        Requested::Named(name) => Pick::Named(TemplateName::parse(name)?),
    };
    let ports = templates::Ports {
        templates: GitHubArchive::new(Link::new(templates::BASE)?),
        choose: TerminalChoose,
        folder: LocalFolder,
    };
    let text = match templates::init(&ports, folder, &pick).await? {
        Outcome::Created { template, files } => templates::created(folder, &template, &files),
        Outcome::Listed(found) => templates::list(&found),
    };
    Ok(Done::success(text))
}

pub fn login(address: &str) -> anyhow::Result<Done> {
    let keychain = SystemKeychain::new()?;
    let choice = ConfigFolder::from_environment()?;
    let address = session::login(&keychain, &choice, &TerminalPrompt, address)?;
    Ok(Done::success(format!(
        "Signed in to {address} as its operator; later commands use this platform.\n"
    )))
}

pub fn logout(address: &str) -> anyhow::Result<Done> {
    let keychain = SystemKeychain::new()?;
    let (address, forgotten) = session::logout(&keychain, address)?;
    Ok(Done::success(if forgotten {
        format!("Forgot the operator credential of {address}.\n")
    } else {
        format!("No operator credential of {address} was kept.\n")
    }))
}

fn signed_in(platform: Option<&str>) -> anyhow::Result<(Session, Link)> {
    let keychain = SystemKeychain::new()?;
    let choice = ConfigFolder::from_environment()?;
    let session = session::session(&keychain, &choice, platform)?;
    let link = Link::new(session.address.as_str())?;
    Ok((session, link))
}

/// Creates a project trusting each issuer with the client id that follows it, given with their
/// positions among the arguments.
pub async fn create_project(
    name: &str,
    issuers: &[(usize, String)],
    client_ids: &[(usize, String)],
    platform: Option<&str>,
) -> anyhow::Result<Done> {
    let project = NewProject::parse(name, &projects::pair(issuers, client_ids)?)?;
    let (session, link) = signed_in(platform)?;
    let ports = projects::Ports {
        operation: OperationApi::new(link),
        files: LocalFiles,
        secrets: TerminalSecrets,
        sealer: HpkeSealer,
    };
    let made = projects::create(&ports, &session, &project, Path::new("xor")).await?;
    Ok(Done::success(format!(
        "Project {} created on {}; its id is in {}.\n\
         Each provider's client secret is stored, sealed so only the platform's credential store opens it.\n\
         Its first project admin signs in with this invitation through a governance client, shown only now:\n  {}\n",
        made.id,
        session.address,
        made.file.display(),
        made.invitation
    )))
}

pub async fn deploy(
    folder: &Path,
    platform: Option<&str>,
    project: Option<&str>,
) -> anyhow::Result<Done> {
    let (session, link) = signed_in(platform)?;
    let ports = deploy::Ports {
        builder: Pnpm::new("pnpm"),
        platform: PlatformApi::new(link),
        files: LocalFiles,
        pause: Sleep(POLL),
    };
    let target = deploy::Target {
        folder,
        session: &session,
        project,
    };
    let version = deploy::deploy(&ports, &target).await?;
    Ok(Done {
        text: deploy::answer(&version),
        success: deploy::runs(&version),
    })
}

/// What reading traces takes: the operation API through `link`, and the project's files.
fn trace_ports(link: Link) -> traces::Ports<traces::OperationApi, LocalFiles> {
    traces::Ports {
        operation: traces::OperationApi::new(link),
        files: LocalFiles,
    }
}

pub async fn sessions(
    limit: Option<u8>,
    platform: Option<&str>,
    project: Option<&str>,
) -> anyhow::Result<Done> {
    let (session, link) = signed_in(platform)?;
    let target = traces::Target {
        folder: Path::new(PROJECT_FOLDER),
        session: &session,
        project,
    };
    let (project, read) = traces::sessions(&trace_ports(link), &target, limit).await?;
    Ok(Done::success(traces::listed(&project, &read.sessions)))
}

pub async fn trace(
    id: &str,
    platform: Option<&str>,
    project: Option<&str>,
) -> anyhow::Result<Done> {
    let id = SessionId::parse(id)?;
    let (session, link) = signed_in(platform)?;
    let target = traces::Target {
        folder: Path::new(PROJECT_FOLDER),
        session: &session,
        project,
    };
    let trace = traces::trace(&trace_ports(link), &target, &id).await?;
    Ok(Done::success(traces::traced(&trace)))
}
