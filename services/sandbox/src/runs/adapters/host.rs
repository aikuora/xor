//! What a project's component imports: `xor:tool/connector`, whose every call is numbered and
//! asked of `conductor` first, and sent through `egress` only once `conductor` issued its request.
//! A call its run made in an earlier attempt gets its saved answer back without leaving; one that
//! waits for its approval, or differs from or repeats what the run made before, traps, so the
//! attempt ends there and the tool goes no further.

use super::super::domain::{Asked, Decision, Stop, body_of, issued_for};
use super::super::ports::{CallRoute, Egress, Exits};
use super::limits::Bounded;

wasmtime::component::bindgen!({
    path: "../../contracts/external/tool.wit",
    world: "project",
    imports: { default: async | trappable },
    exports: { default: async },
});

pub use self::xor::tool::connector::{Answer, Host};

/// The state of one run's store: the run, how many of its calls were made, sent or replayed, why
/// its attempt stopped at a call, once it did, the ways out, and the memory it holds.
pub struct RunHost<C, E> {
    pub run_id: String,
    pub made: u32,
    pub stopped: Option<Stop>,
    pub exits: Exits<C, E>,
    pub limits: Bounded,
}

impl<C, E> RunHost<C, E> {
    /// Stops the run's attempt at its current call for `stop`: the trap that ends it.
    fn stop(&mut self, stop: Stop) -> wasmtime::Error {
        self.stopped = Some(stop);
        wasmtime::Error::msg("the run's attempt stopped at a call")
    }
}

impl<C: CallRoute, E: Egress> Host for RunHost<C, E> {
    /// Numbers the call after the ones made so far, so a refused call takes no number, and a
    /// replayed one takes its own again.
    async fn call(
        &mut self,
        endpoint: String,
        request: String,
    ) -> wasmtime::Result<Result<Answer, String>> {
        let body = match body_of(&request) {
            Ok(body) => body,
            Err(refusal) => return Ok(Err(refusal)),
        };
        let asked = Asked {
            sequence: self.made.saturating_add(1),
            endpoint,
            body,
        };
        let request = match self.exits.calls.ask(&self.run_id, &asked).await {
            Ok(Decision::Send(request)) if issued_for(&request, &self.run_id, &asked) => request,
            Ok(Decision::Send(_)) => return Ok(Err("conductor issued another call".to_owned())),
            Ok(Decision::Replay(answer)) => {
                self.made = asked.sequence;
                return Ok(Ok(Answer {
                    status: answer.status,
                    body: answer.body,
                }));
            }
            Ok(Decision::Wait) => return Err(self.stop(Stop::Waiting)),
            Ok(Decision::Refused(reason)) => {
                if let Some(stop) = Stop::refused(&reason) {
                    return Err(self.stop(stop));
                }
                return Ok(Err(format!("{} was refused: {reason}", asked.endpoint)));
            }
            Err(unasked) => return Ok(Err(unasked)),
        };
        self.made = asked.sequence;
        let answer = self.exits.egress.send(&request, asked.body).await;
        Ok(answer.map(|answer| Answer {
            status: answer.status,
            body: answer.body,
        }))
    }
}
