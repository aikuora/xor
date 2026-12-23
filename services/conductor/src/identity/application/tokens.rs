//! The token exchange, the revocation of a person's tokens, and the check of a platform token on
//! every end user's route. Every time is the database's, read in the transaction that sets the
//! project, and each person and app is held by that transaction, so a sign-out or removing the app
//! is wholly before or after.

use std::future::Future;

use crate::database::{StoreError, Work};
use crate::ids::{PersonId, ProjectId};

use super::super::domain::{
    AppCredentials, OAuthError, PlatformClaims, ProviderClaims, Standing, TokenLifetime,
    after_sign_out, audience, expiry, first_second, revoked_token, subject_token,
};
use super::super::ports::{
    AppFound, Apps, EgressError, EndUserStore, IdTokens, Providers, Signer, Stamp,
};

/// What the exchange, a revocation and a token's check go through.
pub struct TokenPorts<'a, S, P, J, K, A> {
    pub store: &'a S,
    pub providers: &'a P,
    pub id_tokens: &'a J,
    pub signer: &'a K,
    pub apps: &'a A,
}

/// How platform tokens are issued: by the platform at `origin`, each lasting `lifetime`.
#[derive(Debug, Clone, Copy)]
pub struct Issuing<'a> {
    pub origin: &'a str,
    pub lifetime: TokenLifetime,
}

/// What an exchange or a revocation asks: the app's HTTP Basic, and its form.
pub type Asked<'a> = (Option<AppCredentials>, &'a [(String, String)]);

/// Why an exchange or a revocation did not succeed.
#[derive(Debug, thiserror::Error)]
pub enum ExchangeError {
    #[error("refused: {}", .0.as_str())]
    Refused(OAuthError),
    #[error("the provider's keys cannot be reached now")]
    Unavailable,
    #[error("the platform token could not be signed")]
    Unsigned,
    #[error(transparent)]
    Store(#[from] StoreError),
}

impl From<OAuthError> for ExchangeError {
    fn from(error: OAuthError) -> Self {
        Self::Refused(error)
    }
}

/// A platform token issued, and the seconds it lasts.
// It never derives `Debug`, so the token cannot be printed.
pub struct Issued {
    pub token: String,
    pub expires_in: i64,
}

/// The app `app` names, held until `work` ends, once its secret is the one it was given.
async fn authenticated(
    apps: &impl Apps,
    work: &mut Work,
    project: &ProjectId,
    app: Option<&AppCredentials>,
) -> Result<(AppFound, String), ExchangeError> {
    let app = app.ok_or(OAuthError::InvalidClient)?;
    let found = apps
        .authenticated(work, project, (&app.client_id, &app.secret))
        .await?
        .ok_or(OAuthError::InvalidClient)?;
    Ok((found, app.client_id.clone()))
}

/// The provider's ID token `subject`, checked as made by `app`'s issuer for it, with the key its
/// key id names in the key set `egress` answers now, fetched again when it lacks that key id; a
/// provider `egress` believes only for its key set answers it too.
async fn verified<S, P: Providers, J: IdTokens, K, A>(
    ports: &TokenPorts<'_, S, P, J, K, A>,
    subject: &str,
    (app, client_id): (&AppFound, &str),
) -> Result<ProviderClaims, ExchangeError> {
    let grant = || ExchangeError::Refused(OAuthError::InvalidGrant);
    let kid = ports.id_tokens.key_id(subject).ok_or_else(grant)?;
    let key_set = match ports.providers.discover(&app.issuer, Some(&kid)).await {
        Ok(discovered) => discovered.key_set,
        Err(EgressError::Unavailable) => return Err(ExchangeError::Unavailable),
        Err(EgressError::NotConfigured | EgressError::Refused) => return Err(grant()),
    };
    ports
        .id_tokens
        .verify(subject, &key_set, (&app.issuer, client_id))
        .ok_or_else(grant)
}

/// The person of `claims` in `project`, found or added, and when a platform token of theirs is
/// issued and expires, once the provider's token trades now through the app `client_id` added at
/// `added`: issued no earlier than the first second it counts in, and lasting `lifetime` at most.
async fn timed_for(
    store: &impl EndUserStore,
    work: &mut Work,
    (project, lifetime): (&ProjectId, TokenLifetime),
    (claims, client_id, added): (&ProviderClaims, &str, i64),
) -> Result<(PersonId, Stamp, i64), ExchangeError> {
    let grant = || ExchangeError::Refused(OAuthError::InvalidGrant);
    let now = store.now(work).await?;
    if !claims.tradable(client_id, now) {
        return Err(grant());
    }
    let person = (claims.issuer.as_str(), claims.subject.as_str());
    let person = store.end_user(work, project, person).await?;
    if !after_sign_out(claims.issued, person.signed_out) {
        return Err(grant());
    }
    let first = first_second(person.signed_out, added);
    let stamp = store.stamp(work, first).await?;
    let expires = expiry(stamp.issued, lifetime, claims.expires)
        .filter(|_| stamp.issued >= first)
        .ok_or_else(grant)?;
    Ok((person.id, stamp, expires))
}

/// Trades the provider's ID token an app's form names, with the app's HTTP Basic, for a platform
/// token of its person in `project`, who is added the first time. It lasts `issuing`'s lifetime,
/// never past the provider's token, and counts from the first second after the person's last
/// sign-out and the app's adding.
pub async fn exchange<S: EndUserStore, P: Providers, J: IdTokens, K: Signer, A: Apps>(
    ports: &TokenPorts<'_, S, P, J, K, A>,
    issuing: Issuing<'_>,
    project: &ProjectId,
    (app, form): Asked<'_>,
) -> Result<Issued, ExchangeError> {
    let mut work = ports.store.begin(project).await?;
    let (found, client_id) = authenticated(ports.apps, &mut work, project, app.as_ref()).await?;
    let subject = subject_token(form)?;
    let claims = verified(ports, subject, (&found, &client_id)).await?;
    let timed = (project, issuing.lifetime);
    let (person, stamp, expires) = timed_for(
        ports.store,
        &mut work,
        timed,
        (&claims, &client_id, found.added),
    )
    .await?;
    let token = ports
        .signer
        .sign(&PlatformClaims {
            issuer: issuing.origin.to_owned(),
            audience: audience(issuing.origin, project.as_str()),
            subject: person.to_string(),
            client_id,
            id: stamp.id,
            issued: stamp.issued,
            expires,
            auth_time: None,
        })
        .map_err(|_| ExchangeError::Unsigned)?;
    work.commit().await?;
    Ok(Issued {
        token,
        expires_in: expires - stamp.issued,
    })
}

/// Signs out the person of the platform token an app's form names, with the app's HTTP Basic:
/// when its signature, issuer and project check, expired or not, and it was traded through that
/// app, every token of its person issued until now stops. Whatever the token was, it succeeds.
pub async fn revoke<S: EndUserStore, P, J, K: Signer, A: Apps>(
    ports: &TokenPorts<'_, S, P, J, K, A>,
    issuing: Issuing<'_>,
    project: &ProjectId,
    (app, form): Asked<'_>,
) -> Result<(), ExchangeError> {
    let mut work = ports.store.begin(project).await?;
    let (found, client_id) = authenticated(ports.apps, &mut work, project, app.as_ref()).await?;
    let token = revoked_token(form)?;
    let expected = (issuing.origin, audience(issuing.origin, project.as_str()));
    let traded = ports
        .signer
        .check(token, (expected.0, &expected.1))
        .filter(|claims| claims.client_id == client_id);
    if let Some(person) = traded.and_then(|claims| PersonId::parse(&claims.subject).ok()) {
        ports
            .store
            .sign_out(&mut work, (&person, &found.issuer))
            .await?;
    }
    work.commit().await?;
    Ok(())
}

/// The person a platform token acts for in a project, once its signature and claims checked;
/// whether it still counts is for each work of the route to check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EndUser {
    pub project: ProjectId,
    pub person: PersonId,
    claims: PlatformClaims,
}

