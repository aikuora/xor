//! Components written by hand in the WebAssembly text format, each with a `manifest` export that
//! behaves as one attack on the build: it loops, exhausts memory, reaches the connector or keeps
//! state to answer differently the second time.

use super::*;

/// A component of the `project` world whose core `manifest` function has `body`. The connector's
/// `call` is imported as `$call`; memory holds `{"format":1}` at 100 and `{"format":2}` at 120,
/// each 12 bytes; a function returns its string through the area at 0.
fn component(body: &str) -> Vec<u8> {
    component_importing("", body)
}

/// The same component, also importing `imports`.
fn component_importing(imports: &str, body: &str) -> Vec<u8> {
    let text = format!(
        r#"(component
  {imports}
  (import "xor:tool/connector@0.2.0" (instance $connector
    (type $answer (record (field "status" u16) (field "body" string)))
    (export "answer" (type $a (eq $answer)))
    (export "call" (func (param "endpoint" string) (param "request" string)
      (result (result $a (error string)))))))
  (core module $libc
    (memory (export "memory") 1)
    (func (export "realloc") (param i32 i32 i32 i32) (result i32) (i32.const 4096)))
  (core instance $libc (instantiate $libc))
  (core func $call (canon lower (func $connector "call")
    (memory (core memory $libc "memory")) (realloc (core func $libc "realloc"))))
  (core module $project
    (import "libc" "memory" (memory 1))
    (import "host" "call" (func $call (param i32 i32 i32 i32 i32)))
    (global $reads (mut i32) (i32.const 0))
    (data (i32.const 100) "{{\"format\":1}}")
    (data (i32.const 120) "{{\"format\":2}}")
    (func (export "manifest") (result i32)
      {body})
    (func (export "run") (param i32 i32 i32 i32) (result i32) unreachable))
  (core instance $project (instantiate $project
    (with "libc" (instance $libc))
    (with "host" (instance (export "call" (func $call))))))
  (func (export "manifest") (result string)
    (canon lift (core func $project "manifest")
      (memory (core memory $libc "memory")) (realloc (core func $libc "realloc"))))
  (func (export "run") (param "tool" string) (param "input" string)
    (result (result string (error string)))
    (canon lift (core func $project "run")
      (memory (core memory $libc "memory")) (realloc (core func $libc "realloc")))))"#
    );
    // Wasmtime reads the text format itself in tests, through its `wat` feature.
    text.into_bytes()
}

/// Returns the 12-byte string at `address`.
fn answer(address: u32) -> String {
    format!(
        "(i32.store (i32.const 0) (i32.const {address})) (i32.store (i32.const 4) (i32.const 12)) (i32.const 0)"
    )
}

async fn reads(body: &str) -> [Result<String, String>; 2] {
    ComponentReader::new()
        .unwrap()
        .read_twice(component(body))
        .await
        .unwrap()
}

#[tokio::test]
async fn a_manifest_is_read_twice() {
    let expected = Ok("{\"format\":1}".to_owned());
    assert_eq!(reads(&answer(100)).await, [expected.clone(), expected]);
}

#[tokio::test]
async fn no_state_reaches_the_second_read() {
    // The first read of an instance answers the string at 100, every later one the string at 120;
    // each read is an instance's first.
    let body = format!(
        "(global.set $reads (i32.add (global.get $reads) (i32.const 1))) \
         (if (result i32) (i32.eq (global.get $reads) (i32.const 1)) \
           (then {}) (else {}))",
        answer(100),
        answer(120)
    );
    let expected = Ok("{\"format\":1}".to_owned());
    assert_eq!(reads(&body).await, [expected.clone(), expected]);
}

#[tokio::test]
async fn a_manifest_that_never_returns_is_stopped() {
    let [first, _] = reads("(loop $forever (br $forever)) unreachable").await;
    assert_eq!(
        first,
        Err("the manifest ran past the build's time limit".to_owned())
    );
}

#[tokio::test]
async fn a_manifest_that_exhausts_memory_is_stopped() {
    // It grows until refused; past 512 MiB (8,192 pages) it answers, so only the limit stops it.
    let body = format!(
        "(loop $grow (br_if $grow (i32.ne (memory.grow (i32.const 256)) (i32.const -1)))) \
         (if (result i32) (i32.gt_u (memory.size) (i32.const 8192)) (then {}) (else unreachable))",
        answer(100)
    );
    let body = body.as_str();
    let [first, _] = reads(body).await;
    assert_eq!(first, Err("the component stopped with an error".to_owned()));
}

#[tokio::test]
async fn a_manifest_that_reaches_the_connector_is_stopped() {
    let body = format!(
        "(call $call (i32.const 100) (i32.const 12) (i32.const 120) (i32.const 12) (i32.const 200)) {}",
        answer(100)
    );
    let [first, _] = reads(&body).await;
    assert_eq!(first, Err(CONNECTOR_REACHED.to_owned()));
}

#[tokio::test]
async fn a_component_that_imports_anything_else_is_refused() {
    let environment = r#"(import "wasi:cli/environment@0.2.6" (instance
    (export "get-arguments" (func (result (list string))))))"#;
    let refused = ComponentReader::new()
        .unwrap()
        .read_twice(component_importing(environment, &answer(100)))
        .await;
    assert_eq!(
        refused,
        Err("the component stopped with an error".to_owned())
    );
}

#[tokio::test]
async fn bytes_that_are_not_a_component_are_refused() {
    let refused = ComponentReader::new()
        .unwrap()
        .read_twice(b"not a component".to_vec())
        .await;
    assert_eq!(refused, Err("it is not a WebAssembly component".to_owned()));
}
