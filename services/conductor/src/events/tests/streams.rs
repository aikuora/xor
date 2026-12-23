//! The streams, read over HTTP as a client reads them: each event once, in order, after
//! `Last-Event-ID`, then each one the writer copies as it commits; and at most 8 of an operator's
//! streams open on a replica, the engine's and its projects' together.

use std::time::Duration;

use crate::identity::tests::platformed;
use crate::streams::STREAMS_MAX;
use crate::streams::testing::{Sse, open, served};

use super::{STREAM, fed, number, recorded};

/// How often a test tries again to open a stream.
const POLL: Duration = Duration::from_millis(250);

#[tokio::test]
async fn a_stream_resumes_after_its_last_event_id_and_sends_each_event_once_as_it_is_copied_in_postgres()
 {
    let platform = platformed().await;
    recorded(&platform.database, &platform.project, 3).await;
    fed(&platform.database).await;
    let events = platform.events(None).await;
    let positions: Vec<i64> = events
        .iter()
        .map(|event| number(event, "position"))
        .collect();
    let theirs = platform.events(Some(&platform.project)).await;
    let seqs: Vec<i64> = theirs.iter().map(|event| number(event, "seq")).collect();
    let base = served(platform.router.clone()).await;
    let credential = platform.operator.as_str();
    let own = format!("/v1/projects/{}/events/stream", platform.project);
    let mut engine = Sse::open(&base, (STREAM, credential), Some(positions[0])).await;
    let mut project = Sse::open(&base, (&own, credential), Some(1)).await;
    for at in &positions[1..] {
        let frame = engine.frame().await;
        assert_eq!(frame.id, Some(*at));
        assert_eq!(frame.data["position"], at.to_string());
    }
    for seq in &seqs[1..] {
        let frame = project.frame().await;
        assert_eq!(
            (frame.id, frame.data["seq"].clone()),
            (Some(*seq), seq.to_string().into())
        );
    }
    recorded(&platform.database, &platform.project, 1).await;
    fed(&platform.database).await;
    let copied = platform.events(None).await;
    let newest = copied.last().unwrap();
    assert_eq!(engine.frame().await.data, *newest);
    assert_eq!(project.frame().await.id, seqs.last().map(|seq| seq + 1));
}

#[tokio::test]
async fn an_operator_keeps_at_most_8_streams_open_and_the_next_is_refused_in_postgres() {
    let platform = platformed().await;
    let base = served(platform.router.clone()).await;
    let credential = platform.operator.as_str();
    let own = format!("/v1/projects/{}/events/stream", platform.project);
    let mut streams = Vec::new();
    for at in 0..STREAMS_MAX {
        let path = if at % 2 == 0 { STREAM } else { own.as_str() };
        streams.push(Sse::open(&base, (path, credential), None).await);
    }
    for path in [STREAM, own.as_str()] {
        assert_eq!(
            open(&base, (path, credential), None).await.status,
            429,
            "{path}"
        );
    }
    let page = platform.page(credential, None, "").await;
    assert_eq!(page.status, 200, "pages are not streams");
    drop(streams.pop());
    // A stream whose client left gives its place back once a write finds its connection closed.
    recorded(&platform.database, &platform.project, 1).await;
    fed(&platform.database).await;
    let mut status = 429;
    while status == 429 {
        tokio::time::sleep(POLL).await;
        status = open(&base, (STREAM, credential), None).await.status;
    }
    assert_eq!(status, 200);
}
