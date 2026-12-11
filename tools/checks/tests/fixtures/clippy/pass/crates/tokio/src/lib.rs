//! Offline stand-in for `tokio`, so the lint configuration resolves without a registry.

/// Stand-in for `tokio::net`.
pub mod net {
    /// Stand-in for a TCP stream.
    pub struct TcpStream;

    impl TcpStream {
        /// Stand-in for opening a connection.
        #[must_use]
        pub fn connect(_address: &str) -> Self {
            Self
        }
    }
}
