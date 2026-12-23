//! The issuers a project may trust, the team issuer an engine's team projects sign in at, optional,
//! and the engine's own key, which signs the client assertions a sign-in there authenticates with.

use ::config::{SettingError, Settings, invalid};
use serde::Deserialize;

use crate::identity::EngineKey;
use crate::tenancy::{Issuers, Provider};

pub const LOCAL_ISSUERS: &str = "XOR_CONDUCTOR_LOCAL_ISSUERS";
pub const TEAM_ISSUER: &str = "XOR_CONDUCTOR_TEAM_ISSUER";
pub const ENGINE_KEY_FILE: &str = "XOR_CONDUCTOR_ENGINE_KEY_FILE";
const TEAM: &str = "a JSON object {\"issuer\", \"client_id\"}: an https issuer, or an http://localhost one where local issuers are allowed, and the engine's client id there, printable without whitespace";
const ENGINE_KEY: &str = "a file of exactly one line, an Ed25519 private key in PKCS#8, in base64";

/// The one value that lets a project trust an `http://localhost` issuer.
const ALLOWED: &str = "true";

/// The setting as the operator writes it.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TeamIssuer {
    issuer: String,
    client_id: String,
}

/// The issuers a project may trust, the team issuer, and the engine's own key, which signs in there.
pub fn trusted(
    settings: &Settings<impl Fn(&str) -> Option<String>>,
) -> Result<(Issuers, Option<Provider>, EngineKey), SettingError> {
    let issuers = issuers(settings)?;
    let team = team_issuer(settings, issuers)?;
    Ok((issuers, team, engine_key(settings)?))
}

/// Local issuers only when the operator of a platform on one machine sets `true`.
fn issuers(settings: &Settings<impl Fn(&str) -> Option<String>>) -> Result<Issuers, SettingError> {
    match settings.optional(LOCAL_ISSUERS).as_deref() {
        None => Ok(Issuers::Https),
        Some(ALLOWED) => Ok(Issuers::Local),
        Some(_) => Err(invalid(LOCAL_ISSUERS, "`true`, or unset")),
    }
}

/// The team issuer and the engine's client id there, an issuer `allowed` lets a project trust;
/// `None` when unset, on an engine run alone.
fn team_issuer(
    settings: &Settings<impl Fn(&str) -> Option<String>>,
    allowed: Issuers,
) -> Result<Option<Provider>, SettingError> {
    let Some(text) = settings.optional(TEAM_ISSUER) else {
        return Ok(None);
    };
    let refused = || invalid(TEAM_ISSUER, TEAM);
    let read: TeamIssuer = serde_json::from_str(&text).map_err(|_| refused())?;
    Provider::parse(&read.issuer, &read.client_id, allowed)
        .map(Some)
        .map_err(|_| refused())
}

/// The engine's own key, from its file, which must hold exactly one.
fn engine_key(
    settings: &Settings<impl Fn(&str) -> Option<String>>,
) -> Result<EngineKey, SettingError> {
    let text = settings.secret_file(ENGINE_KEY_FILE)?;
    EngineKey::read(&text).map_err(|_| invalid(ENGINE_KEY_FILE, ENGINE_KEY))
}
