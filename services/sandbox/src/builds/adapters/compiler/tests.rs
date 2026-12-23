//! The compiler's walls, with a shell script standing in for Node: it writes, as the component,
//! what a bundle's code could see while compiling, its folder, its contents and its environment.

use std::path::Path;
use std::time::Duration;

use super::*;

/// A stand-in for `compile.mjs` that records what the compiler gives it, or, when asked, starts a
/// process of its own that sleeps, as `ComponentizeJS` starts the one that runs the bundle, writes
/// its id beside the script, and sleeps too.
const SCRIPT: &str = r#"wit=$1; folder=$2
if grep -q sleep "$folder/project.js"; then sleep 30 & echo $! > "$0.pid"; sleep 30; fi
seen=$(pwd; ls -A "$folder"; env)
printf '%s\n' "$seen" > "$folder/project.wasm""#;

fn compiler(script: &Path, limit: Duration) -> NodeCompiler {
    NodeCompiler {
        node: PathBuf::from("/bin/sh"),
        script: script.to_owned(),
        wit: PathBuf::from("tool.wit"),
        home: None,
        limit,
    }
}

fn build(version_id: &str, bundle: &str) -> Build {
    Build {
        version_id: version_id.to_owned(),
        bundle: bundle.to_owned(),
    }
}

fn script(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("xor-compiler-test-{name}.sh"));
    std::fs::write(&path, SCRIPT).unwrap();
    path
}

#[tokio::test]
async fn each_build_compiles_alone_in_an_empty_folder_with_no_environment() {
    let script = script("walls");
    let compiler = compiler(&script, COMPILE_LIMIT);
    let first = build(
        "7d1e0c52-3f9a-4b6e-9a0d-1c2b3d4e5f60",
        "export const a = 1;",
    );
    let second = build(
        "8e2f1d63-4a0b-4c7f-8b1e-2d3c4e5f6a71",
        "export const b = 2;",
    );
    let (first_seen, second_seen) =
        tokio::join!(compiler.compile(&first), compiler.compile(&second));
    for (seen, version) in [(first_seen, &first), (second_seen, &second)] {
        let seen = String::from_utf8(seen.unwrap()).unwrap();
        let lines: Vec<&str> = seen.lines().collect();
        let folder = std::env::temp_dir().join(format!("xor-build-{}", version.version_id));
        assert_eq!(
            Path::new(lines[0]).file_name(),
            folder.file_name(),
            "{seen}"
        );
        assert_eq!(lines[1], "project.js", "{seen}");
        // `sh` sets a few variables of its own; nothing comes from sandbox's environment.
        let inherited: Vec<&&str> = lines[2..]
            .iter()
            .filter(|line| {
                !["PWD=", "SHLVL=", "OLDPWD=", "_="]
                    .iter()
                    .any(|own| line.starts_with(own))
            })
            .collect();
        assert!(inherited.is_empty(), "{inherited:?}");
        assert!(
            !folder.exists(),
            "the folder of {} was left",
            version.version_id
        );
    }
}

#[tokio::test]
async fn a_build_gets_only_its_users_home_for_its_working_files_and_cache() {
    let script = script("home");
    let home = std::env::temp_dir().join(format!("xor-compiler-home-{}", std::process::id()));
    let compiler = NodeCompiler {
        home: Some(home.clone()),
        ..compiler(&script, COMPILE_LIMIT)
    };
    let version = build(
        "a04b3f85-6c2d-4e9b-8d3a-4f5e6a7b8c93",
        "export const c = 3;",
    );
    let seen = String::from_utf8(compiler.compile(&version).await.unwrap()).unwrap();
    let mut set: Vec<&str> = seen
        .lines()
        .skip(2)
        .filter(|line| {
            !["PWD=", "SHLVL=", "OLDPWD=", "_="]
                .iter()
                .any(|own| line.starts_with(own))
        })
        .collect();
    set.sort_unstable();
    let home = home.display();
    assert_eq!(
        set,
        [format!("HOME={home}"), format!("TMPDIR={home}")],
        "{seen}"
    );
}

#[tokio::test]
async fn a_build_past_its_limit_is_stopped() {
    let script = script("limit");
    let compiler = compiler(&script, Duration::from_millis(500));
    let refused = compiler
        .compile(&build("9f3a2e74-5b1c-4d8a-9c2f-3e4d5f6a7b82", "sleep"))
        .await;
    assert_eq!(refused, Err("it ran past 0 seconds".to_owned()));
    let started = std::fs::read_to_string(format!("{}.pid", script.display())).unwrap();
    let alive = || {
        std::process::Command::new("/bin/sh")
            .args(["-c", "kill -0 \"$1\" 2>/dev/null", "sh", started.trim()])
            .status()
            .unwrap()
            .success()
    };
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while alive() && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(!alive(), "the compiler's own process outlived the limit");
}

#[tokio::test]
async fn a_version_id_that_is_not_a_uuid_never_names_a_folder() {
    let script = script("names");
    let compiler = compiler(&script, COMPILE_LIMIT);
    let refused = compiler.compile(&build("../../etc", "export {};")).await;
    assert_eq!(refused, Err("the version's id is not a UUID".to_owned()));
}
