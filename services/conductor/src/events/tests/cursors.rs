//! The one rule of every cursor, on all four routes, with retention run as the writer runs it: a
//! cursor below its floor is gone, with the oldest kept; one at it or above is answered, even with
//! nothing kept after it; and no cursor starts at the oldest event kept.

use serde_json::Value;

use crate::identity::tests::{Platformed, platformed, project};
use crate::streams::testing::{Sse, open, served};

use super::{STREAM, expired_up_to, fed, number, project_of, recorded};

/// What the cut left: the engine's floor and its oldest event kept, the project whose events the
/// cut fell among, and that project's floor.
struct Cut {
    floor: i64,
    kept: i64,
    project: String,
    project_floor: i64,
}

/// Two projects' events, interleaved, with those up to the second of this platform's project
/// deleted by retention.
async fn cut(platform: &Platformed) -> Cut {
    let other = project(&platform.router, &platform.operator, "acme-other")
        .await
        .0;
    for (project, count) in [(&platform.project, 3), (&other, 2), (&platform.project, 2)] {
        recorded(&platform.database, project, count).await;
        fed(&platform.database).await;
    }
    let events = platform.events(None).await;
    let before = platform.page(&platform.operator, None, "?after=0").await;
    assert_eq!(before.status, 200, "before any retention, the floor is 0");
    let theirs = |event: &&Value| project_of(event) == platform.project;
    let second = events.iter().filter(theirs).nth(1).unwrap();
    let floor = number(second, "position");
    expired_up_to(&platform.database, floor).await;
    let kept = events
        .iter()
        .map(|event| number(event, "position"))
        .find(|at| *at > floor);
    Cut {
        floor,
        kept: kept.unwrap(),
        project: platform.project.clone(),
        project_floor: number(second, "seq"),
    }
}

/// The page `query` asks of `project`, or of the engine, with its status.
async fn asked(platform: &Platformed, project: Option<&str>, query: &str) -> (u16, Value) {
    let answer = platform.page(&platform.operator, project, query).await;
    (answer.status, answer.json())
}

#[tokio::test]
async fn a_cursor_below_its_floor_is_gone_one_at_it_is_answered_and_none_starts_at_the_oldest_in_postgres()
 {
    let platform = platformed().await;
    let cut = cut(&platform).await;
    let (floor, kept) = (cut.floor, cut.kept);
    let gone = asked(&platform, None, &format!("?after={}", floor - 1)).await;
    assert_eq!(gone.0, 410);
    assert_eq!(gone.1["error"], "events.gone");
    assert_eq!(gone.1["oldest"], kept.to_string());
    let at = asked(&platform, None, &format!("?after={floor}&limit=1")).await;
    assert_eq!(
        (at.0, at.1["events"][0]["position"].clone()),
        (200, kept.to_string().into())
    );
    let none = asked(&platform, None, "?limit=1").await;
    assert_eq!(none.1["events"][0]["position"], kept.to_string());
    let newest = number(platform.events(None).await.last().unwrap(), "position");
    let past = asked(&platform, None, &format!("?after={newest}")).await;
    assert_eq!(
        (past.0, past.1["events"].clone()),
        (200, Value::Array(Vec::new()))
    );
    assert_eq!(past.1["next"], newest.to_string());
    let project = Some(cut.project.as_str());
    let below = asked(
        &platform,
        project,
        &format!("?after={}", cut.project_floor - 1),
    )
    .await;
    assert_eq!(below.0, 410);
    assert_eq!(below.1["oldest"], (cut.project_floor + 1).to_string());
    let from = asked(
        &platform,
        project,
        &format!("?after={}&limit=1", cut.project_floor),
    )
    .await;
    assert_eq!(
        from.1["events"][0]["seq"],
        (cut.project_floor + 1).to_string()
    );
    let fresh = asked(&platform, project, "?limit=1").await;
    assert_eq!(
        fresh.1["events"][0]["seq"],
        (cut.project_floor + 1).to_string()
    );
    assert_eq!(asked(&platform, project, "?after=99").await.1["next"], "99");
    for wrong in ["?limit=0", "?limit=501", "?after=-1", "?after=x"] {
        assert_eq!(asked(&platform, None, wrong).await.0, 400, "{wrong}");
        assert_eq!(asked(&platform, project, wrong).await.0, 400, "{wrong}");
    }
}

#[tokio::test]
async fn a_stream_follows_the_same_rule_from_its_last_event_id_in_postgres() {
    let platform = platformed().await;
    let cut = cut(&platform).await;
    let base = served(platform.router.clone()).await;
    let credential = platform.operator.as_str();
    let own = format!("/v1/projects/{}/events/stream", cut.project);
    for (path, floor, first) in [
        (STREAM, cut.floor, cut.kept),
        (own.as_str(), cut.project_floor, cut.project_floor + 1),
    ] {
        let below = open(&base, (path, credential), Some(floor - 1)).await;
        assert_eq!(below.status, 410, "{path}");
        assert_eq!(open(&base, (path, credential), Some(-1)).await.status, 400);
        for last in [Some(floor), None] {
            let mut sse = Sse::open(&base, (path, credential), last).await;
            assert_eq!(sse.frame().await.id, Some(first), "{path} after {last:?}");
        }
        Sse::open(&base, (path, credential), Some(i64::from(i32::MAX))).await;
    }
}
