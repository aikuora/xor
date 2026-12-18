use std::path::Path;

use super::*;

fn template(name: &str, description: &str) -> Template {
    Template {
        name: TemplateName::parse(name).unwrap(),
        description: description.to_owned(),
    }
}

#[test]
fn a_template_name_is_one_plain_folder_name() {
    for valid in ["starter", "notes", "a", "two-words", "v2"] {
        assert_eq!(TemplateName::parse(valid).unwrap().as_str(), valid);
    }
    for invalid in [
        "",
        "Notes",
        "-notes",
        "../notes",
        "notes/xor",
        "./app",
        "no tes",
        &"a".repeat(65),
    ] {
        assert_eq!(
            TemplateName::parse(invalid),
            Err(InvalidName(invalid.to_owned()))
        );
    }
    assert_eq!(TemplateName::default_template().as_str(), "starter");
}

#[test]
fn a_file_path_holds_only_plain_names() {
    let path = FilePath::parse("tools/add-note.ts").unwrap();
    assert_eq!(path.names(), ["tools", "add-note.ts"]);
    assert_eq!(path.to_string(), "tools/add-note.ts");
    assert!(FilePath::parse(".gitignore").is_some());
    for unsafe_path in [
        "",
        "/etc/passwd",
        "../outside",
        "tools/../../outside",
        "./index.ts",
        "tools//index.ts",
        "tools/",
        "C:/Windows",
        "tools\\..\\outside",
        "nul\0byte",
        "tools/\u{1b}[2J.ts",
        "tools/line\nbreak.ts",
    ] {
        assert_eq!(FilePath::parse(unsafe_path), None, "{unsafe_path}");
    }
}

#[test]
fn a_description_becomes_one_line_without_control_characters() {
    assert_eq!(one_line("  A note.\nSecond line"), "A note.");
    assert_eq!(
        one_line("A \u{1b}[31mred\u{1b}[0m note"),
        "A [31mred[0m note"
    );
    assert_eq!(one_line(""), "");
}

#[test]
fn the_list_has_one_line_per_template_by_name() {
    let templates = [
        template("starter", "A read."),
        template("notes", "A write."),
    ];
    assert_eq!(list(&templates), "notes    A write.\nstarter  A read.\n");
    assert_eq!(list(&[]), "");
}

#[test]
fn the_answer_names_each_file_and_the_next_commands() {
    let files = [
        FilePath::parse("package.json").unwrap(),
        FilePath::parse("index.ts").unwrap(),
    ];
    let name = TemplateName::parse("notes").unwrap();
    assert_eq!(
        created(Path::new("."), &name, &files),
        "Created xor from the notes template:\n  xor/index.ts\n  xor/package.json\nNext:\n  \
         pnpm --dir xor install\n  xor login --operator <address>\n  \
         xor projects create <name> --oidc <issuer> --client-id <id>\n  xor deploy\n"
    );
    let elsewhere = created(Path::new("acme"), &name, &files);
    assert!(
        elsewhere.starts_with("Created acme/xor from the notes template:\n  acme/xor/index.ts\n")
    );
    assert!(elsewhere.contains("Next:\n  cd acme\n  pnpm --dir xor install\n"));
}

#[test]
fn the_next_cd_quotes_a_folder_a_shell_would_split() {
    let name = TemplateName::parse("notes").unwrap();
    let spaced = created(Path::new("my app"), &name, &[]);
    assert!(spaced.contains("  cd 'my app'\n"), "{spaced}");
    let quoted = created(Path::new("it's"), &name, &[]);
    assert!(quoted.contains(r"  cd 'it'\''s'"), "{quoted}");
    let nested = created(Path::new("../apps/acme-1"), &name, &[]);
    assert!(nested.contains("  cd ../apps/acme-1\n"), "{nested}");
}
