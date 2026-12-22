//! Each run's component, named by its version and that version's component's SHA-256: found by
//! that name among the kept files without reading it, or read from `conductor` by its version and
//! loaded only once its bytes have that SHA-256; cached by it, so runs of two versions run side by
//! side, each from its own.

use std::path::Path;

use super::*;
use crate::digest::sha256;

const PROJECT: &str = "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01";
const FIRST: &str = "7d1e0c52-3f9a-4b6e-9a0d-1c2b3d4e5f60";
const SECOND: &str = "8e2f1d63-4a0b-4c7f-8b1e-2d3c4e5f6a71";
/// A `run` that traps.
const TRAPS: &str = "unreachable";
const ANSWERED: &str = "{}";
const TRAPPED: &str = "the tool stopped with an error";

/// The folder a test of `name` keeps its project's compiled components in, empty.
fn folder(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("xor-versions-{name}-{}", std::process::id()));
    let _clean = std::fs::remove_dir_all(&root);
    root.join(PROJECT)
}

/// A runtime of the project that keeps in `folder`, whose versions' components `conductor`
/// answers as `components` gives them, by version.
fn runtime_of(folder: &Path, components: &[(&str, String)]) -> ComponentRuntime<Source> {
    let limits = RunLimits {
        time_millis: LIMIT_MILLIS,
        memory_bytes: RUN_MEMORY_MAX_BYTES,
    };
    let key = Key::read(&[1; KEY_BYTES][..]).unwrap().of_project(PROJECT);
    let source = Source {
        components: (components.iter())
            .map(|(version, text)| ((*version).to_owned(), text.as_bytes().to_vec()))
            .collect(),
        asked: Mutex::default(),
    };
    ComponentRuntime::new(None, source, Kept::new(folder.to_owned(), key), limits).unwrap()
}

/// The work of a run of `version`, whose build kept the component `text`.
fn of(version: &str, text: &str) -> Tools {
    Tools::Kept {
        version: version.to_owned(),
        sha256: sha256(text.as_bytes()),
    }
}

/// What the tool returned in `runtime` from the component `tools` names, or why its run stopped.
async fn ran(runtime: &ComponentRuntime<Source>, tools: Tools) -> String {
    let ran = run_from(
        runtime,
        ("curate", tools),
        &Route::default(),
        &Gate::default(),
    )
    .await;
    ran.map_or_else(
        |stopped| stopped.0,
        |run| returned(run).unwrap_or_else(|failure| failure),
    )
}

fn asked(runtime: &ComponentRuntime<Source>) -> Vec<String> {
    runtime.source.asked.lock().unwrap().clone()
}

/// The names of the files kept in `folder`, none when it was never made.
fn kept_in(folder: &Path) -> Vec<String> {
    std::fs::read_dir(folder).map_or_else(
        |_| Vec::new(),
        |entries| {
            entries
                .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
                .collect()
        },
    )
}

#[tokio::test]
async fn a_versions_component_is_read_once_by_its_version_kept_and_found_by_its_sha256_after() {
    let folder = folder("read-once");
    let answers = component(ANSWER);
    let runtime = runtime_of(&folder, &[(FIRST, answers.clone())]);
    assert_eq!(ran(&runtime, of(FIRST, &answers)).await, ANSWERED);
    assert_eq!(ran(&runtime, of(FIRST, &answers)).await, ANSWERED);
    assert_eq!(asked(&runtime), [FIRST], "read once, then cached");
    let kept = kept_in(&folder);
    assert_eq!(kept.len(), 1, "{kept:?}");
    assert!(kept[0].starts_with(&format!("{}-", sha256(answers.as_bytes()))));
    let restarted = runtime_of(&folder, &[]);
    assert_eq!(ran(&restarted, of(FIRST, &answers)).await, ANSWERED);
    assert_eq!(asked(&restarted), Vec::<String>::new(), "found by its name");
}

#[tokio::test]
async fn a_component_whose_sha256_is_not_the_one_its_version_keeps_is_neither_run_nor_kept() {
    let folder = folder("other-sha256");
    let answered = component(ANSWER);
    let runtime = runtime_of(&folder, &[(FIRST, answered.clone())]);
    let named = of(FIRST, &component(TRAPS));
    assert_eq!(ran(&runtime, named.clone()).await, OTHER_COMPONENT);
    assert_eq!(ran(&runtime, named).await, OTHER_COMPONENT);
    assert_eq!(
        asked(&runtime),
        [FIRST, FIRST],
        "a refused read is not cached"
    );
    assert_eq!(kept_in(&folder), Vec::<String>::new());
    assert_eq!(ran(&runtime, of(FIRST, &answered)).await, ANSWERED);
}

#[tokio::test]
async fn runs_of_two_versions_run_side_by_side_each_from_the_component_its_own_build_kept() {
    let folder = folder("two-versions");
    let (first, second) = (component(ANSWER), component(TRAPS));
    let components = [(FIRST, first.clone()), (SECOND, second.clone())];
    let runtime = Arc::new(runtime_of(&folder, &components));
    let runs = [(FIRST, &first), (SECOND, &second), (FIRST, &first)].map(|(version, text)| {
        let (runtime, tools) = (Arc::clone(&runtime), of(version, text));
        tokio::spawn(async move { ran(&runtime, tools).await })
    });
    let mut ended = Vec::new();
    for run in runs {
        ended.push(tokio::time::timeout(BOUND, run).await.unwrap().unwrap());
    }
    assert_eq!(ended, [ANSWERED, TRAPPED, ANSWERED]);
    let mut read = asked(&runtime);
    read.sort_unstable();
    assert_eq!(read, [FIRST, SECOND], "each version's own, once");
    assert_eq!(kept_in(&folder).len(), 1, "only the file kept last");
}

#[tokio::test]
async fn a_run_whose_version_keeps_no_component_fails_and_reads_none() {
    let folder = folder("none");
    let runtime = runtime_of(&folder, &[(FIRST, component(ANSWER))]);
    assert_eq!(ran(&runtime, Tools::Missing).await, NO_COMPONENT);
    assert_eq!(
        ran(&runtime, Tools::Placed).await,
        "the project has no version deployed"
    );
    assert_eq!(asked(&runtime), Vec::<String>::new());
    let unknown = of(SECOND, &component(ANSWER));
    assert!(
        ran(&runtime, unknown)
            .await
            .contains("conductor answered 404")
    );
}
