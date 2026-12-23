//! A unit's router served on a free local port for one test, and called only through the
//! operations its contracts declare, so every answer a test sees is checked against them.

use axum::Router;
use link::{Answer, Link, Outgoing};
use serde_json::Value;
use tokio::net::TcpListener;

use crate::declared;

/// One operation of a contract: the document it is in, relative to `contracts/`, its method and
/// its path as the document names it.
pub struct Operation<'a> {
    pub contract: &'a str,
    pub method: &'a str,
    pub path: &'a str,
}

/// A router served on 127.0.0.1 until the test ends.
pub struct Served {
    client: Link,
}

impl Served {
    /// Serves `router` on a free port.
    ///
    /// # Errors
    ///
    /// When no port can be bound.
    pub async fn start(router: Router) -> Result<Self, String> {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(|error| error.to_string())?;
        let address = listener.local_addr().map_err(|error| error.to_string())?;
        tokio::spawn(async move { axum::serve(listener, router).await });
        let client = Link::new(&format!("http://{address}")).map_err(|error| error.to_string())?;
        Ok(Self { client })
    }

    /// The same router, called with `key` as the bearer credential of every call that names none
    /// of its own, as the other unit of a pair calls it.
    #[must_use]
    pub fn with_key(self, key: &str) -> Self {
        Self {
            client: self.client.with_key(key),
        }
    }

    /// Calls `operation` with `values` in its path parameters, in order, and `body` as JSON, and
    /// gives its answer once its contract declares it.
    ///
    /// # Errors
    ///
    /// When the call fails, or its contract does not declare the answer.
    pub async fn call(
        &self,
        operation: &Operation<'_>,
        values: &[&str],
        body: Option<&Value>,
    ) -> Result<Answer, String> {
        self.call_as(operation, values, None, body).await
    }

    /// Calls `operation` as `call` does, with `bearer` as its `Authorization: Bearer` credential.
    ///
    /// # Errors
    ///
    /// When the call fails, or its contract does not declare the answer.
    pub async fn call_as(
        &self,
        operation: &Operation<'_>,
        values: &[&str],
        bearer: Option<&str>,
        body: Option<&Value>,
    ) -> Result<Answer, String> {
        let path = fill(operation.path, values);
        let body = body
            .map(serde_json::to_vec)
            .transpose()
            .map_err(|error| error.to_string())?;
        let outgoing = Outgoing {
            method: operation.method,
            path: &path,
            bearer,
            body,
        };
        let answer = self
            .client
            .send(outgoing)
            .await
            .map_err(|error| error.to_string())?;
        declared(
            operation.contract,
            operation.method,
            operation.path,
            answer.status,
            &answer.body,
        )?;
        Ok(answer)
    }
}

impl Served {
    /// Puts `body` as `content_type` at `operation` with `values` in its path parameters, in
    /// order, and gives its answer once its contract declares it.
    ///
    /// # Errors
    ///
    /// When the call fails, or its contract does not declare the answer.
    pub async fn put(
        &self,
        operation: &Operation<'_>,
        values: &[&str],
        content_type: &str,
        body: Vec<u8>,
    ) -> Result<Answer, String> {
        let path = fill(operation.path, values);
        let answer = self
            .client
            .put(&path, content_type, body)
            .await
            .map_err(|error| error.to_string())?;
        declared(
            operation.contract,
            operation.method,
            operation.path,
            answer.status,
            &answer.body,
        )?;
        Ok(answer)
    }
}

/// `path` with each `{parameter}` replaced by the next of `values`.
fn fill(path: &str, values: &[&str]) -> String {
    let mut filled = String::new();
    let mut values = values.iter();
    let mut rest = path;
    while let Some((before, after)) = rest.split_once('{') {
        filled.push_str(before);
        filled.push_str(values.next().copied().unwrap_or_default());
        rest = after.split_once('}').map_or("", |(_, tail)| tail);
    }
    filled.push_str(rest);
    filled
}

#[cfg(test)]
mod tests {
    use super::fill;

    #[test]
    fn each_parameter_takes_the_next_value() {
        let path = "/v1/projects/{project_id}/tool-calls/{tool_call_id}";
        assert_eq!(fill(path, &["p", "t"]), "/v1/projects/p/tool-calls/t");
        assert_eq!(fill("/v1/calls", &[]), "/v1/calls");
    }
}
