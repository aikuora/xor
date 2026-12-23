//! The governance clients the installer lists, read once at start from a JSON list of
//! `{"id", "redirect_uris", "origins"}`, and a redirect address a request names, read the way the
//! clients' own are, so the two are matched alike.

use link::Url;
use serde::Deserialize;

use super::super::domain::{Client, Clients, Redirect, Requested};

/// The hosts of the loopback, where a native client's redirect address may be plain http.
const LOOPBACK: [&str; 2] = ["127.0.0.1", "[::1]"];
/// The hosts of this machine, where a browser's origin may be plain http.
const THIS_MACHINE: [&str; 3] = ["localhost", "127.0.0.1", "[::1]"];

/// One client as the installer lists it.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Listed {
    id: String,
    redirect_uris: Vec<String>,
    #[serde(default)]
    origins: Vec<String>,
}

/// Why the list of clients was refused; it never says which value, as the setting's own words
/// say what each must be.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("not a list of governance clients")]
pub struct ClientsRefused;

/// The governance clients `text` lists.
///
/// # Errors
///
/// When it is not a JSON list of clients, a client's id is not 1 to 64 of `a-z`, `0-9` and `-` or
/// is listed twice, a client lists no redirect address, a redirect address is neither https nor
/// http on `127.0.0.1` or `[::1]` or has a fragment, or an origin is neither an https origin nor an
/// http one on this machine.
pub fn read_clients(text: &str) -> Result<Clients, ClientsRefused> {
    let listed: Vec<Listed> = serde_json::from_str(text).map_err(|_| ClientsRefused)?;
    let clients = listed
        .into_iter()
        .map(client)
        .collect::<Option<Vec<_>>>()
        .ok_or(ClientsRefused)?;
    Clients::new(clients).map_err(|_| ClientsRefused)
}

fn client(listed: Listed) -> Option<Client> {
    if listed.redirect_uris.is_empty() {
        return None;
    }
    let redirects = listed
        .redirect_uris
        .iter()
        .map(|text| redirect(text))
        .collect::<Option<Vec<_>>>()?;
    let origins = listed
        .origins
        .iter()
        .map(|text| origin(text))
        .collect::<Option<Vec<_>>>()?;
    Some(Client::new(listed.id, redirects, origins))
}

/// A listed redirect address: one on the loopback matches on any port, any other exactly.
fn redirect(text: &str) -> Option<Redirect> {
    let read = requested(text)?;
    Some(match read.loopback {
        Some((host, rest)) => Redirect::Loopback { host, rest },
        None => Redirect::Exact(read.address),
    })
}

/// A redirect address, when it may be one: https with a host, or http on `127.0.0.1` or `[::1]`,
/// without a fragment or credentials.
pub fn requested(text: &str) -> Option<Requested> {
    let url = Url::parse(text).ok()?;
    let credentials = !url.username().is_empty() || url.password().is_some();
    if url.fragment().is_some() || credentials {
        return None;
    }
    let host = url.host_str()?;
    let loopback = match url.scheme() {
        "https" => None,
        "http" if LOOPBACK.contains(&host) => {
            let rest = match url.query() {
                Some(query) => format!("{}?{query}", url.path()),
                None => url.path().to_owned(),
            };
            Some((format!("http://{host}"), rest))
        }
        _ => return None,
    };
    Some(Requested {
        address: text.to_owned(),
        loopback,
    })
}

