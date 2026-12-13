//! The layers of every module of a unit: `domain` uses no other layer and does no I/O,
//! `application` does not use `adapters`, `ports` uses neither `application` nor `adapters`, and
//! no module reaches into another module's layers instead of its public interface, its `mod.rs`.
//! A module is a folder under `services/<unit>/src/`, or under `cli/src/` for the command line,
//! that holds at least one layer folder.

use std::collections::BTreeSet;
use std::path::Path;

use crate::error::CheckError;
use crate::sources::{self, blank_tests};
use crate::violation::Violation;

#[cfg(test)]
mod tests;

pub const RULE: &str = "layers";

const LAYERS: [&str; 4] = ["domain", "application", "ports", "adapters"];

/// What `domain` may not use: crates and standard modules that do I/O or read the clock.
const IO: [&str; 17] = [
    "tokio",
    "sqlx",
    "axum",
    "reqwest",
    "wasmtime",
    "link",
    "keyring_core",
    "dialoguer",
    "flate2",
    "tar",
    "std::fs",
    "std::net",
    "std::time",
    "std::process",
    "std::io",
    "std::env",
    "std::thread",
];

pub fn run(root: &Path) -> Result<Vec<Violation>, CheckError> {
    let files = sources::code_without_tests(root)?;
    let rust: Vec<_> = files
        .iter()
        .filter(|file| {
            (file.relative.starts_with("services/") || file.relative.starts_with("cli/"))
                && Path::new(&file.relative)
                    .extension()
                    .is_some_and(|extension| extension == "rs")
        })
        .collect();
    let modules: BTreeSet<(String, String)> = rust
        .iter()
        .filter_map(|file| place(&file.relative))
        .map(|place| (place.unit, place.module))
        .collect();
    let mut violations = Vec::new();
    for file in rust {
        let Some(place) = place(&file.relative) else {
            continue;
        };
        let unit_modules: BTreeSet<String> = modules
            .iter()
            .filter(|(unit, _)| *unit == place.unit)
            .map(|(_, module)| module.clone())
            .collect();
        violations.extend(judge(
            &file.relative,
            &blank_tests(&file.read()?),
            &unit_modules,
        ));
    }
    Ok(violations)
}

/// Where a file sits: its unit, its module and its layer, when it is inside a layer folder.
#[derive(Debug, PartialEq, Eq)]
pub struct Place {
    pub unit: String,
    pub module: String,
    pub layer: String,
    /// The Rust module path of the file below `src/`, such as `runs::adapters::http`.
    pub path: Vec<String>,
}

pub fn place(relative: &str) -> Option<Place> {
    let parts: Vec<&str> = relative.split('/').collect();
    let (unit, below) = match parts.as_slice() {
        ["services", unit, "src", below @ ..] => (*unit, below),
        ["cli", "src", below @ ..] => ("cli", below),
        _ => return None,
    };
    let [module, layer, ..] = below else {
        return None;
    };
    if !LAYERS.contains(layer) {
        return None;
    }
    let mut path: Vec<String> = below.iter().map(|part| (*part).to_owned()).collect();
    if let Some(last) = path.pop()
        && last != "mod.rs"
    {
        path.push(last.trim_end_matches(".rs").to_owned());
    }
    Some(Place {
        unit: (*unit).to_owned(),
        module: (*module).to_owned(),
        layer: (*layer).to_owned(),
        path,
    })
}

/// Every breach of the layer rules in one file's code, tests blanked.
pub fn judge(relative: &str, code: &str, modules: &BTreeSet<String>) -> Vec<Violation> {
    let Some(place) = place(relative) else {
        return Vec::new();
    };
    let mut violations = Vec::new();
    for (line, used) in paths(code) {
        if let Some(message) = breach(&place, &used, modules) {
            violations.push(Violation::new(relative, line, RULE, message));
        }
    }
    violations
}

fn breach(place: &Place, used: &[String], modules: &BTreeSet<String>) -> Option<String> {
    if place.layer == "domain"
        && let Some(io) = io(used)
    {
        return Some(format!("`domain` does I/O through `{io}`"));
    }
    let resolved = resolve(&place.path, used)?;
    let [module, layer, ..] = resolved.as_slice() else {
        return None;
    };
    if !modules.contains(module) || !LAYERS.contains(&layer.as_str()) {
        return None;
    }
    if *module != place.module {
        return Some(format!(
            "uses `{module}::{layer}`; another module is reached only through its `mod.rs`"
        ));
    }
    (!allowed(&place.layer).contains(&layer.as_str()))
        .then(|| format!("`{}` may not use `{layer}`", place.layer))
}

