//! The servers that installed packages bring for their languages (E549).

/// A server that an installed package brings; two languages the same one serves share it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct PackagedServer {
    /// The package's id.
    pub extension: String,
    /// The package's version, as another version is another server.
    pub version: String,
    /// The server's id within the package.
    pub server: String,
    /// The name of the language users read, the first the server serves.
    pub language: String,
}
