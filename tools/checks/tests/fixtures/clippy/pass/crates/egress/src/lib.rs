//! Opens the connections that leave the system.

use std::io;
use std::net::TcpStream;

/// Opens a connection with the standard library.
///
/// # Errors
///
/// Returns the operating system's error when the connection cannot be opened.
#[expect(clippy::disallowed_methods, reason = "egress connects")]
pub fn open(address: &str) -> io::Result<TcpStream> {
    TcpStream::connect(address)
}

/// Opens a connection with the asynchronous runtime.
#[expect(clippy::disallowed_methods, reason = "egress connects")]
#[must_use]
pub fn open_with_runtime(address: &str) -> tokio::net::TcpStream {
    tokio::net::TcpStream::connect(address)
}

#[cfg(test)]
mod tests {
    #[test]
    fn unwrap_and_expect_are_allowed_in_tests() {
        let port: u16 = "443".parse().unwrap();
        let same: u16 = "443".parse().expect("a valid port");
        assert_eq!(port, same);
    }
}
