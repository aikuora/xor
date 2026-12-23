//! The provider's callback: the sign-in the browser's cookie holds, the code exchanged through
//! `egress`, the ID token verified, the team issuer's role claim kept in a team project, and then
//! the invitation redeemed, the session opened or the governance client's code issued, the person
//! refused and recorded, or the act reauthenticated.

use crate::database::StoreError;
use crate::ids::{ActId, InvitationId, PersonId, ProjectId, SessionId};

use super::super::domain::{ActRefusal, Cookie, Purpose};
use super::super::ports::{
    ActClaim, ActOf, Binding, GovernanceStore, IdentityStore, NewCode, Person, Providers, Refusals,
    RelyingParty, Session, SignIn, Tenants, Tokens, Verified,
};
use super::signed_in::{admit, vouched};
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
    /// The one-time code a governance client trades, or performs its act with.
    Code(String),
}

/// What a callback did: the governance client its sign-in ends at, when one started it, and where
/// it leads, or why it opened nothing.
#[derive(Debug)]
pub struct Completed {
    pub client: Option<Binding>,
    pub landing: Result<Landing, CallbackRefusal>,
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
    #[error("the act's session or token ended, or someone else signed in for it")]
    Session,
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// Completes the sign-in `cookie` holds, which only the browser that started it has.
pub async fn callback<S, P, R, T, F>(
    ports: &Ports<'_, S, P, R, T, F>,
    console: &Console,
    cookie: &Cookie,
    returned: &Returned<'_>,
) -> Completed
where
    S: IdentityStore + GovernanceStore,
    P: Providers,
    R: RelyingParty,
    T: Tenants,
    F: Refusals,
{
    let sign_in = match ports.store.use_sign_in(cookie, returned.state).await {
        Ok(Some(sign_in)) => sign_in,
        Ok(None) => return refused(CallbackRefusal::SignIn),
        Err(error) => return refused(error.into()),
    };
    let landing = complete(ports, console, (&cookie.project, &sign_in), returned.code).await;
    Completed {
        client: sign_in.client,
        landing,
    }
}

/// A callback that found no sign-in, so no client either.
fn refused(refusal: CallbackRefusal) -> Completed {
    Completed {
        client: None,
        landing: Err(refusal),
    }
}

/// The sign-in completed for its purpose, once the provider's code trades for an ID token; in a
/// team project, once the team issuer's role claim names the project, which is kept either way.
async fn complete<S, P, R, T, F>(
    ports: &Ports<'_, S, P, R, T, F>,
    console: &Console,
    (project, sign_in): (&ProjectId, &SignIn),
    code: Option<&str>,
) -> Result<Landing, CallbackRefusal>
where
    S: IdentityStore + GovernanceStore,
    P: Providers,
    R: RelyingParty,
    T: Tenants,
    F: Refusals,
{
    let code = code.ok_or(CallbackRefusal::Provider)?;
    let (tokens, verified, team) = vouched(ports, console, (project, sign_in), code).await?;
    let person = (sign_in.issuer.as_str(), verified.subject.as_str());
    let admitted = (project, person);
    match &sign_in.purpose {
        Purpose::Reauthenticate { session, act } => {
            reauthenticated(ports, project, (session, act), &sign_in.issuer, &verified).await
        }
        Purpose::Act(act) => act_code(ports, (project, sign_in), act, &verified).await,
        Purpose::Redeem(_) | Purpose::SignIn => {
            if !team {
                entered(ports, admitted, &sign_in.purpose).await?;
            }
            land(ports, console, (admitted, sign_in), (&tokens, &verified)).await
        }
    }
}

/// Names the person a project admin when `purpose` redeems an invitation no one has redeemed yet,
/// and admits them only as one otherwise.
async fn entered<S: IdentityStore, P, R, T: Tenants, F: Refusals>(
    ports: &Ports<'_, S, P, R, T, F>,
    (project, person): (&ProjectId, (&str, &str)),
    purpose: &Purpose,
) -> Result<(), CallbackRefusal> {
    if let Purpose::Redeem(invitation) = purpose
        && redeem(ports, project, invitation, person).await?
    {
        return Ok(());
    }
    admit(ports, (project, person)).await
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

/// The admitted person, as a person of the project: a session of theirs opened, keeping the
/// provider's tokens, or, for a governance client, the code it trades for a governance token,
/// which keeps none.
async fn land<S: IdentityStore + GovernanceStore, P, R: RelyingParty, T, F>(
    ports: &Ports<'_, S, P, R, T, F>,
    console: &Console,
    ((project, person), sign_in): ((&ProjectId, (&str, &str)), &SignIn),
    (tokens, verified): (&Tokens, &Verified),
) -> Result<Landing, CallbackRefusal> {
    let mut work = ports.store.begin(project).await?;
    let person = ports.store.person(&mut work, project, person).await?;
    work.commit().await?;
    if sign_in.client.is_some() {
        return coded(ports, (project, sign_in), &person.id, verified.auth_time).await;
    }
    let secret = ports
        .store
        .open_session(project, &person.id, tokens, console.lifetime.seconds())
        .await?;
    Ok(Landing::Session(Cookie {
        project: project.clone(),
        secret,
    }))
}

/// A one-time code for the client of `sign_in`, kept bound to it for `person`.
async fn coded<S: GovernanceStore, P, R: RelyingParty, T, F>(
    ports: &Ports<'_, S, P, R, T, F>,
    (project, sign_in): (&ProjectId, &SignIn),
    person: &PersonId,
    auth_time: Option<i64>,
) -> Result<Landing, CallbackRefusal> {
    let code = ports.relying.code();
    let kept = NewCode {
        sign_in: &sign_in.id,
        person,
        auth_time,
        code: &code,
    };
    ports.store.issue_code(project, kept).await?;
    Ok(Landing::Code(code))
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
        .act(project, ActOf::Session(&session.id), act)
        .await?
        .ok_or(CallbackRefusal::Session)?;
    state.accepts(auth_time)?;
    claim.reauthenticated(auth_time).await?;
    Ok(Landing::Act(act.clone()))
}

/// Keeps when the person who asked the act with a governance token authenticated for it, once it
/// is after the act was asked for, and issues the code its client performs it with.
async fn act_code<S: IdentityStore + GovernanceStore, P, R: RelyingParty, T: Tenants, F>(
    ports: &Ports<'_, S, P, R, T, F>,
    (project, sign_in): (&ProjectId, &SignIn),
    act: &ActId,
    verified: &Verified,
) -> Result<Landing, CallbackRefusal> {
    let person = act_asker(ports, (project, sign_in), act, &verified.subject).await?;
    let auth_time = verified
        .auth_time
        .ok_or(CallbackRefusal::Act(ActRefusal::NotReauthenticated))?;
    let (state, claim) = ports
        .store
        .act(project, ActOf::Person(&person.id), act)
        .await?
        .ok_or(CallbackRefusal::Session)?;
    state.accepts(auth_time)?;
    claim.reauthenticated(auth_time).await?;
    coded(ports, (project, sign_in), &person.id, Some(auth_time)).await
}

/// The person who asked `act` with a governance token, once `subject` is them, signed in at their
/// own issuer through the client whose token asked it, and they are still a project admin; only
/// that client, and that person, sign in for it.
async fn act_asker<S: GovernanceStore, P, R, T: Tenants, F>(
    ports: &Ports<'_, S, P, R, T, F>,
    (project, sign_in): (&ProjectId, &SignIn),
    act: &ActId,
    subject: &str,
) -> Result<Person, CallbackRefusal> {
    let asked = ports
        .store
        .asked_act(project, act)
        .await?
        .ok_or(CallbackRefusal::Session)?;
    let client = sign_in
        .client
        .as_ref()
        .map(|client| client.client_id.as_str());
    let person = asked.person;
    let own = person.issuer == sign_in.issuer && person.subject == subject;
    if !own || client != Some(asked.client_id.as_str()) {
        return Err(CallbackRefusal::Session);
    }
    if ports
        .tenants
        .is_admin(project, (&person.issuer, &person.subject))
        .await?
    {
        Ok(person)
    } else {
        Err(CallbackRefusal::NotAdmin)
    }
}
