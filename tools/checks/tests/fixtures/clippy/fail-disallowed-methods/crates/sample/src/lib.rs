//! Sample crate that opens a connection outside egress.

use std::io;
use std::net::TcpStream;

/// Opens a connection.
///
/// # Errors
///
/// Returns the operating system's error when the connection cannot be opened.
pub fn open(address: &str) -> io::Result<TcpStream> {
    TcpStream::connect(address)
}
