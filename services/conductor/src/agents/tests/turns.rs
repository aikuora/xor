//! Turns as a replica takes them up: the model's answers read from the record, the tools it
//! chooses run through their Grant and approval, a turn that waits for a run holding nothing, and
//! retries of the failures a provider may get over.

use serde_json::{Value, json};

use super::super::application::Taken;
use super::super::domain::Stop;
use super::{Agents, Reply, agents_platform, chooses, fails, says};

impl Agents {
    /// Approves the approval the session's last `tool_waiting` names, then runs the run as
    /// `sandbox` does, ending it with `outcome`.
    pub async fn approve_and_run(&self, session: &str, outcome: &str) {
        let events = self.events(session).await;
        let waiting = events
            .iter()
            .rev()
            .find(|event| event["event"]["type"] == "tool_waiting")
            .unwrap();
        let approval = waiting["event"]["approval_id"].as_str().unwrap();
        assert_eq!(self.platformed.approve_run(approval).await.status, 200);
        let work = self.platformed.hand_out().await.unwrap();
        let run = work["run_id"].as_str().unwrap();
        assert_eq!(self.platformed.finish(run, outcome).await.status, 204);
    }
}

/// The messages of the `index`-th model call `egress` was asked for.
fn messages(agents: &Agents, index: usize) -> Vec<Value> {
    agents.asked()[index]["call"]["messages"]
        .as_array()
        .unwrap()
        .clone()
}

#[tokio::test]
async fn a_turn_answers_and_ends_answered_in_postgres() {
    let agents = agents_platform().await;
    let session = agents.session().await;
    agents.say(&session, "Say hello.").await;
    agents.script([says("Hello.")]);
    let taken = agents.take().await;
    assert!(
        matches!(taken[..], [Ok(Taken::Ended(Stop::Answered))]),
        "{taken:?}"
    );
    assert_eq!(
        agents.kinds(&session).await,
        ["message", "answer", "turn_ended"]
    );
    assert_eq!(agents.ended(&session).await["reason"], "answered");
    assert_eq!(agents.read(&session).await["state"], "idle");
    let asked = agents.asked();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0]["session_step"], "t1/a1/1");
    assert_eq!(asked[0]["agent"], "assistant");
    assert_eq!(asked[0]["call"]["tools"][0]["name"], "add_note");
    assert_eq!(
        messages(&agents, 0),
        [json!({"role": "user", "text": "Say hello."})]
    );
}

#[tokio::test]
async fn a_tool_call_that_writes_waits_for_its_approval_and_the_turn_goes_on_once_its_run_ends_in_postgres()
 {
    let agents = agents_platform().await;
    let session = agents.session().await;
    agents.say(&session, "Add a note.").await;
    agents.script([
        chooses(&[("add_note", json!({"text": "hello"}))]),
        says("Added."),
    ]);
    assert!(matches!(agents.take().await[..], [Ok(Taken::Waits)]));
    assert_eq!(
        agents.kinds(&session).await,
        ["message", "tool_call", "tool_waiting"]
    );
    assert_eq!(agents.read(&session).await["state"], "waiting");
    assert!(
        agents.claim().await.is_none(),
        "a waiting turn was taken up"
    );
    agents.approve_and_run(&session, "succeeded").await;
    assert_eq!(agents.read(&session).await["state"], "working");
    assert!(matches!(
        agents.take().await[..],
        [Ok(Taken::Ended(Stop::Answered))]
    ));
    let events = agents.events(&session).await;
    let result = &events[3]["event"];
    assert_eq!(
        *result,
        json!({"type": "tool_result", "tool_call_id": "t1/a1/c1", "state": "succeeded",
               "output": {"id": 1}})
    );
    assert_eq!(events[1]["event"]["tool_call_id"], "t1/a1/c1");
    assert_eq!(agents.kinds(&session).await[4..], ["answer", "turn_ended"]);
    assert_eq!(
        agents.asked().len(),
        2,
        "the recorded answer was asked again"
    );
    let second = messages(&agents, 1);
    assert_eq!(second.len(), 3);
    assert_eq!(second[2]["role"], "results");
    let returned = second[2]["results"].to_string();
    assert!(
        returned.contains("toolu_0") && returned.contains("\"id\":1"),
        "{returned}"
    );
}

