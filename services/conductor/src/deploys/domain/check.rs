//! Reading a reported manifest into the project format: its format first, then every field, then
//! the limits on names, counts and sizes, so a manifest cannot make the platform keep or show more
//! than it should (attack 10 of code isolation).

use serde_json::Value;

use super::manifest::{FORMAT, Manifest};

/// The most connectors, endpoints of a connector, tools and endpoints a tool uses.
pub const ITEMS_MAX: usize = 256;
/// The most facts of an endpoint.
pub const FACTS_MAX: usize = 64;
/// The longest host, in characters.
pub const HOST_MAX_CHARS: usize = 253;
/// The longest path or description, in characters.
pub const TEXT_MAX_CHARS: usize = 1024;

/// The manifest `text` declares, or why the version is refused, naming what is wrong.
pub fn parse(text: &str) -> Result<Manifest, String> {
    let value: Value =
        serde_json::from_str(text).map_err(|error| format!("the manifest is not JSON: {error}"))?;
    match value.get("format") {
        Some(format) if format.as_u64() == Some(u64::from(FORMAT)) => {}
        Some(format) => {
            return Err(format!(
                "the manifest's format {format} is not one this platform reads (format {FORMAT})"
            ));
        }
        None => return Err("the manifest names no format".to_owned()),
    }
    let manifest: Manifest = serde_json::from_value(value)
        .map_err(|error| format!("the manifest does not follow format {FORMAT}: {error}"))?;
    check(&manifest)?;
    Ok(manifest)
}

/// Whether `name` may name a connector, endpoint, fact or tool: a lowercase letter, then up to 63
/// lowercase letters, digits or underscores.
pub fn is_name(name: &str) -> bool {
    let mut characters = name.chars();
    characters
        .next()
        .is_some_and(|first| first.is_ascii_lowercase())
        && name.len() <= 64
        && characters.all(|character| {
            character.is_ascii_lowercase() || character.is_ascii_digit() || character == '_'
        })
}

fn name(kind: &str, name: &str) -> Result<(), String> {
    if is_name(name) {
        Ok(())
    } else {
        let shown: String = name.chars().take(64).collect();
        Err(format!(
            "the {kind} name `{shown}` is not a lowercase name of up to 64 characters"
        ))
    }
}

fn at_most(what: &str, count: usize, limit: usize) -> Result<(), String> {
    if count <= limit {
        Ok(())
    } else {
        Err(format!(
            "the manifest declares {count} {what}; at most {limit} are allowed"
        ))
    }
}

fn unique<'a>(kind: &str, names: impl Iterator<Item = &'a str>) -> Result<(), String> {
    let mut seen: Vec<&str> = names.collect();
    seen.sort_unstable();
    match seen.windows(2).find(|pair| pair[0] == pair[1]) {
        Some(pair) => Err(format!("the {kind} `{}` is declared twice", pair[0])),
        None => Ok(()),
    }
}

/// The limits and references of a manifest whose fields are all known.
fn check(manifest: &Manifest) -> Result<(), String> {
    at_most("connectors", manifest.connectors.len(), ITEMS_MAX)?;
    at_most("tools", manifest.tools.len(), ITEMS_MAX)?;
    unique(
        "connector",
        manifest.connectors.iter().map(|each| each.name.as_str()),
    )?;
    unique("tool", manifest.tools.iter().map(|each| each.name.as_str()))?;
    for connector in &manifest.connectors {
        check_connector(connector)?;
    }
    for tool in &manifest.tools {
        check_tool(manifest, tool)?;
    }
    Ok(())
}

fn check_connector(connector: &super::manifest::Connector) -> Result<(), String> {
    name("connector", &connector.name)?;
    if !is_host(&connector.host) {
        return Err(format!(
            "the host of `{}` is not a host name",
            connector.name
        ));
    }
    at_most(
        "endpoints in a connector",
        connector.endpoints.len(),
        ITEMS_MAX,
    )?;
    for (endpoint_name, endpoint) in &connector.endpoints {
        name("endpoint", endpoint_name)?;
        if !is_path(&endpoint.path) {
            return Err(format!(
                "the path of `{}.{endpoint_name}` is not a path",
                connector.name
            ));
        }
        at_most("facts in an endpoint", endpoint.facts.len(), FACTS_MAX)?;
        for fact in endpoint.facts.keys() {
            name("fact", fact)?;
        }
    }
    Ok(())
}

/// A host name: letters, digits, dots and hyphens, with no scheme, port or path.
fn is_host(host: &str) -> bool {
    !host.is_empty()
        && host.chars().count() <= HOST_MAX_CHARS
        && host.chars().all(|character| {
            character.is_ascii_alphanumeric() || character == '.' || character == '-'
        })
}

/// A path below the host: it starts with `/` and holds no space or control character.
fn is_path(path: &str) -> bool {
    path.starts_with('/')
        && path.chars().count() <= TEXT_MAX_CHARS
        && !path
            .chars()
            .any(|character| character.is_whitespace() || character.is_control())
}

fn check_tool(manifest: &Manifest, tool: &super::manifest::Tool) -> Result<(), String> {
    name("tool", &tool.name)?;
    if tool.description.chars().count() > TEXT_MAX_CHARS {
        return Err(format!("the description of `{}` is too long", tool.name));
    }
    at_most("endpoints a tool uses", tool.uses.len(), ITEMS_MAX)?;
    for used in &tool.uses {
        let declared = used.split_once('.').is_some_and(|(connector, endpoint)| {
            manifest
                .connectors
                .iter()
                .any(|each| each.name == connector && each.endpoints.contains_key(endpoint))
        });
        if !declared {
            let shown: String = used.chars().take(130).collect();
            return Err(format!(
                "`{}` uses `{shown}`, which no connector declares",
                tool.name
            ));
        }
    }
    Ok(())
}
