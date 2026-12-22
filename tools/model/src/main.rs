//! `model`: the test model provider, as a program. It listens on `MODEL_PROVIDER_ADDRESS` as every
//! kind of model provider and on `MODEL_CONTROL_ADDRESS` for the tests, prints the addresses it
//! got, then `ready`, and serves until stopped.

use std::io::Write as _;
use std::net::SocketAddr;
use std::sync::Arc;

use anyhow::Context as _;
use model::{Models, serve};
use tokio::net::TcpListener;

const PROVIDER_ADDRESS: (&str, &str) = ("MODEL_PROVIDER_ADDRESS", "0.0.0.0:8080");
const CONTROL_ADDRESS: (&str, &str) = ("MODEL_CONTROL_ADDRESS", "0.0.0.0:8081");

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let provider = TcpListener::bind(address(PROVIDER_ADDRESS)?).await?;
    let control = TcpListener::bind(address(CONTROL_ADDRESS)?).await?;
    announce(&provider, &control)?;
    serve(provider, control, Arc::new(Models::default())).await?;
    Ok(())
}

/// Prints the addresses it got, then `ready`, for whoever started it.
fn announce(provider: &TcpListener, control: &TcpListener) -> anyhow::Result<()> {
    let (provider, control) = (provider.local_addr()?, control.local_addr()?);
    let mut out = std::io::stdout().lock();
    writeln!(out, "listening provider={provider} control={control}")?;
    writeln!(out, "ready")?;
    out.flush()?;
    Ok(())
}

/// The address the variable names, or its default when it is unset.
fn address((name, default): (&str, &str)) -> anyhow::Result<SocketAddr> {
    std::env::var(name)
        .unwrap_or_else(|_| default.to_owned())
        .parse()
        .with_context(|| format!("{name} is not an address and a port"))
}