#[tokio::test]
async fn a_failure_the_provider_may_get_over_is_retried_after_its_wait_before_any_text_in_postgres()
{
    let agents = agents_platform().await;
    let session = agents.session().await;
    agents.say(&session, "Hi.").await;
    let limited = Reply::Fail {
        pieces: Vec::new(),
        code: "rate_limited",
        retry_after: Some(7),
    };
    agents.script([fails("provider_unavailable"), limited, says("Hello.")]);
    agents.take().await;
    assert_eq!(agents.ended(&session).await["reason"], "answered");
    let steps: Vec<Value> = agents
        .asked()
        .iter()
        .map(|asked| asked["session_step"].clone())
        .collect();
    assert_eq!(steps, ["t1/a1/1", "t1/a1/2", "t1/a1/3"]);
    let waited: Vec<u32> = agents
        .clock
        .slept()
        .into_iter()
        .filter(|seconds| *seconds > 0)
        .collect();
    assert_eq!(waited, [1, 7]);
}

#[tokio::test]
async fn a_provider_still_unavailable_after_three_retries_ends_the_turn_naming_its_code_in_postgres()
 {
    let agents = agents_platform().await;
    let session = agents.session().await;
    agents.say(&session, "Hi.").await;
    agents.script(std::iter::repeat_n(fails("provider_unavailable"), 4));
    agents.take().await;
    let ended = agents.ended(&session).await;
    assert_eq!(ended["reason"], "provider_failed");
    assert_eq!(ended["code"], "provider_unavailable");
    assert_eq!(agents.asked().len(), 4);
    let waited: Vec<u32> = agents
        .clock
        .slept()
        .into_iter()
        .filter(|seconds| *seconds > 0)
        .collect();
    assert_eq!(waited, [1, 2, 4]);
}

#[tokio::test]
async fn egress_out_of_reach_is_asked_again_then_the_turn_ends_naming_why_in_postgres() {
    let agents = agents_platform().await;
    let session = agents.session().await;
    agents.say(&session, "Hi.").await;
    agents.script(std::iter::repeat_n(Reply::Unreachable, 4));
    agents.take().await;
    let ended = agents.ended(&session).await;
    assert_eq!(ended["reason"], "provider_failed");
    assert_eq!(ended["code"], "provider_unavailable");
    assert_eq!(agents.asked().len(), 4);
}

#[tokio::test]
async fn a_failure_after_text_was_shown_is_not_retried_in_postgres() {
    let agents = agents_platform().await;
    let session = agents.session().await;
    agents.say(&session, "Hi.").await;
    agents.script([Reply::Fail {
        pieces: vec!["Hel".to_owned()],
        code: "provider_unavailable",
        retry_after: None,
    }]);
    agents.take().await;
    assert_eq!(agents.ended(&session).await["code"], "provider_unavailable");
    assert_eq!(agents.asked().len(), 1);
}

#[tokio::test]
async fn an_input_too_long_is_asked_once_more_without_the_oldest_turns_in_postgres() {
    let agents = agents_platform().await;
    let session = agents.session().await;
    for text in ["One.", "Two."] {
        agents.say(&session, text).await;
        agents.script([says("Ok.")]);
        agents.take().await;
    }
    agents.say(&session, "Three.").await;
    agents.script([
        fails("input_too_long"),
        says("Ok."),
        fails("input_too_long"),
    ]);
    agents.take().await;
    assert_eq!(agents.ended(&session).await["reason"], "answered");
    let asked = agents.asked().len();
    assert!(messages(&agents, asked - 1).len() < messages(&agents, asked - 2).len());
}
