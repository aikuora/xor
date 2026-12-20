//! The test model provider: it answers as Anthropic's Messages API and `OpenAI`'s Responses API, as
//! rig 0.47.2 reads them, what each test scripts on its control port, and records every request it
//! receives. With nothing scripted, it answers as a request's last message asks. It reads each
//! dialect on its own, never the platform's types, so a test of `egress` checks egress against the
//! wire and not against itself.

mod control;
mod dialect;
mod provider;
mod script;

use std::io;
use std::sync::Arc;

use tokio::net::TcpListener;

pub use script::{Models, Received, Script};

/// The provider serving on its two ports.
pub struct Running {
    /// The provider port, as `http://<address>`, which `egress` reaches as each kind.
    pub provider: String,
    /// The control port, as `http://<address>`.
    pub control: String,
    /// What it keeps of each model, for a test in the same process.
    pub models: Arc<Models>,
}

/// Serves the provider on `provider` and the control interface on `control`, until either fails.
///
/// # Errors
///
/// When the control port's listener fails.
pub async fn serve(
    provider: TcpListener,
    control: TcpListener,
    models: Arc<Models>,
) -> io::Result<()> {
    let answering = tokio::spawn(provider::serve(provider, Arc::clone(&models)));
    let served = axum::serve(control, control::router(models)).await;
    answering.abort();
    served
}

/// Starts the provider on two free ports of the loopback, for a test in the same process.
///
/// # Errors
///
/// When a port cannot be had.
pub async fn start() -> io::Result<Running> {
    let provider = TcpListener::bind("127.0.0.1:0").await?;
    let control = TcpListener::bind("127.0.0.1:0").await?;
    let models = Arc::new(Models::default());
    let running = Running {
        provider: format!("http://{}", provider.local_addr()?),
        control: format!("http://{}", control.local_addr()?),
        models: Arc::clone(&models),
    };
    tokio::spawn(serve(provider, control, models));
    Ok(running)
}
