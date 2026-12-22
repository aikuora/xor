//! What a project's component imports: `xor:tool/connector`, whose every call is numbered and
//! asked of `conductor` first, and sent through `egress` only once `conductor` issued its request.

use super::super::domain::{Asked, Decision, body_of, issued_for};
use super::super::ports::{CallRoute, Egress, Exits};
use super::limits::Bounded;

wasmtime::component::bindgen!({
    path: "../../contracts/external/tool.wit",
    world: "project",
    imports: { default: async },
    exports: { default: async },
});

pub use self::xor::tool::connector::{Answer, Host};

/// The state of one run's store: the run, how many of its calls were let out, the ways out, and
/// the memory it holds.
pub struct RunHost<C, E> {
    pub run_id: String,
    pub sent: u32,
    pub exits: Exits<C, E>,
    pub limits: Bounded,
}

impl<C: CallRoute, E: Egress> Host for RunHost<C, E> {
    /// Numbers the call after the ones let out so far, so a refused call takes no number.
    async fn call(&mut self, endpoint: String, request: String) -> Result<Answer, String> {
        let asked = Asked {
            sequence: self.sent.saturating_add(1),
            endpoint,
            body: body_of(&request)?,
        };
        let request = match self.exits.calls.ask(&self.run_id, &asked).await? {
            Decision::Send(request) if issued_for(&request, &self.run_id, &asked) => request,
            Decision::Send(_) => return Err("conductor issued another call".to_owned()),
            Decision::Refused(reason) => {
                return Err(format!("{} was refused: {reason}", asked.endpoint));
            }
        };
        self.sent = asked.sequence;
        let answer = self.exits.egress.send(&request, asked.body).await?;
        Ok(Answer {
            status: answer.status,
            body: answer.body,
        })
    }
}
