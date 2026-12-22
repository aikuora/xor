pub mod clock;
pub mod egress;
pub mod http;
mod leases;
mod modules;
pub mod operation;
pub mod postgres;
pub mod serve;
pub mod stream;
pub mod turns;

use utoipa_axum::router::OpenApiRouter;

use crate::platform::Platform;

/// The platform API's session routes, the stream among them.
pub fn platform_router() -> OpenApiRouter<Platform> {
    http::router().merge(stream::router())
}
