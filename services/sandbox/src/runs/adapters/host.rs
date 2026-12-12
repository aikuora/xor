//! What a tool's component imports: `xor:tool/connector`, which lets it make only its run's call.

use super::super::domain::{Request, allows};
use super::super::ports::Egress;

wasmtime::component::bindgen!({
    path: "../../contracts/external/tool.wit",
    world: "tool",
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
    async fn call(&mut self, method: String, path: String, body: String) -> Result<Answer, String> {
        if !allows(&self.request, &method, &path) {
            return Err(format!("{method} {path} is not this run's call"));
        }
        let answer = self.egress.send(&self.request, body).await?;
        Ok(Answer {
            status: answer.status,
            body: answer.body,
        })
    }
}
