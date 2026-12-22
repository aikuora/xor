use std::future::{Future, ready};
use std::sync::Mutex;

use super::super::domain::{Build, Outcome};
use super::*;

#[derive(Default)]
struct FakeBuilds {
    waiting: Mutex<Option<Build>>,
    reported: Mutex<Vec<(String, Outcome)>>,
}

impl BuildSource for FakeBuilds {
    fn next(&self) -> impl Future<Output = Result<Option<Build>, PortError>> + Send {
        ready(Ok(self.waiting.lock().unwrap().take()))
    }

    fn report(
        &self,
        version_id: &str,
        outcome: Outcome,
    ) -> impl Future<Output = Result<(), PortError>> + Send {
        self.reported
            .lock()
            .unwrap()
            .push((version_id.to_owned(), outcome));
        ready(Ok(()))
    }
}

/// A compiler whose component is the bundle's bytes, or that fails on an empty bundle.
struct FakeCompiler;

impl Compiler for FakeCompiler {
    fn compile(&self, build: &Build) -> impl Future<Output = Result<Vec<u8>, String>> + Send {
        ready(if build.bundle.is_empty() {
            Err("nothing to compile".to_owned())
        } else {
            Ok(build.bundle.as_bytes().to_vec())
        })
    }
}

/// A reader that answers the two reads it was given.
struct FakeReader([Result<String, String>; 2]);

impl ManifestReader for FakeReader {
    fn read_twice(
        &self,
        _: Vec<u8>,
    ) -> impl Future<Output = Result<[Result<String, String>; 2], String>> + Send {
        ready(Ok(self.0.clone()))
    }
}

fn ports(
    bundle: &str,
    reads: [Result<String, String>; 2],
) -> Ports<FakeBuilds, FakeCompiler, FakeReader> {
    let builds = FakeBuilds::default();
    *builds.waiting.lock().unwrap() = Some(Build {
        version_id: "7d1e0c52-3f9a-4b6e-9a0d-1c2b3d4e5f60".to_owned(),
        bundle: bundle.to_owned(),
    });
    Ports {
        builds,
        compiler: FakeCompiler,
        reader: FakeReader(reads),
    }
}

async fn reported(ports: &Ports<FakeBuilds, FakeCompiler, FakeReader>) -> Outcome {
    assert!(build_next(ports).await.unwrap());
    let reported = ports.builds.reported.lock().unwrap();
    assert_eq!(reported[0].0, "7d1e0c52-3f9a-4b6e-9a0d-1c2b3d4e5f60");
    reported[0].1.clone()
}

#[tokio::test]
async fn without_a_build_it_does_nothing() {
    let ports = ports("x", [Ok(String::new()), Ok(String::new())]);
    *ports.builds.waiting.lock().unwrap() = None;
    assert!(!build_next(&ports).await.unwrap());
    assert!(ports.builds.reported.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_manifest_read_alike_twice_is_reported_with_the_component_it_was_read_from() {
    let manifest = "{\"format\":1}".to_owned();
    let ports = ports("x", [Ok(manifest.clone()), Ok(manifest.clone())]);
    assert_eq!(
        reported(&ports).await,
        Outcome::Manifest {
            manifest,
            component: b"x".to_vec()
        }
    );
}

#[tokio::test]
async fn a_manifest_that_answers_differently_refuses_the_version() {
    let ports = ports(
        "x",
        [Ok("{\"a\":1}".to_owned()), Ok("{\"a\":2}".to_owned())],
    );
    assert!(matches!(reported(&ports).await, Outcome::Refused(_)));
}

#[tokio::test]
async fn a_bundle_that_does_not_compile_refuses_the_version() {
    let ports = ports("", [Ok(String::new()), Ok(String::new())]);
    let Outcome::Refused(reason) = reported(&ports).await else {
        panic!("an uncompiled bundle was kept");
    };
    assert!(reason.contains("nothing to compile"), "{reason}");
}
