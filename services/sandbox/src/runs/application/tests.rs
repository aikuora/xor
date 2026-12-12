use std::future::{Future, ready};
use std::sync::Mutex;

use super::super::domain::{Answer, Request, ToolRun, Work};
use super::*;

#[derive(Default)]
struct FakeWork {
    queued: Mutex<Option<Work>>,
    reported: Mutex<Vec<(String, Finished)>>,
}

impl WorkSource for FakeWork {
    fn next(&self) -> impl Future<Output = Result<Option<Work>, PortError>> + Send {
        ready(Ok(self.queued.lock().unwrap().take()))
    }

    fn report(
        &self,
        run_id: &str,
        finished: Finished,
    ) -> impl Future<Output = Result<(), PortError>> + Send {
        self.reported
            .lock()
            .unwrap()
            .push((run_id.to_owned(), finished));
        ready(Ok(()))
    }
}

/// A runtime whose tool makes one call and returns the answer's body.
struct FakeRuntime;

impl ToolRuntime for FakeRuntime {
    async fn run<E: Egress>(&self, work: &Work, egress: E) -> Result<ToolRun, PortError> {
        let answer = egress.send(&work.request, work.input.clone()).await;
        Ok(ToolRun {
            result: answer.map(|answer| answer.body),
            startup_micros: 5,
        })
    }
}

#[derive(Clone)]
struct FakeEgress;

impl Egress for FakeEgress {
    fn send(
        &self,
        _: &Request,
        body: String,
    ) -> impl Future<Output = Result<Answer, String>> + Send {
        ready(Ok(Answer { status: 201, body }))
    }
}

fn work(tool: &str) -> Work {
    Work {
        run_id: "5f3c2a10-9b1e-4d3a-8f61-2c7e9d4b8a22".to_owned(),
        tool: tool.to_owned(),
        input: "{\"text\":\"hello\"}".to_owned(),
        request: Request {
            project_id: "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01".to_owned(),
            run_id: "5f3c2a10-9b1e-4d3a-8f61-2c7e9d4b8a22".to_owned(),
            connector: "notes".to_owned(),
            method: "POST".to_owned(),
            path: "/notes".to_owned(),
        },
    }
}

fn ports(queued: Option<Work>) -> Ports<FakeWork, FakeRuntime, FakeEgress> {
    let work = FakeWork::default();
    *work.queued.lock().unwrap() = queued;
    Ports {
        work,
        runtime: FakeRuntime,
        egress: FakeEgress,
    }
}

#[tokio::test]
async fn without_work_it_does_nothing() {
    let ports = ports(None);
    assert!(!run_work(&ports).await.unwrap());
    assert!(ports.work.reported.lock().unwrap().is_empty());
}

#[tokio::test]
async fn runs_the_tool_and_reports_its_output() {
    let ports = ports(Some(work("add_note")));
    assert!(run_work(&ports).await.unwrap());
    let reported = ports.work.reported.lock().unwrap();
    let (run, finished) = &reported[0];
    assert_eq!(run, "5f3c2a10-9b1e-4d3a-8f61-2c7e9d4b8a22");
    assert!(finished.succeeded);
    assert_eq!(finished.output, "{\"text\":\"hello\"}");
    assert_eq!(finished.startup_micros, 5);
}

#[tokio::test]
async fn a_tool_name_outside_the_folder_fails_the_run() {
    let ports = ports(Some(work("../add_note")));
    assert!(run_work(&ports).await.unwrap());
    let reported = ports.work.reported.lock().unwrap();
    assert!(!reported[0].1.succeeded);
}