/// The path, when it names something that does I/O.
fn io(used: &[String]) -> Option<String> {
    let joined = used.join("::");
    IO.iter()
        .any(|io| joined == *io || joined.starts_with(&format!("{io}::")))
        .then_some(joined)
}

/// The layers of its own module a layer may use.
fn allowed(layer: &str) -> &'static [&'static str] {
    match layer {
        "domain" => &["domain"],
        "application" => &["domain", "application", "ports"],
        "ports" => &["domain", "ports"],
        _ => &LAYERS,
    }
}

/// The path from the crate's root that `used` names, when it starts with `crate`, `self` or
/// `super`; `None` for a path into another crate.
fn resolve(current: &[String], used: &[String]) -> Option<Vec<String>> {
    let mut base: Vec<String> = current.to_vec();
    let mut rest = used;
    match used.first().map(String::as_str) {
        Some("crate") => {
            base.clear();
            rest = &used[1..];
        }
        Some("self" | "super") => {
            while let Some(segment) = rest.first() {
                match segment.as_str() {
                    "self" => {}
                    "super" => {
                        base.pop()?;
                    }
                    _ => break,
                }
                rest = &rest[1..];
            }
        }
        _ => return None,
    }
    base.extend(rest.iter().cloned());
    Some(base)
}

/// Every path the code names, with its 1-based line: each leaf of each `use` tree, and each
/// `a::b` written in the code.
pub fn paths(code: &str) -> Vec<(usize, Vec<String>)> {
    let mut found = Vec::new();
    for (index, line) in code.lines().enumerate() {
        let line = line.split("//").next().unwrap_or_default();
        for word in line.split(|c: char| !(c.is_alphanumeric() || c == '_' || c == ':')) {
            if word.contains("::") {
                let segments = word
                    .split("::")
                    .filter(|segment| !segment.is_empty())
                    .map(str::to_owned)
                    .collect();
                found.push((index + 1, segments));
            }
        }
    }
    found.extend(use_trees(code));
    found
}

/// The leaves of grouped `use` trees, such as `use super::super::{domain::A, ports::B};`.
fn use_trees(code: &str) -> Vec<(usize, Vec<String>)> {
    let mut found = Vec::new();
    let mut rest = code;
    let mut offset = 0;
    while let Some(start) = rest.find("use ") {
        let Some(length) = rest[start..].find(';') else {
            break;
        };
        let statement = &rest[start + 4..start + length];
        if statement.contains('{') {
            let line = code[..offset + start].lines().count() + 1;
            let mut leaves = Vec::new();
            expand("", statement, &mut leaves);
            found.extend(leaves.into_iter().map(|leaf| {
                let segments = leaf.split("::").map(str::to_owned).collect();
                (line, segments)
            }));
        }
        offset += start + length;
        rest = &rest[start + length..];
    }
    found
}

fn expand(prefix: &str, tree: &str, leaves: &mut Vec<String>) {
    let tree = tree.trim();
    let compact = |text: &str| -> String { text.split_whitespace().collect() };
    match tree.find('{') {
        Some(open) if tree.ends_with('}') => {
            let head = format!("{prefix}{}", compact(&tree[..open]));
            for item in top_level_items(&tree[open + 1..tree.len() - 1]) {
                expand(&head, item, leaves);
            }
        }
        _ => {
            let leaf = tree.split(" as ").next().unwrap_or_default();
            leaves.push(format!("{prefix}{}", compact(leaf)));
        }
    }
}

fn top_level_items(group: &str) -> Vec<&str> {
    let mut items = Vec::new();
    let (mut depth, mut start) = (0_i32, 0);
    for (index, character) in group.char_indices() {
        match character {
            '{' => depth += 1,
            '}' => depth -= 1,
            ',' if depth == 0 => {
                items.push(&group[start..index]);
                start = index + 1;
            }
            _ => {}
        }
    }
    items.push(&group[start..]);
    items
        .into_iter()
        .filter(|item| !item.trim().is_empty())
        .collect()
}
