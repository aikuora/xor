//! A governance client's sign-in and its governance tokens: the sign-in it sends a person to make,
//! ending at its own redirect address; the one-time code it trades, with its PKCE verifier, for a
//! short-lived governance token; the project admin a governance token names, checked again on
//! every request; and its sign-out. Every time is the database's.

use crate::database::StoreError;
use crate::ids::{ActId, GovernanceTokenId, PersonId, ProjectId};

use super::super::domain::{
    Clients, PlatformClaims, Purpose, TokenLifetime, code_grant, governance_audience,
};
use super::super::ports::{
    Binding, GovernanceStore, IdentityStore, NewToken, Providers, Refusals, RelyingParty, Signer,
    Spend, Tenants,
};
use super::{Admin, Console, Ending, Ports, SessionRefusal, StartRefusal, Started, Through, begin};

/// The governance clients the installer registered, and how long each governance token lasts.
#[derive(Debug, Clone, Default)]
pub struct Governing {
    pub clients: Clients,
    pub lifetime: TokenLifetime,
}

/// A governance client's sign-in to start, once its client and redirect address are registered:
/// what it is bound to, the issuer it names, whom the provider should sign in, and the invitation
/// it redeems or the act it is for.
#[derive(Debug, Clone)]
pub struct Authorize<'a> {
    pub binding: Binding,
    pub issuer: Option<&'a str>,
    pub login_hint: Option<&'a str>,
    pub invitation: Option<&'a str>,
    pub act: Option<ActId>,
}