/// A listed origin, as a browser sends it: https, or http on this machine, and nothing after the
/// host and port.
fn origin(text: &str) -> Option<String> {
    let url = Url::parse(text).ok()?;
    let host = url.host_str()?;
    let origin = url.origin().ascii_serialization();
    // Read back as an address, an origin alone is itself and `/`: no credentials, path, query or
    // fragment.
    let alone = url.as_str() == format!("{origin}/");
    let secure =
        url.scheme() == "https" || (url.scheme() == "http" && THIS_MACHINE.contains(&host));
    (alone && secure).then_some(origin)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Result<Clients, ClientsRefused> {
        read_clients(text)
    }

    fn one(redirect: &str, origin: &str) -> String {
        format!(
            r#"[{{"id": "admin-web", "redirect_uris": ["{redirect}"], "origins": ["{origin}"]}}]"#
        )
    }

    #[test]
    fn a_list_of_clients_is_read_with_their_addresses_and_origins() {
        let clients = read(
            r#"[
                {"id": "admin-web", "redirect_uris": ["https://admin.acme.example/back"],
                 "origins": ["https://admin.acme.example"]},
                {"id": "xor-cli", "redirect_uris": ["http://127.0.0.1/callback"]}
            ]"#,
        )
        .unwrap();
        let web = clients.client("admin-web").unwrap();
        assert!(web.redirects_to(&requested("https://admin.acme.example/back").unwrap()));
        assert!(!web.redirects_to(&requested("https://admin.acme.example/other").unwrap()));
        let cli = clients.client("xor-cli").unwrap();
        assert!(cli.redirects_to(&requested("http://127.0.0.1:53114/callback").unwrap()));
        assert!(cli.redirects_to(&requested("http://127.0.0.1/callback").unwrap()));
        assert!(!cli.redirects_to(&requested("http://127.0.0.1:53114/other").unwrap()));
        assert!(!cli.redirects_to(&requested("http://[::1]:53114/callback").unwrap()));
        assert!(clients.client("other").is_none());
        assert_eq!(read("[]").unwrap(), Clients::default());
    }

    #[test]
    fn a_client_with_a_bad_id_or_one_listed_twice_is_refused() {
        let named =
            |id: &str| format!(r#"[{{"id": "{id}", "redirect_uris": ["https://a.example/b"]}}]"#);
        for id in ["", "Admin", "admin_web", "admin web", &"a".repeat(65)] {
            assert_eq!(read(&named(id)), Err(ClientsRefused), "{id}");
        }
        assert!(read(&named(&"a".repeat(64))).is_ok());
        let twice = r#"[{"id": "a", "redirect_uris": ["https://a.example/b"]},
                        {"id": "a", "redirect_uris": ["https://a.example/c"]}]"#;
        assert_eq!(read(twice), Err(ClientsRefused));
    }

    #[test]
    fn a_redirect_address_is_https_or_plain_http_only_on_the_loopback() {
        let origin = "https://admin.acme.example";
        for refused in [
            "http://admin.acme.example/back",
            "http://localhost:8000/back",
            "https://admin.acme.example/back#part",
            "https://user:secret@admin.acme.example/back",
            "admin.acme.example/back",
        ] {
            assert_eq!(
                read(&one(refused, origin)),
                Err(ClientsRefused),
                "{refused}"
            );
        }
        for taken in [
            "http://[::1]/back",
            "http://127.0.0.1:8000/back?x=1",
            "https://a.example/b",
        ] {
            assert!(read(&one(taken, origin)).is_ok(), "{taken}");
        }
        let none = r#"[{"id": "a", "redirect_uris": []}]"#;
        assert_eq!(read(none), Err(ClientsRefused));
    }

    #[test]
    fn an_origin_is_https_or_plain_http_on_this_machine_and_nothing_more() {
        let redirect = "https://admin.acme.example/back";
        for refused in [
            "http://admin.acme.example",
            "https://admin.acme.example/app",
            "https://admin.acme.example?x=1",
            "null",
        ] {
            assert_eq!(
                read(&one(redirect, refused)),
                Err(ClientsRefused),
                "{refused}"
            );
        }
        assert!(read(&one(redirect, "http://localhost:5173/")).is_ok());
        assert_eq!(read("not json"), Err(ClientsRefused));
        assert_eq!(
            read(r#"[{"id": "a", "redirect_uris": ["https://a.example/b"], "other": 1}]"#),
            Err(ClientsRefused)
        );
    }
}
