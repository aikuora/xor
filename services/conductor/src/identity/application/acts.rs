//! Admin acts: asked for first, answered with the sign-in to make for it at the session person's
//! own provider, then performed once by the same session.

use crate::database::StoreError;
use crate::ids::ActId;

use super::super::domain::{ActKind, ActRefusal, Purpose};
use super::super::ports::{
    ActClaim, IdentityStore, NewAct, Providers, Refusals, RelyingParty, Tenants,
};
use super::{Admin, Console, Ports, StartRefusal, Started, begin};

/// Why an act is not performed.
#[derive(Debug, thiserror::Error)]
pub enum PerformRefusal {
    #[error("no such act of this session")]
    NotFound,
    #[error(transparent)]
    Refused(#[from] ActRefusal),
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// Keeps an act of `kind` for `admin`'s session and starts the sign-in it needs, at the issuer the
/// session's person signed in through, whatever issuer the request names.
pub async fn ask<S: IdentityStore, P: Providers, R: RelyingParty, T: Tenants, F: Refusals>(
    ports: &Ports<'_, S, P, R, T, F>,
    console: &Console,
    admin: &Admin,
    kind: ActKind,
) -> Result<(NewAct, Started), StartRefusal> {
    let act = ports
        .store
        .create_act(&admin.project, &admin.session, kind)
        .await?;
    let purpose = Purpose::Reauthenticate {
        session: admin.session.id.clone(),
        act: act.id.clone(),
    };
    let issuer = &admin.session.person.issuer;
    let started = begin(ports, console, &admin.project, issuer, &purpose).await?;
    Ok((act, started))
}

/// Performs `act` of `admin`'s session once, within 5 minutes of a sign-in made for it after it
/// was asked for; another session's act is not found.
pub async fn perform(
    store: &impl IdentityStore,
    admin: &Admin,
    act: &ActId,
) -> Result<ActKind, PerformRefusal> {
    let (state, claim) = store
        .act(&admin.project, &admin.session.id, act)
        .await?
        .ok_or(PerformRefusal::NotFound)?;
    state.performable()?;
    claim.perform().await?;
    Ok(state.kind)
}
