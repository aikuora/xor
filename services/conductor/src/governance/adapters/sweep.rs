//! Expires the approvals past their lifetime every minute, across every project. Every read and
//! answer of an approval expires it too, so the sweep ends the runs whose approval no one looks at.

use std::time::Duration;

use crate::platform::Platform;

use super::super::application::{expire_due, projects_with_approvals};

/// How often the sweep looks.
const SWEEP_SECONDS: u64 = 60;

/// Sweeps until the process stops.
pub async fn serve_expiry(platform: Platform) {
    loop {
        sweep_approvals(&platform).await;
        tokio::time::sleep(Duration::from_secs(SWEEP_SECONDS)).await;
    }
}

/// Expires every approval past its lifetime, project by project. A sweep stops at a store's error,
/// and the next one starts over.
pub async fn sweep_approvals(platform: &Platform) {
    let Ok(projects) = projects_with_approvals(&platform.governance).await else {
        return;
    };
    for project in projects {
        let ports = (&platform.governance, platform, platform);
        if expire_due(ports, &project).await.is_err() {
            return;
        }
    }
}
