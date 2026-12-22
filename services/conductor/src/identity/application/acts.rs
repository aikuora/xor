//! Admin acts: asked for first, about what they name, and answered with the sign-in to make for it
//! at the session person's own provider, then performed once by the same session, which performs
//! their effect.

use protocol::{ModelProvider, ProjectKey, Sealed};

use crate::database::StoreError;
use crate::ids::{ActId, PersonId, ProjectId, RevocationId};

use super::super::domain::{Act, ActKind, ActRefusal, ActState, Purpose, Target};
use super::super::ports::{
    ActClaim, EffectRefusal, Effects, IdentityStore, NewAct, Providers, Refusals, RelyingParty,
    Tenants,
};
use super::{Admin, Console, Ports, StartRefusal, Started, begin};

/// Why an act is not performed.
#[derive(Debug, thiserror::Error)]
pub enum PerformRefusal {
    #[error("no such act of this session")]
    NotFound,
    #[error(
        "entering a credential carries exactly one sealed credential; no other act carries one"
    )]
    Payload,
    #[error(transparent)]
    Refused(#[from] ActRefusal),
    #[error(transparent)]
    Effect(#[from] EffectRefusal),
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// An act just asked for, and the project's key to seal for it when it enters a credential.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asked {
    pub act: NewAct,
    pub key: Option<ProjectKey>,
    pub started: Started,
}

/// An act once performed: its kind, the revocation it made, when it revoked, and the secret it
/// gave, when it added an app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Performed {
    pub kind: ActKind,
    pub revocation: Option<RevocationId>,
    pub secret: Option<String>,
}

/// What an act's effect made: a revocation, or an app's secret.
#[derive(Debug, Default)]
struct Made {
    revocation: Option<RevocationId>,
    secret: Option<String>,
}

impl Made {
    fn revocation(revocation: RevocationId) -> Self {
        Self {
            revocation: Some(revocation),
            secret: None,
        }
    }
}

/// Keeps `act` for `admin`'s session and starts the sign-in it needs, at the issuer the session's
/// person signed in through, whatever issuer the request names. Entering a credential is answered
/// with the project's key too, asked of `vault` first, so nothing is kept when it cannot be had.
pub async fn ask<S: IdentityStore, P: Providers, R: RelyingParty, T: Tenants, F: Refusals>(
    (ports, effects): (&Ports<'_, S, P, R, T, F>, &impl Effects),
    console: &Console,
    admin: &Admin,
    act: &Act,
) -> Result<Asked, StartRefusal> {
    let key = if act.kind.has_ticket() {
        Some(
            effects
                .project_key(&admin.project)
                .await
                .map_err(|_| StartRefusal::Vault)?,
        )
    } else {
        None
    };
    let act = ports
        .store
        .create_act(&admin.project, &admin.session, act)
        .await?;
    let purpose = Purpose::Reauthenticate {
        session: admin.session.id.clone(),
        act: act.id.clone(),
    };
    let issuer = &admin.session.person.issuer;
    let started = begin(ports, console, &admin.project, issuer, &purpose).await?;
    Ok(Asked { act, key, started })
}

/// Performs the effect of the act `state` holds, as `admin`; what it made.
async fn effect(
    effects: &impl Effects,
    admin: &Admin,
    state: &ActState,
    sealed: Option<&Sealed>,
) -> Result<Made, EffectRefusal> {
    let acting = (&admin.project, admin.person());
    match (&state.act.target, sealed) {
        (Target::Version { version, hash }, _) => {
            effects.approve(acting, (version, hash)).await?;
            Ok(Made::default())
        }
        (Target::Connector(connector), Some(sealed)) => {
            ticketed(state, sealed)?;
            effects.enter(acting, connector, sealed).await?;
            Ok(Made::default())
        }
        (Target::Connector(connector), None) => {
            Ok(Made::revocation(effects.revoke(acting, connector).await?))
        }
        (Target::ModelProvider { name, kind }, _) => {
            let provider = ModelProvider {
                name: name.clone(),
                kind: *kind,
            };
            model_effect(effects, (acting, state), &provider, sealed).await
        }
        (Target::App { issuer, client_id }, _) => {
            app_effect(effects, acting, state.act.kind, (issuer, client_id)).await
        }
    }
}

/// Enters `provider`'s key `sealed` when the act enters one, or revokes its live key.
async fn model_effect(
    effects: &impl Effects,
    (acting, state): ((&ProjectId, &PersonId), &ActState),
    provider: &ModelProvider,
    sealed: Option<&Sealed>,
) -> Result<Made, EffectRefusal> {
    let Some(sealed) = sealed else {
        return Ok(Made::revocation(
            effects.revoke_model(acting, &provider.name).await?,
        ));
    };
    ticketed(state, sealed)?;
    effects.enter_model(acting, provider, sealed).await?;
    Ok(Made::default())
}

/// Adds the app, which is given its secret, or removes it.
async fn app_effect(
    effects: &impl Effects,
    acting: (&ProjectId, &PersonId),
    kind: ActKind,
    app: (&str, &str),
) -> Result<Made, EffectRefusal> {
    if kind == ActKind::AddApp {
        let secret = effects.add_app(acting, app).await?;
        Ok(Made {
            revocation: None,
            secret: Some(secret),
        })
    } else {
        effects.remove_app(acting, app).await?;
        Ok(Made::default())
    }
}

/// Sealed bytes are entered only by the act whose ticket they name.
fn ticketed(state: &ActState, sealed: &Sealed) -> Result<(), EffectRefusal> {
    let issued = state.ticket.as_deref().unwrap_or_default();
    if issued.eq_ignore_ascii_case(&sealed.ticket) {
        Ok(())
    } else {
        Err(EffectRefusal::OtherTicket)
    }
}

/// Performs `act` of `admin`'s session once, within 5 minutes of a sign-in made for it after it
/// was asked for, with its effect; another session's act is not found. An effect that fails leaves
/// the act unperformed, so nothing of it is done twice.
pub async fn perform(
    (store, effects): (&impl IdentityStore, &impl Effects),
    admin: &Admin,
    act: &ActId,
    sealed: Option<&Sealed>,
) -> Result<Performed, PerformRefusal> {
    let (state, claim) = store
        .act(&admin.project, &admin.session.id, act)
        .await?
        .ok_or(PerformRefusal::NotFound)?;
    state.performable()?;
    if state.act.kind.has_ticket() != sealed.is_some() {
        return Err(PerformRefusal::Payload);
    }
    let made = effect(effects, admin, &state, sealed).await?;
    claim.perform().await?;
    Ok(Performed {
        kind: state.act.kind,
        revocation: made.revocation,
        secret: made.secret,
    })
}
