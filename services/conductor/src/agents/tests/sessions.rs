//! Sessions and their messages through the platform API: opened only with an agent of the newest
//! version, each message kept once by its id, and the events read after a sequence.

use serde_json::json;

use super::{agents_platform, new_id, says};

#[tokio::test]
async fn a_session_opens_only_with_an_agent_of_the_newest_version_in_postgres() {
    let agents = agents_platform().await;
    assert_eq!(agents.open("nobody").await.status, 404);
    assert_eq!(agents.open(&"a".repeat(65)).await.status, 404);
    let session = agents.session().await;
    let read = agents.read(&session).await;
    assert_eq!(
        read,
        json!({"id": session, "agent": "assistant", "state": "idle", "last_seq": 0})
    );
}

#[tokio::test]
async fn a_message_sent_again_gets_its_first_sequence_and_a_new_one_during_a_turn_conflicts_in_postgres()
 {
    let agents = agents_platform().await;
    let session = agents.session().await;
    let id = new_id(&agents.platformed).await;
    let first = agents.message(&session, &id, "Add a note.").await;
    assert_eq!(first.status, 202);
    assert_eq!(first.json(), json!({"seq": 1}));
    assert_eq!(agents.read(&session).await["state"], "working");
    let again = agents.message(&session, &id, "Another text.").await;
    assert_eq!((again.status, again.json()), (202, json!({"seq": 1})));
    let other = new_id(&agents.platformed).await;
    assert_eq!(agents.message(&session, &other, "More.").await.status, 409);
    for (id, text) in [
        ("not-an-id".to_owned(), "Hi.".to_owned()),
        (other.clone(), "a".repeat(32 * 1024 + 1)),
        (other.clone(), "a\0b".to_owned()),
    ] {
        assert_eq!(agents.message(&session, &id, &text).await.status, 400);
    }
    agents.script([says("Noted.")]);
    agents.take().await;
    assert_eq!(
        agents.message(&session, &id, "Again.").await.json(),
        json!({"seq": 1})
    );
    assert_eq!(agents.say(&session, "Next.").await, 4);
    let missing = new_id(&agents.platformed).await;
    assert_eq!(agents.message(&missing, &other, "Hi.").await.status, 404);
}

#[tokio::test]
async fn events_are_read_after_a_sequence_within_their_limits_in_postgres() {
    let agents = agents_platform().await;
    let session = agents.session().await;
    agents.say(&session, "Hello.").await;
    agents.script([says("Hi.")]);
    agents.take().await;
    let page = agents.events_page(&session, "?after=1&limit=1").await;
    assert_eq!(page.status, 200);
    let events = page.json()["events"].clone();
    assert_eq!(events.as_array().unwrap().len(), 1);
    assert_eq!(events[0]["seq"], 2);
    assert_eq!(events[0]["turn"], 1);
    assert_eq!(
        events[0]["event"],
        json!({"type": "answer", "text": "Hi.", "finish": "stop"})
    );
    for query in ["?limit=0", "?limit=501", "?after=-1", "?limit=x"] {
        assert_eq!(
            agents.events_page(&session, query).await.status,
            400,
            "{query}"
        );
    }
    let seqs: Vec<i64> = agents
        .events(&session)
        .await
        .iter()
        .map(|event| event["seq"].as_i64().unwrap())
        .collect();
    assert_eq!(seqs, [1, 2, 3]);
}
