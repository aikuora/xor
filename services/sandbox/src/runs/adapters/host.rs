//! What a project's component imports: `xor:tool/connector`, which lets it make only its run's
//! call.

use super::super::domain::{Request, allows, body_of};
use super::super::ports::Egress;

wasmtime::component::bindgen!({
    path: "../../contracts/external/tool.wit",
    world: "project",
    imports: { default: async },
    exports: { default: async },
});

pub use self::xor::tool::connector::{Answer, Host};

/// The state of one run's store: the request it may make, and the way out.
pub struct RunHost<E> {
    pub request: Request,
    pub egress: E,
}

impl<E: Egress> Host for RunHost<E> {
    async fn call(&mut self, endpoint: String, request: String) -> Result<Answer, String> {
        if !allows(&self.request, &endpoint) {
            return Err(format!("{endpoint} is not this run's call"));
        }
        let body = body_of(&request)?;
        let answer = self.egress.send(&self.request, body).await?;
        Ok(Answer {
            status: answer.status,
            body: answer.body,
        })
    }
}
