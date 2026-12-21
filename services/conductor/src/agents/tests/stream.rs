//! Live text through PostgreSQL: each piece of an answer's text reaches every replica's listening
//! connection with its project, session and session step, in order, before the answer is durable.

use std::time::Duration;

use serde_json::Value;
use sqlx::postgres::PgListener;

use super::super::adapters::postgres::PIECES_CHANNEL;
use super::{Reply, agents_platform};

#[tokio::test]
async fn live_text_reaches_every_replica_with_its_session_step_through_notify_in_postgres() {
    let agents = agents_platform().await;
    let mut listener = PgListener::connect_with(&agents.platformed.database.app)
        .await
        .unwrap();
    listener.listen(PIECES_CHANNEL).await.unwrap();
    let session = agents.session().await;
    agents.say(&session, "Hi.").await;
    let long = "é".repeat(3000);
    agents.script([Reply::Answer {
        pieces: vec!["Hel".to_owned(), "lo. ".to_owned(), long.clone()],
        choices: Vec::new(),
        finish: "stop",
    }]);
    agents.take().await;
    let whole = format!("Hello. {long}");
    let mut text = String::new();
    let mut pieces = 0;
    while text.len() < whole.len() {
        pieces += 1;
        let received = tokio::time::timeout(Duration::from_secs(5), listener.recv())
            .await
            .unwrap()
            .unwrap();
        assert!(received.payload().len() < 8000);
        let piece: Value = serde_json::from_str(received.payload()).unwrap();
        assert_eq!(piece["project_id"], agents.project());
        assert_eq!(piece["session_id"], session.as_str());
        assert_eq!(piece["session_step"], "t1/a1/1");
        text.push_str(piece["text"].as_str().unwrap());
    }
    assert_eq!(text, whole);
    assert!(pieces > 1, "a piece over 4 KiB was sent whole");
    let events = agents.events(&session).await;
    assert_eq!(events[1]["event"]["text"], text.as_str());
}
