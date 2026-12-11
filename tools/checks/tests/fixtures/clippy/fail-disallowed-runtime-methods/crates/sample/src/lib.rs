//! Sample crate that opens a connection outside egress through the runtime.

/// Opens a connection.
#[must_use]
pub fn open(address: &str) -> tokio::net::TcpStream {
    tokio::net::TcpStream::connect(address)
}
