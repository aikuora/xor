//! Admin acts: asked for first, about what they name, then performed once, which performs their
//! effect. An act asked in a session is answered with the sign-in to make for it at the session
//! person's own provider, and performed by the same session; one asked with a governance token is
//! performed by its person's governance token with the code of a sign-in its client made for it.

use protocol::{ModelProvider, ProjectKey, Sealed};

use crate::database::StoreError;
use crate::ids::{ActId, PersonId, ProjectId, RevocationId};

use super::super::domain::{Act, ActKind, ActRefusal, ActState, Purpose, Target, challenge_of};
use super::super::ports::{
    ActClaim, ActOf, Asker, EffectRefusal, Effects, IdentityStore, NewAct, Providers, Refusals,
    RelyingParty, Spend, Tenants,
};
use super::{Admin, Console, Ending, Ports, StartRefusal, Started, Through, begin};

/// Why an act is not performed.
#[derive(Debug, thiserror::Error)]
pub enum PerformRefusal {
    #[error("no such act of this session, or of this person's governance tokens")]
    NotFound,
    #[error(
        "an act asked with a governance token is performed with the code of a sign-in its client made for it, and the verifier of that sign-in's challenge"
    )]
    Code,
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

/// An act just asked for, the project's key to seal for it when it enters a credential, and, for
/// a session, the sign-in started for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asked {
    pub act: NewAct,
    pub key: Option<ProjectKey>,
    pub started: Option<Started>,
}

/// What performs an act asked with a governance token: the one-time code of the sign-in its client
/// made for it, and the verifier of that sign-in's challenge.
#[derive(Debug, Clone, Copy)]
pub struct Proof<'a> {
    pub code: &'a str,
    pub verifier: &'a str,
}

/// An act once performed: its kind, the revocation it made, when it revoked, the secret it gave,
/// when it added an app, and how many more approvals the changes need, when it approved them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Performed {
    pub kind: ActKind,
    pub revocation: Option<RevocationId>,
    pub secret: Option<String>,
    pub needed: Option<u32>,
}

/// What an act's effect made: a revocation, an app's secret, or the approvals changes still need.
#[derive(Debug, Default)]
struct Made {
    revocation: Option<RevocationId>,
    secret: Option<String>,
    needed: Option<u32>,
}

impl Made {
    fn revocation(revocation: RevocationId) -> Self {
        Self {
            revocation: Some(revocation),
            ..Self::default()
        }
    }

    /// An approval of a version's changes that still needs `needed` more.
    fn approval(needed: u32) -> Self {
        Self {
            needed: Some(needed),
            ..Self::default()
        }
    }
}

/// Keeps `act` for `admin`. A session's act starts the sign-in it needs, at the issuer the
/// session's person signed in through, whatever issuer the request names; a governance token's
/// client sends its person to sign in for it itself. Entering a credential is answered with the
/// project's key too, asked of `vault` first, so nothing is kept when it cannot be had.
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
    let asker = match &admin.through {
        Through::Session(session) => Asker::Session(session),
        Through::Token { id, .. } => Asker::Token(id),
    };
    let act = ports
        .store
        .create_act(&admin.project, (asker, admin.person()), act)
        .await?;
    let Through::Session(session) = &admin.through else {
        return Ok(Asked {
            act,
            key,
            started: None,
        });
    };
    let purpose = Purpose::Reauthenticate {
        session: session.clone(),
        act: act.id.clone(),
    };
    let at = (&admin.project, admin.person.issuer.as_str());
    let started = begin(ports, console, at, &purpose, Ending::default()).await?;
    Ok(Asked {
        act,
        key,
        started: Some(started),
    })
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
        (Target::Version { version, hash }, _) => effects
            .approve(acting, (version, hash))
            .await
            .map(Made::approval),
        (Target::Review { required }, _) => effects
            .set_review(acting, *required)
            .await
            .map(|()| Made::default()),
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
            secret: Some(secret),
            ..Made::default()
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

/// Spends the code of the sign-in made for an act asked with a governance token, through the
/// token's client `client_id` and with the verifier of its challenge.
async fn spend_code(
    claim: &mut impl ActClaim,
    client_id: &str,
    proof: Option<Proof<'_>>,
) -> Result<(), PerformRefusal> {
    let proof = proof.ok_or(PerformRefusal::Code)?;
    let challenge = challenge_of(proof.verifier).ok_or(PerformRefusal::Code)?;
    let spend = Spend {
        code: proof.code,
        client_id,
        redirect_uri: None,
        challenge: &challenge,
    };
    if claim.spend_code(&spend).await? {
        Ok(())
    } else {
        Err(PerformRefusal::Code)
    }
}

/// Performs `act` of `admin` once, within 5 minutes of a sign-in made for it after it was asked
/// for, with its effect. A session performs its own acts; a governance token performs its person's
/// acts asked with a governance token, spending the code of the sign-in made for it, for the
/// token's client and with the verifier of its challenge. Anyone else's act is not found. An effect
/// that fails leaves the act unperformed, and its code unspent, so nothing of it is done twice.
pub async fn perform(
    (store, effects): (&impl IdentityStore, &impl Effects),
    admin: &Admin,
    act: &ActId,
    (sealed, proof): (Option<&Sealed>, Option<Proof<'_>>),
) -> Result<Performed, PerformRefusal> {
    let of = match &admin.through {
        Through::Session(session) => ActOf::Session(session),
        Through::Token { .. } => ActOf::Person(admin.person()),
    };
    let (state, mut claim) = store
        .act(&admin.project, of, act)
        .await?
        .ok_or(PerformRefusal::NotFound)?;
    if let Through::Token { client_id, .. } = &admin.through {
        spend_code(&mut claim, client_id, proof).await?;
    }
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
        needed: made.needed,
    })
}