/// Why a code does not trade for a governance token.
#[derive(Debug, thiserror::Error)]
pub enum TokenRefusal {
    /// Never says why, as RFC 6749's `invalid_grant` does not.
    #[error("invalid_grant")]
    Invalid,
    #[error("the governance token could not be signed")]
    Unsigned,
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// A governance token issued, answered once and kept nowhere, and the seconds it lasts.
// It never derives `Debug`, so the token cannot be printed.
pub struct Issued {
    pub token: String,
    pub expires_in: i64,
}

/// Starts the sign-in a governance client asks for. For an act, it is made at the issuer of the
/// act's person, whatever issuer the client names, and asks them to authenticate again now; only
/// the client whose governance token asked the act asks it. Otherwise it is made at the issuer
/// named, or at the project's only one, redeeming the invitation when one is named.
pub async fn authorize<S, P, R, T, F>(
    ports: &Ports<'_, S, P, R, T, F>,
    console: &Console,
    project: &ProjectId,
    asked: &Authorize<'_>,
) -> Result<Started, StartRefusal>
where
    S: IdentityStore + GovernanceStore,
    P: Providers,
    R: RelyingParty,
    T: Tenants,
    F: Refusals,
{
    let (issuer, purpose) = if let Some(act) = &asked.act {
        let found = ports
            .store
            .asked_act(project, act)
            .await?
            .filter(|found| found.client_id == asked.binding.client_id)
            .ok_or(StartRefusal::Act)?;
        (found.person.issuer, Purpose::Act(act.clone()))
    } else {
        let issuer = match asked.issuer {
            Some(issuer) => issuer.to_owned(),
            None => only_issuer(ports.tenants, project).await?,
        };
        (
            issuer,
            purpose(ports.tenants, project, asked.invitation).await?,
        )
    };
    let ending = Ending {
        client: Some(&asked.binding),
        login_hint: asked.login_hint,
    };
    begin(ports, console, (project, &issuer), &purpose, ending).await
}

/// The project's issuer, when it trusts exactly one.
async fn only_issuer(tenants: &impl Tenants, project: &ProjectId) -> Result<String, StartRefusal> {
    let mut issuers = tenants.issuers(project).await?;
    match issuers.len() {
        1 => Ok(issuers.remove(0)),
        _ => Err(StartRefusal::NoIssuer),
    }
}

/// Redeeming the invitation whose token is `invitation`, or else signing a project admin in.
async fn purpose(
    tenants: &impl Tenants,
    project: &ProjectId,
    invitation: Option<&str>,
) -> Result<Purpose, StartRefusal> {
    let Some(token) = invitation else {
        return Ok(Purpose::SignIn);
    };
    let invitation = tenants
        .open_invitation(project, token)
        .await?
        .ok_or(StartRefusal::Invitation)?;
    Ok(Purpose::Redeem(invitation))
}

/// Trades a sign-in's one-time code, which the form names with the redirect address and client it
/// was sent to and the verifier of its challenge, for a governance token of its person, once and
/// within 60 seconds; the client must still be registered and the person still a project admin.
/// The token's row keeps whom it names, and when it was issued and expires by the database's clock.
pub async fn trade<S: GovernanceStore, K: Signer, T: Tenants>(
    (store, signer, tenants): (&S, &K, &T),
    (origin, governing): (&str, &Governing),
    project: &ProjectId,
    form: &[(String, String)],
) -> Result<Issued, TokenRefusal> {
    let grant = code_grant(form).ok_or(TokenRefusal::Invalid)?;
    governing
        .clients
        .client(grant.client_id)
        .ok_or(TokenRefusal::Invalid)?;
    let presented = Spend {
        code: grant.code,
        client_id: grant.client_id,
        redirect_uri: Some(grant.redirect_uri),
        challenge: &grant.challenge,
    };
    let spent = store
        .spend_code(project, &presented)
        .await?
        .ok_or(TokenRefusal::Invalid)?;
    let person = &spent.person;
    if !tenants
        .is_admin(project, (&person.issuer, &person.subject))
        .await?
    {
        return Err(TokenRefusal::Invalid);
    }
    let row = NewToken {
        person: &person.id,
        client_id: grant.client_id,
        auth_time: spent.auth_time,
        seconds: governing.lifetime.seconds(),
    };
    let kept = store.issue_token(project, &row).await?;
    let token = signer
        .sign(&PlatformClaims {
            issuer: origin.to_owned(),
            audience: governance_audience(origin, project.as_str()),
            subject: person.id.to_string(),
            client_id: grant.client_id.to_owned(),
            id: kept.id.to_string(),
            issued: kept.issued,
            expires: kept.expires,
            auth_time: Some(spent.auth_time),
        })
        .map_err(|_| TokenRefusal::Unsigned)?;
    Ok(Issued {
        token,
        expires_in: kept.expires - kept.issued,
    })
}

/// The project admin the governance token `bearer` names in `project`: signed by a key kept, of
/// this platform for this project's governance API, issued to a client still registered, its row
/// neither expired by the database's clock nor ended, and its person still a project admin. Any
/// other token finds no one, and never says why.
pub async fn governor<S: GovernanceStore, K: Signer, T: Tenants>(
    (store, signer, tenants): (&S, &K, &T),
    (origin, governing): (&str, &Governing),
    project: &ProjectId,
    bearer: &str,
) -> Result<Admin, SessionRefusal> {
    let audience = governance_audience(origin, project.as_str());
    let claims = signer
        .check(bearer, (origin, &audience))
        .ok_or(SessionRefusal::Missing)?;
    governing
        .clients
        .client(&claims.client_id)
        .ok_or(SessionRefusal::Missing)?;
    let (Ok(id), Ok(person)) = (
        GovernanceTokenId::parse(&claims.id),
        PersonId::parse(&claims.subject),
    ) else {
        return Err(SessionRefusal::Missing);
    };
    let counting = store
        .counting(project, (&id, &person, &claims.client_id))
        .await?
        .ok_or(SessionRefusal::Missing)?;
    let named = (
        counting.person.issuer.as_str(),
        counting.person.subject.as_str(),
    );
    if !tenants.is_admin(project, named).await? {
        return Err(SessionRefusal::NotAdmin);
    }
    Ok(Admin {
        project: project.clone(),
        person: counting.person,
        through: Through::Token {
            id,
            client_id: claims.client_id,
        },
        expires_at: counting.expires_at,
    })
}

/// Ends the governance token `admin` came with or, with `all`, every governance token of their
/// person in the project, through any client; platform tokens and sessions stay.
pub async fn sign_out_governance(
    store: &impl GovernanceStore,
    admin: &Admin,
    all: bool,
) -> Result<(), StoreError> {
    let Through::Token { id, .. } = &admin.through else {
        return Ok(());
    };
    let only = (!all).then_some(id);
    store.end_tokens(&admin.project, admin.person(), only).await
}
