//! What a callback learns of the person before it acts for its purpose: the provider's tokens for
//! the code, exchanged through `egress` with the project's client secret or, at the team issuer,
//! with a client assertion; what the ID token vouches for; whether they are a project admin; and,
//! in a team project, what the team issuer's role claim says of them.

use crate::ids::ProjectId;

use super::super::domain::{REFUSAL_PERIOD_SECONDS, claims_project, refusal_recorded};
use super::super::ports::{
    Exchange, Expected, IdentityStore, Providers, Refusals, RelyingParty, SignIn, Tenants, Tokens,
    Unverified, Verified,
};
use super::{CallbackRefusal, Console, Ports};

/// A failure of the provider, or of the way to it, whatever it was.
fn provider<E>(_: E) -> CallbackRefusal {
    CallbackRefusal::Provider
}

/// The provider's tokens for `code` and what its ID token vouches for, and whether the project is a
/// team project; in one, the person is kept a project admin or no longer one by what its role claim
/// says, and refused when it does not name the project.
pub async fn vouched<S: IdentityStore, P: Providers, R: RelyingParty, T: Tenants, F: Refusals>(
    ports: &Ports<'_, S, P, R, T, F>,
    console: &Console,
    (project, sign_in): (&ProjectId, &SignIn),
    code: &str,
) -> Result<(Tokens, Verified, bool), CallbackRefusal> {
    let team = ports.tenants.team(project).await?;
    let (tokens, verified) = exchanged(ports, console, (project, sign_in, team), code).await?;
    if team {
        let person = (sign_in.issuer.as_str(), verified.subject.as_str());
        let names = claims_project(verified.project_admin.as_ref(), project);
        claimed(ports, (project, person), names).await?;
    }
    Ok((tokens, verified, team))
}

/// The provider's tokens for `code`, which `egress` exchanges with the sign-in's verifier, and
/// what its ID token vouches for. At the team issuer of a `team` project, the exchange carries a
/// client assertion for the token endpoint the issuer's discovery document names.
async fn exchanged<S, P: Providers, R: RelyingParty, T: Tenants, F>(
    ports: &Ports<'_, S, P, R, T, F>,
    console: &Console,
    (project, sign_in, team): (&ProjectId, &SignIn, bool),
    code: &str,
) -> Result<(Tokens, Verified), CallbackRefusal> {
    let issuer = &sign_in.issuer;
    let client_id = ports
        .tenants
        .client(project, issuer)
        .await
        .map_err(provider)?;
    let known = ports
        .providers
        .discover(issuer, None)
        .await
        .map_err(provider)?;
    let assertion_audience = if team {
        Some(
            known
                .token_endpoint
                .as_deref()
                .ok_or(CallbackRefusal::Provider)?,
        )
    } else {
        None
    };
    let redirect_uri = console.address.callback();
    let exchange = Exchange {
        project,
        issuer,
        client_id: &client_id,
        code,
        verifier: &sign_in.verifier,
        redirect_uri: &redirect_uri,
        assertion_audience,
    };
    let tokens = ports
        .providers
        .exchange(&exchange)
        .await
        .map_err(provider)?;
    let expected = Expected {
        issuer,
        client_id: &client_id,
        nonce: &sign_in.nonce,
        key_set: &known.key_set,
    };
    let verified = verify(ports, &expected, &tokens.id_token).await?;
    Ok((tokens, verified))
}

/// The ID token, verified as `expected` says against the issuer's key set; a key id the set lacks
/// has `egress` asked once more with it, and is refused if it is still unknown.
async fn verify<S, P: Providers, R: RelyingParty, T, F>(
    ports: &Ports<'_, S, P, R, T, F>,
    expected: &Expected<'_>,
    id_token: &str,
) -> Result<Verified, CallbackRefusal> {
    match ports.relying.verify(id_token, expected) {
        Err(Unverified::UnknownKey(kid)) => {
            let again = ports
                .providers
                .discover(expected.issuer, Some(&kid))
                .await
                .map_err(provider)?;
            let expected = Expected {
                key_set: &again.key_set,
                ..*expected
            };
            ports.relying.verify(id_token, &expected).map_err(provider)
        }
        verified => verified.map_err(provider),
    }
}

/// Someone who already is a project admin; anyone else is refused, as `refuse` says.
pub async fn admit<S, P, R, T: Tenants, F: Refusals>(
    ports: &Ports<'_, S, P, R, T, F>,
    (project, person): (&ProjectId, (&str, &str)),
) -> Result<(), CallbackRefusal> {
    if ports.tenants.is_admin(project, person).await? {
        return Ok(());
    }
    Err(refuse(ports, (project, person)).await)
}

/// Keeps what the team issuer's role claim says of the person: when it `names` the team project,
/// a project admin there, as a person of the project, with the claim's time; otherwise no longer
/// one, and refused as `refuse` says.
async fn claimed<S: IdentityStore, P, R, T: Tenants, F: Refusals>(
    ports: &Ports<'_, S, P, R, T, F>,
    (project, person): (&ProjectId, (&str, &str)),
    names: bool,
) -> Result<(), CallbackRefusal> {
    let mut work = ports.store.begin(project).await?;
    if names {
        ports.store.person(&mut work, project, person).await?;
    }
    ports.tenants.keep_claim(&mut work, person, names).await?;
    work.commit().await?;
    if names {
        Ok(())
    } else {
        Err(refuse(ports, (project, person)).await)
    }
}

/// Why someone who is not a project admin is refused: recorded by issuer and subject until the
/// period's refusals are spent, without becoming a person, and limited past them.
async fn refuse<S, P, R, T, F: Refusals>(
    ports: &Ports<'_, S, P, R, T, F>,
    (project, person): (&ProjectId, (&str, &str)),
) -> CallbackRefusal {
    let recorded = ports
        .refusals
        .recorded(project, person, REFUSAL_PERIOD_SECONDS)
        .await;
    match recorded {
        Err(error) => error.into(),
        Ok(recorded) if !refusal_recorded(recorded) => CallbackRefusal::Limited,
        Ok(_) => match ports.refusals.record(project, person).await {
            Ok(()) => CallbackRefusal::NotAdmin,
            Err(error) => error.into(),
        },
    }
}
