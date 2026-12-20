//! The provider's callback: the sign-in the browser's cookie holds, the code exchanged through
//! `egress`, the ID token verified, and then the invitation redeemed, the session opened, the
//! person refused and recorded, or the act reauthenticated.

use crate::database::StoreError;
use crate::ids::{ActId, InvitationId, ProjectId, SessionId};

use super::super::domain::{ActRefusal, Cookie, Purpose, REFUSAL_PERIOD_SECONDS, refusal_recorded};
use super::super::ports::{
    ActClaim, Exchange, Expected, IdentityStore, Providers, Refusals, RelyingParty, Session,
    SignIn, Tenants, Tokens, Unverified, Verified,
};
use super::{Console, Ports};

/// What the provider sent the browser back with.
pub struct Returned<'a> {
    pub state: &'a str,
    /// `None` when the provider sent an error instead, such as a person who cancelled.
    pub code: Option<&'a str>,
}

/// Where a callback that succeeded leads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Landing {
    /// A session opened, held by this cookie.
    Session(Cookie),
    /// The act was reauthenticated, and may be performed now.
    Act(ActId),
}

/// Why a callback opened nothing.
#[derive(Debug, thiserror::Error)]
pub enum CallbackRefusal {
    #[error(
        "no sign-in of this browser waits for that state: it expired, was used, or another site started it"
    )]
    SignIn,
    #[error("the provider did not sign the person in, or its ID token was refused")]
    Provider,
    #[error("only a project admin of the project signs in to its console")]
    NotAdmin,
    #[error("too many refused sign-ins of this person; try again later")]
    Limited,
    #[error("the sign-in made for the act does not count: {0}")]
    Act(#[from] ActRefusal),
    #[error("the act's session ended, or someone else signed in for it")]
    Session,
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// Completes the sign-in `cookie` holds, which only the browser that started it has.
pub async fn callback<S: IdentityStore, P: Providers, R: RelyingParty, T: Tenants, F: Refusals>(
    ports: &Ports<'_, S, P, R, T, F>,
    console: &Console,
    cookie: &Cookie,
    returned: &Returned<'_>,
) -> Result<Landing, CallbackRefusal> {
    let sign_in = ports
        .store
        .use_sign_in(cookie, returned.state)
        .await?
        .ok_or(CallbackRefusal::SignIn)?;
    let code = returned.code.ok_or(CallbackRefusal::Provider)?;
    let project = &cookie.project;
    let (tokens, verified) = exchanged(ports, console, project, &sign_in, code).await?;
    let person = (sign_in.issuer.as_str(), verified.subject.as_str());
    match &sign_in.purpose {
        Purpose::Reauthenticate { session, act } => {
            reauthenticated(ports, project, (session, act), &sign_in.issuer, &verified).await
        }
        Purpose::Redeem(invitation) => {
            if redeem(ports, project, invitation, person).await? {
                open(ports, console, project, person, &tokens).await
            } else {
                admit(ports, console, project, person, &tokens).await
            }
        }
        Purpose::SignIn => admit(ports, console, project, person, &tokens).await,
    }
}

/// The provider's tokens for `code`, which `egress` exchanges with the sign-in's verifier, and
/// what its ID token vouches for.
async fn exchanged<S, P: Providers, R: RelyingParty, T: Tenants, F>(
    ports: &Ports<'_, S, P, R, T, F>,
    console: &Console,
    project: &ProjectId,
    sign_in: &SignIn,
    code: &str,
) -> Result<(Tokens, Verified), CallbackRefusal> {
    let client_id = ports
        .tenants
        .client(project, &sign_in.issuer)
        .await
        .map_err(|_| CallbackRefusal::Provider)?;
    let redirect_uri = console.address.callback();
    let exchange = Exchange {
        project,
        issuer: &sign_in.issuer,
        client_id: &client_id,
        code,
        verifier: &sign_in.verifier,
        redirect_uri: &redirect_uri,
    };
    let tokens = ports
        .providers
        .exchange(&exchange)
        .await
        .map_err(|_| CallbackRefusal::Provider)?;
    let verified = verify(ports, sign_in, &client_id, &tokens.id_token).await?;
    Ok((tokens, verified))
}

/// The ID token, verified against the issuer's key set; a key id the set lacks has `egress` asked
/// once more with it, and is refused if it is still unknown.
async fn verify<S, P: Providers, R: RelyingParty, T, F>(
    ports: &Ports<'_, S, P, R, T, F>,
    sign_in: &SignIn,
    client_id: &str,
    id_token: &str,
) -> Result<Verified, CallbackRefusal> {
    let unavailable = |_| CallbackRefusal::Provider;
    let issuer = &sign_in.issuer;
    let known = ports
        .providers
        .discover(issuer, None)
        .await
        .map_err(unavailable)?;
    let expected = |key_set| Expected {
        issuer,
        client_id,
        nonce: &sign_in.nonce,
        key_set,
    };
    match ports.relying.verify(id_token, &expected(&known.key_set)) {
        Err(Unverified::UnknownKey(kid)) => {
            let again = ports
                .providers
                .discover(issuer, Some(&kid))
                .await
                .map_err(unavailable)?;
            ports
                .relying
                .verify(id_token, &expected(&again.key_set))
                .map_err(|_| CallbackRefusal::Provider)
        }
        verified => verified.map_err(|_| CallbackRefusal::Provider),
    }
}

/// A session for someone who already is a project admin; anyone else is refused, and recorded by
/// issuer and subject until the period's refusals are spent, without becoming a person.
async fn admit<S: IdentityStore, P, R, T: Tenants, F: Refusals>(
    ports: &Ports<'_, S, P, R, T, F>,
    console: &Console,
    project: &ProjectId,
    person: (&str, &str),
    tokens: &Tokens,
) -> Result<Landing, CallbackRefusal> {
    if ports.tenants.is_admin(project, person).await? {
        return open(ports, console, project, person, tokens).await;
    }
    let recorded = ports
        .refusals
        .recorded(project, person, REFUSAL_PERIOD_SECONDS)
        .await?;
    if !refusal_recorded(recorded) {
        return Err(CallbackRefusal::Limited);
    }
    ports.refusals.record(project, person).await?;
    Err(CallbackRefusal::NotAdmin)
}

/// Names the person a project admin with `invitation`, as a person of the project, and records the
/// redemption with them, all together; `false` when someone already redeemed it, and then nothing
/// is kept.
async fn redeem<S: IdentityStore, P, R, T: Tenants, F: Refusals>(
    ports: &Ports<'_, S, P, R, T, F>,
    project: &ProjectId,
    invitation: &InvitationId,
    person: (&str, &str),
) -> Result<bool, CallbackRefusal> {
    let mut work = ports.store.begin(project).await?;
    if !ports
        .tenants
        .redeem(&mut work, (project, invitation), person)
        .await?
    {
        return Ok(false);
    }
    let named = ports.store.person(&mut work, project, person).await?;
    ports
        .refusals
        .redeemed(&mut work, project, &named.id)
        .await?;
    work.commit().await?;
    Ok(true)
}

/// Opens a session of the person, keeping the provider's tokens.
async fn open<S: IdentityStore, P, R, T, F>(
    ports: &Ports<'_, S, P, R, T, F>,
    console: &Console,
    project: &ProjectId,
    person: (&str, &str),
    tokens: &Tokens,
) -> Result<Landing, CallbackRefusal> {
    let mut work = ports.store.begin(project).await?;
    let person = ports.store.person(&mut work, project, person).await?;
    work.commit().await?;
    let secret = ports
        .store
        .open_session(project, &person.id, tokens, console.lifetime.seconds())
        .await?;
    Ok(Landing::Session(Cookie {
        project: project.clone(),
        secret,
    }))
}

/// The act's session, once the person who signed in for it is its own, still a project admin.
async fn own_session<S: IdentityStore, P, R, T: Tenants, F>(
    ports: &Ports<'_, S, P, R, T, F>,
    project: &ProjectId,
    session: &SessionId,
    (issuer, subject): (&str, &str),
) -> Result<Session, CallbackRefusal> {
    let session = ports
        .store
        .session_by_id(project, session)
        .await?
        .ok_or(CallbackRefusal::Session)?;
    let person = &session.person;
    if person.issuer != issuer || person.subject != subject {
        return Err(CallbackRefusal::Session);
    }
    if !ports.tenants.is_admin(project, (issuer, subject)).await? {
        return Err(CallbackRefusal::NotAdmin);
    }
    Ok(session)
}

/// Keeps when the session's own person authenticated for the act, once it is after the act was
/// asked for; the issuer is the one the session's person signed in through.
async fn reauthenticated<S: IdentityStore, P, R, T: Tenants, F>(
    ports: &Ports<'_, S, P, R, T, F>,
    project: &ProjectId,
    (session, act): (&SessionId, &ActId),
    issuer: &str,
    verified: &Verified,
) -> Result<Landing, CallbackRefusal> {
    let session = own_session(ports, project, session, (issuer, &verified.subject)).await?;
    let auth_time = verified
        .auth_time
        .ok_or(CallbackRefusal::Act(ActRefusal::NotReauthenticated))?;
    let (state, claim) = ports
        .store
        .act(project, &session.id, act)
        .await?
        .ok_or(CallbackRefusal::Session)?;
    state.accepts(auth_time)?;
    claim.reauthenticated(auth_time).await?;
    Ok(Landing::Act(act.clone()))
}
