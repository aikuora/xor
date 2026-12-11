use super::{RepoFile, blank_tests, lines_without_tests};
use std::path::PathBuf;

fn file(relative: &str) -> RepoFile {
    RepoFile {
        relative: relative.to_owned(),
        absolute: PathBuf::from(relative),
    }
}

#[test]
fn an_empty_text_has_no_lines() {
    assert_eq!(lines_without_tests(""), 0);
}

#[test]
fn every_line_counts_without_a_test_module() {
    assert_eq!(lines_without_tests("fn a() {}\n\n// note\nfn b() {}\n"), 4);
}

#[test]
fn an_inline_test_module_is_left_out() {
    let text = "fn a() {}\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn t() {}\n}\nfn b() {}\n";
    assert_eq!(lines_without_tests(text), 2);
}

#[test]
fn a_declared_test_module_is_left_out() {
    assert_eq!(
        lines_without_tests("fn a() {}\n#[cfg(test)]\nmod tests;\n"),
        1
    );
}

#[test]
fn a_test_attribute_on_anything_but_a_module_counts() {
    assert_eq!(lines_without_tests("#[cfg(test)]\nfn helper() {}\n"), 2);
}

#[test]
fn files_in_a_tests_folder_and_tests_modules_are_tests() {
    assert!(file("tools/checks/tests/filesize.rs").is_test());
    assert!(file("src/filesize/tests.rs").is_test());
    assert!(!file("src/filesize.rs").is_test());
}

#[test]
fn code_is_known_by_its_extension() {
    assert!(file("src/main.rs").is_code());
    assert!(file("migrations/0001_init.sql").is_code());
    assert!(!file("README.md").is_code());
    assert!(!file("Makefile").is_code());
}

#[test]
fn blanking_tests_keeps_the_line_numbers() {
    let text = "fn a() {}\n#[cfg(test)]\nmod tests {\n    fn t() {}\n}\nfn b() {}";
    assert_eq!(blank_tests(text), "fn a() {}\n\n\n\n\nfn b() {}");
}

#[test]
fn blanking_an_empty_text_gives_an_empty_text() {
    assert_eq!(blank_tests(""), "");
}
