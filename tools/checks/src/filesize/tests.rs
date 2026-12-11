use super::judge;

fn lines(count: usize) -> String {
    "let x = 1;\n".repeat(count)
}

#[test]
fn an_empty_file_passes() {
    assert_eq!(judge("a.rs", ""), None);
}

#[test]
fn a_file_at_the_limit_passes() {
    assert_eq!(judge("a.rs", &lines(400)), None);
}

#[test]
fn a_file_over_the_limit_fails() {
    let violation = judge("a.rs", &lines(401)).map(|violation| violation.rule);
    assert_eq!(violation.as_deref(), Some("filesize"));
}

#[test]
fn its_test_module_does_not_count() {
    let text = format!(
        "{}#[cfg(test)]\nmod tests {{\n{}}}\n",
        lines(400),
        lines(50)
    );
    assert_eq!(judge("a.rs", &text), None);
}