/// Why a route's work did not go on as the end user it acts for.
#[derive(Debug, thiserror::Error)]
pub enum ActingError {
    #[error("the platform token no longer counts")]
    Stopped,
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// The end user an end user's route acts for. Each work the route opens checks first that their
/// platform token still counts, holding their person and its app until it ends, so a sign-out or
/// the app's removal is wholly before or after that work.
pub trait Caller: Sync {
    fn project(&self) -> &ProjectId;

    fn person(&self) -> &PersonId;

    /// That the token still counts, as part of `work`; `ActingError::Stopped` once it does not.
    fn check(&self, work: &mut Work) -> impl Future<Output = Result<(), ActingError>> + Send;
}

/// Whether `user`'s token still counts, as part of `work`, by the database's clock: the seconds it
/// still counts for, or `None` once it expired, its person signed out or its app was removed, also
/// once that app was added again. The app is held before the person, in the order an exchange and
/// a revocation hold them, so a removal waiting on the app never closes a cycle of waits.
pub async fn still_counts(
    (store, apps): (&impl EndUserStore, &impl Apps),
    work: &mut Work,
    (project, person, claims): (&ProjectId, &PersonId, &PlatformClaims),
) -> Result<Option<u64>, StoreError> {
    apps.hold(work, project, &claims.client_id).await?;
    let Some(tokens) = store.tokens_of(work, person).await? else {
        return Ok(None);
    };
    let app = (tokens.issuer.as_str(), claims.client_id.as_str());
    let Some(added) = apps.added(work, project, app).await? else {
        return Ok(None);
    };
    Ok(claims.counts(Standing {
        now: tokens.now,
        signed_out: tokens.signed_out,
        added,
    }))
}

impl EndUser {
    /// Whether this token still counts, as part of `work`: the seconds it still counts for.
    pub async fn counts(
        &self,
        ports: (&impl EndUserStore, &impl Apps),
        work: &mut Work,
    ) -> Result<Option<u64>, StoreError> {
        still_counts(ports, work, (&self.project, &self.person, &self.claims)).await
    }
}

/// The end user whose platform token `bearer` is, for `project`: signed by a key kept, of this
/// platform for this project, and lasting no longer than the platform issues; `None` for no such
/// token, which never says why.
pub fn end_user(
    signer: &impl Signer,
    issuing: Issuing<'_>,
    project: &ProjectId,
    bearer: Option<&str>,
) -> Option<EndUser> {
    let expected = audience(issuing.origin, project.as_str());
    let claims = bearer
        .and_then(|token| signer.check(token, (issuing.origin, &expected)))
        .filter(|claims| claims.lasts_at_most(issuing.lifetime))?;
    let person = PersonId::parse(&claims.subject).ok()?;
    Some(EndUser {
        project: project.clone(),
        person,
        claims,
    })
}
