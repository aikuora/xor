//! The governance clients the engine's installer registered, which nothing else registers: each by
//! its id, with the redirect addresses its sign-ins may end at and, for a browser, its origins.

use std::sync::Arc;

/// The longest id a client may have.
pub const CLIENT_ID_MAX_CHARS: usize = 64;

/// Where a sign-in may send a client's person back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Redirect {
    /// Exactly this address.
    Exact(String),
    /// An address on the loopback, which matches on any port, since a native client listens on
    /// whichever port it is given (RFC 8252, section 7.3): its scheme and host, then everything
    /// after its port.
    Loopback { host: String, rest: String },
}

/// A redirect address a request names, as it is matched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Requested {
    /// The address, as written once read.
    pub address: String,
    /// Its scheme and host, then everything after its port, when it is on the loopback.
    pub loopback: Option<(String, String)>,
}

/// A governance client: its id, its redirect addresses and the origins it calls from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Client {
    pub id: String,
    redirects: Vec<Redirect>,
    origins: Vec<String>,
}

impl Client {
    pub fn new(id: String, redirects: Vec<Redirect>, origins: Vec<String>) -> Self {
        Self {
            id,
            redirects,
            origins,
        }
    }

    /// Whether a sign-in may end at `requested`: a loopback address it lists on any port, any
    /// other exactly as listed.
    pub fn redirects_to(&self, requested: &Requested) -> bool {
        self.redirects
            .iter()
            .any(|redirect| match (redirect, &requested.loopback) {
                (Redirect::Exact(address), _) => *address == requested.address,
                (Redirect::Loopback { host, rest }, Some((asked_host, asked_rest))) => {
                    host == asked_host && rest == asked_rest
                }
                (Redirect::Loopback { .. }, None) => false,
            })
    }
}

/// Why the installer's list of clients is refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ClientsError {
    #[error("`{0}` is not a client id: 1 to 64 of a-z, 0-9 and -")]
    Id(String),
    #[error("the client id `{0}` is listed twice")]
    Repeated(String),
}

/// The governance clients of the installation; none when the installer lists none.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Clients(Arc<Vec<Client>>);

impl Clients {
    /// `clients`, once each has a client id of its own.
    ///
    /// # Errors
    ///
    /// When an id is not 1 to 64 of `a-z`, `0-9` and `-`, or two clients share one.
    pub fn new(clients: Vec<Client>) -> Result<Self, ClientsError> {
        for (index, client) in clients.iter().enumerate() {
            if !is_client_id(&client.id) {
                return Err(ClientsError::Id(client.id.chars().take(64).collect()));
            }
            if clients[..index].iter().any(|seen| seen.id == client.id) {
                return Err(ClientsError::Repeated(client.id.clone()));
            }
        }
        Ok(Self(Arc::new(clients)))
    }

    /// The client registered as `id`.
    pub fn client(&self, id: &str) -> Option<&Client> {
        self.0.iter().find(|client| client.id == id)
    }

    /// Whether a client calls from `origin`, exactly as a browser sends it.
    pub fn allows_origin(&self, origin: &str) -> bool {
        self.0
            .iter()
            .any(|client| client.origins.iter().any(|listed| listed == origin))
    }
}

/// Whether `text` is a client id: 1 to 64 of `a-z`, `0-9` and `-`.
pub fn is_client_id(text: &str) -> bool {
    (1..=CLIENT_ID_MAX_CHARS).contains(&text.len())
        && text
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}
