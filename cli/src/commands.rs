//! Each command: the adapters it needs, its use case, and the text it prints.

use std::path::Path;
use std::time::Duration;

use link::Link;

use crate::deploy::{self, PlatformApi, Pnpm, Sleep};
use crate::projects::{self, LocalFiles, NewProject, OperationApi};
use crate::session::{self, ConfigFolder, Session, SystemKeychain, TerminalPrompt};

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

pub async fn create_project(
    name: &str,
    oidc: &[String],
    platform: Option<&str>,
) -> anyhow::Result<Done> {
    let project = NewProject::parse(name, oidc)?;
    let (session, link) = signed_in(platform)?;
    let made = projects::create(
        &OperationApi::new(link),
        &LocalFiles,
        &session,
        &project,
        Path::new("xor"),
    )
    .await?;
    Ok(Done::success(format!(
        "Project {} created on {}; its id is in {}.\n\
         Its first tenant admin accepts this invitation, shown only now:\n  {}\n",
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
