//! `issuer`: the test issuer, as a program. It serves the provider on `ISSUER_PROVIDER_ADDRESS` and
//! the control port on `ISSUER_CONTROL_ADDRESS`, as the issuer `ISSUER_URL`, for the engine whose
//! client id is `ISSUER_CLIENT_ID` and whose public key is in the file `ISSUER_ENGINE_KEY_FILE`;
//! it prints where it listens, then `ready`, and serves until stopped.

use std::io::Write as _;
use std::sync::Arc;

use anyhow::Context as _;
use issuer::{Issuer, Settings, serve};
use tokio::net::TcpListener;

const PROVIDER: (&str, &str) = ("ISSUER_PROVIDER_ADDRESS", "0.0.0.0:8080");
const CONTROL: (&str, &str) = ("ISSUER_CONTROL_ADDRESS", "0.0.0.0:8081");
const URL: &str = "ISSUER_URL";
const CLIENT_ID: &str = "ISSUER_CLIENT_ID";
const ENGINE_KEY_FILE: &str = "ISSUER_ENGINE_KEY_FILE";

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let settings = settings()?;
    let issuer = Arc::new(Issuer::new(&settings)?);
    let provider = listener(PROVIDER).await?;
    let control = listener(CONTROL).await?;
    announce(&settings.issuer, (&provider, &control))?;
    serve(provider, control, issuer).await?;
    Ok(())
}

/// What the environment says the issuer is.
fn settings() -> anyhow::Result<Settings> {
    let key_file = required(ENGINE_KEY_FILE)?;
    let engine_key = std::fs::read_to_string(&key_file)
        .with_context(|| format!("{ENGINE_KEY_FILE}: {key_file} cannot be read"))?;
    Ok(Settings {
        issuer: required(URL)?,
        client_id: required(CLIENT_ID)?,
        engine_key,
    })
}

/// Prints the issuer and where it listens, then `ready`, for whoever started it.
fn announce(issuer: &str, (provider, control): (&TcpListener, &TcpListener)) -> anyhow::Result<()> {
    let (at, controlled) = (provider.local_addr()?, control.local_addr()?);
    let mut out = std::io::stdout().lock();
    writeln!(
        out,
        "issuer {issuer} at {at}, control at {controlled}\nready"
    )?;
    out.flush()?;
    Ok(())
}

/// The setting `name`, which must be given.
fn required(name: &str) -> anyhow::Result<String> {
    std::env::var(name).with_context(|| format!("{name} is not set"))
}

/// A listener on the address the variable names, or on its default when it is unset.
async fn listener((name, default): (&str, &str)) -> anyhow::Result<TcpListener> {
    let address = std::env::var(name).unwrap_or_else(|_| default.to_owned());
    TcpListener::bind(&address)
        .await
        .with_context(|| format!("{name}: cannot listen on {address}"))
}
