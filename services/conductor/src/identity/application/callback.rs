//! The provider's callback: the sign-in the browser's cookie holds, the code exchanged through
//! `egress`, the ID token verified, the team issuer's role claim kept in a team project, and then
//! the invitation redeemed and the governance client's code issued, the person refused and
//! recorded, or the act reauthenticated, with the code its client performs it with.

use crate::database::StoreError;
use crate::ids::{ActId, InvitationId, PersonId, ProjectId};

use super::super::domain::{ActRefusal, Address, Cookie, Purpose};
use super::super::ports::{
    ActClaim, Binding, GovernanceStore, IdentityStore, NewCode, Person, Providers, Refusals,
    RelyingParty, SignIn, Tenants, Verified,
};
use super::Ports;
use super::signed_in::{admit, vouched};

/// What the provider sent the browser back with.
pub struct Returned<'a> {
    pub state: &'a str,
    /// `None` when the provider sent an error instead, such as a person who cancelled.
    pub code: Option<&'a str>,
}

/// What a callback of a sign-in it found did: the governance client the sign-in ends at, and the
/// one-time code the client trades or performs its act with, or why it issued none.
#[derive(Debug)]
pub struct Completed {
    pub client: Binding,
    pub code: Result<String, CallbackRefusal>,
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
    #[error("only a project admin of the project signs in to govern it")]
    NotAdmin,
    #[error("too many refused sign-ins of this person; try again later")]
    Limited,
    #[error("the sign-in made for the act does not count: {0}")]
    Act(#[from] ActRefusal),
    #[error("no act of this person and client waits for this sign-in")]
    Asker,
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// Completes the sign-in `cookie` holds, which only the browser that started it has.
///
/// # Errors
///
/// `CallbackRefusal::SignIn` when no sign-in of that browser waits for that state, so no client
/// either.
pub async fn callback<S, P, R, T, F>(
    ports: &Ports<'_, S, P, R, T, F>,
    address: &Address,
    cookie: &Cookie,
    returned: &Returned<'_>,
) -> Result<Completed, CallbackRefusal>
where
    S: IdentityStore + GovernanceStore,
    P: Providers,
    R: RelyingParty,
    T: Tenants,
    F: Refusals,
{
    let sign_in = ports
        .store
        .use_sign_in(cookie, returned.state)
        .await?
        .ok_or(CallbackRefusal::SignIn)?;
    let code = complete(ports, address, (&cookie.project, &sign_in), returned.code).await;
    Ok(Completed {
        client: sign_in.client,
        code,
    })
}

/// The sign-in completed for its purpose, once the provider's code trades for an ID token; in a
/// team project, once the team issuer's role claim names the project, which is kept either way.
async fn complete<S, P, R, T, F>(
    ports: &Ports<'_, S, P, R, T, F>,
    address: &Address,
    (project, sign_in): (&ProjectId, &SignIn),
    code: Option<&str>,
) -> Result<String, CallbackRefusal>
where
    S: IdentityStore + GovernanceStore,
    P: Providers,
    R: RelyingParty,
    T: Tenants,
    F: Refusals,
{
    let code = code.ok_or(CallbackRefusal::Provider)?;
    let (verified, team) = vouched(ports, address, (project, sign_in), code).await?;
    let person = (sign_in.issuer.as_str(), verified.subject.as_str());
    let admitted = (project, person);
    match &sign_in.purpose {
        Purpose::Act(act) => act_code(ports, (project, sign_in), act, &verified).await,
        Purpose::Redeem(_) | Purpose::SignIn => {
            if !team {
                entered(ports, admitted, &sign_in.purpose).await?;
            }
            land(ports, (admitted, sign_in), &verified).await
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

/// The admitted person, as a person of the project, and the code the governance client trades for
/// a governance token, which keeps no provider token.
async fn land<S: IdentityStore + GovernanceStore, P, R: RelyingParty, T, F>(
    ports: &Ports<'_, S, P, R, T, F>,
    ((project, person), sign_in): ((&ProjectId, (&str, &str)), &SignIn),
    verified: &Verified,
) -> Result<String, CallbackRefusal> {
    let mut work = ports.store.begin(project).await?;
    let person = ports.store.person(&mut work, project, person).await?;
    work.commit().await?;
    coded(ports, (project, sign_in), &person.id, verified.auth_time).await
}

/// A one-time code for the client of `sign_in`, kept bound to it for `person`.
async fn coded<S: GovernanceStore, P, R: RelyingParty, T, F>(
    ports: &Ports<'_, S, P, R, T, F>,
    (project, sign_in): (&ProjectId, &SignIn),
    person: &PersonId,
    auth_time: Option<i64>,
) -> Result<String, CallbackRefusal> {
    let code = ports.relying.code();
    let kept = NewCode {
        sign_in: &sign_in.id,
        person,
        auth_time,
        code: &code,
    };
    ports.store.issue_code(project, kept).await?;
    Ok(code)
}

/// Keeps when the person who asked the act with a governance token authenticated for it, once it
/// is after the act was asked for, and issues the code its client performs it with.
async fn act_code<S: IdentityStore + GovernanceStore, P, R: RelyingParty, T: Tenants, F>(
    ports: &Ports<'_, S, P, R, T, F>,
    (project, sign_in): (&ProjectId, &SignIn),
    act: &ActId,
    verified: &Verified,
) -> Result<String, CallbackRefusal> {
    let person = act_asker(ports, (project, sign_in), act, &verified.subject).await?;
    let auth_time = verified
        .auth_time
        .ok_or(CallbackRefusal::Act(ActRefusal::NotReauthenticated))?;
    let (state, claim) = ports
        .store
        .act(project, &person.id, act)
        .await?
        .ok_or(CallbackRefusal::Asker)?;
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
        .ok_or(CallbackRefusal::Asker)?;
    let person = asked.person;
    let own = person.issuer == sign_in.issuer && person.subject == subject;
    if !own || sign_in.client.client_id != asked.client_id {
        return Err(CallbackRefusal::Asker);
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
