//! How identity's rows in PostgreSQL read into its domain: a sign-in and its purpose, a session,
//! an act.

use protocol::ProviderKind;
use sqlx::Row;
use sqlx::postgres::PgRow;

use crate::database::{StoreError, unknown};
use crate::ids::{ActId, InvitationId, PersonId, SessionId, VersionId};

use super::super::domain::{Act, ActKind, ActState, Purpose, Target};
use super::super::ports::{Binding, Person, Session, SignIn};

/// A session's columns, then its person's, with its expiry in RFC 3339.
pub type SessionRow = (String, String, String, String, String);

/// A sign-in's columns: its id, provider and authorization request, its purpose's, then its
/// client's, all or none.
pub type SignInRow = (
    String,
    String,
    String,
    String,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
);

/// The sign-in a row keeps.
pub fn sign_in(row: SignInRow) -> Result<SignIn, StoreError> {
    let (
        id,
        issuer,
        nonce,
        verifier,
        name,
        invitation,
        session,
        act,
        client_id,
        redirect,
        state,
        challenge,
    ) = row;
    let client = match (client_id, redirect, state, challenge) {
        (Some(client_id), Some(redirect_uri), Some(state), Some(challenge)) => Some(Binding {
            client_id,
            redirect_uri,
            state,
            challenge,
        }),
        _ => None,
    };
    Ok(SignIn {
        id,
        issuer,
        nonce,
        verifier,
        purpose: purpose(&name, invitation, session, act)?,
        client,
    })
}

/// The id a column holds, which must be there.
fn id<T>(
    text: Option<String>,
    parse: fn(&str) -> Result<T, crate::ids::NotAnId>,
) -> Result<T, StoreError> {
    let text = text.ok_or_else(|| unknown("a missing id"))?;
    parse(&text).map_err(|error| unknown(&error.0))
}

/// The purpose a sign-in's columns name: reauthenticating names the act, and the session that
/// asked it unless a governance token did.
fn purpose(
    name: &str,
    invitation: Option<String>,
    session: Option<String>,
    act: Option<String>,
) -> Result<Purpose, StoreError> {
    match (name, session) {
        ("redeem", _) => Ok(Purpose::Redeem(id(invitation, InvitationId::parse)?)),
        ("sign_in", _) => Ok(Purpose::SignIn),
        ("reauthenticate", None) => Ok(Purpose::Act(id(act, ActId::parse)?)),
        ("reauthenticate", session) => Ok(Purpose::Reauthenticate {
            session: id(session, SessionId::parse)?,
            act: id(act, ActId::parse)?,
        }),
        (other, _) => Err(unknown(other)),
    }
}

pub fn session(
    (id, person, issuer, subject, expires_at): SessionRow,
) -> Result<Session, StoreError> {
    Ok(Session {
        id: SessionId::parse(&id).map_err(|error| unknown(&error.0))?,
        person: Person {
            id: PersonId::parse(&person).map_err(|error| unknown(&error.0))?,
            issuer,
            subject,
        },
        expires_at,
    })
}

/// The act a row of `act` keeps: its kind, about what it names; `None` for an act asked before
/// acts named what they are about, which no one can perform.
fn act_of(row: &PgRow) -> Result<Option<Act>, StoreError> {
    let kind: String = row.try_get("kind")?;
    let kind = ActKind::parse(&kind).ok_or_else(|| unknown(&kind))?;
    Ok(target_of(row)?.and_then(|target| kind.about(target)))
}

/// What a row of `act` names: the review setting's value, an app, or what governance or
/// credentials act on.
fn target_of(row: &PgRow) -> Result<Option<Target>, StoreError> {
    let required: Option<bool> = row.try_get("review_required")?;
    if let Some(required) = required {
        return Ok(Some(Target::Review { required }));
    }
    let issuer: Option<String> = row.try_get("app_issuer")?;
    let client_id: Option<String> = row.try_get("app_client_id")?;
    match (issuer, client_id) {
        (Some(issuer), Some(client_id)) => Ok(Some(Target::App { issuer, client_id })),
        _ => governed_of(row),
    }
}

/// What a row of `act` names otherwise: a version with its hash, a model provider of a kind, or a
/// connector.
fn governed_of(row: &PgRow) -> Result<Option<Target>, StoreError> {
    let version: Option<String> = row.try_get("version")?;
    let hash: Option<String> = row.try_get("hash")?;
    let connector: Option<String> = row.try_get("connector")?;
    let kind_named: Option<String> = row.try_get("provider_kind")?;
    let provider_kind = kind_named.as_deref().and_then(ProviderKind::parse);
    let target = match (version, hash, connector) {
        (Some(version), Some(hash), _) => {
            let version = VersionId::parse(&version).map_err(|error| unknown(&error.0))?;
            Target::version(version, &hash)
        }
        (_, _, Some(name)) => match provider_kind {
            Some(provider_kind) => Target::model_provider(&name, provider_kind),
            None => Target::connector(&name),
        },
        _ => None,
    };
    Ok(target)
}

/// The columns of `act` that keep what an act is about.
#[derive(Default)]
pub struct TargetColumns<'a> {
    pub version: Option<&'a str>,
    pub hash: Option<&'a str>,
    pub connector: Option<&'a str>,
    pub kind: Option<&'a str>,
    pub app: Option<(&'a str, &'a str)>,
    pub review: Option<bool>,
}

/// The columns `target` is kept in.
pub fn target_columns(target: &Target) -> TargetColumns<'_> {
    match target {
        Target::Version { version, hash } => TargetColumns {
            version: Some(version.as_str()),
            hash: Some(hash.as_str()),
            ..TargetColumns::default()
        },
        Target::Connector(name) => TargetColumns {
            connector: Some(name.as_str()),
            ..TargetColumns::default()
        },
        Target::ModelProvider { name, kind } => TargetColumns {
            connector: Some(name.as_str()),
            kind: Some(kind.as_str()),
            ..TargetColumns::default()
        },
        Target::App { issuer, client_id } => TargetColumns {
            app: Some((issuer.as_str(), client_id.as_str())),
            ..TargetColumns::default()
        },
        Target::Review { required } => TargetColumns {
            review: Some(*required),
            ..TargetColumns::default()
        },
    }
}

/// An act as its row keeps it; `None` for an act about nothing.
pub fn act_state(row: &PgRow) -> Result<Option<ActState>, StoreError> {
    let Some(act) = act_of(row)? else {
        return Ok(None);
    };
    Ok(Some(ActState {
        act,
        ticket: row.try_get("ticket")?,
        created: row.try_get("created")?,
        auth_time: row.try_get("auth_time")?,
        performed: row.try_get("performed")?,
        now: row.try_get("now")?,
    }))
}
