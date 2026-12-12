//! The app's server as the Server page tells of it (E295).

use splat_i18n::t;

/// The server's state as the page shows it, while the app is connected to it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ServerView {
    version: String,
    started: u64,
    clients: Vec<String>,
}

impl ServerView {
    /// A server at `version` that started at `started`, in seconds since 1970, with `clients` connected, each named
    /// as the page lists it, such as "Mac 1.0.31".
    pub fn new(version: String, started: u64, clients: Vec<String>) -> ServerView {
        ServerView {
            version,
            started,
            clients,
        }
    }

    pub fn version(&self) -> &str {
        &self.version
    }

    /// Seconds since 1970 when the server started.
    pub fn started(&self) -> u64 {
        self.started
    }

    /// The line of the page's connections.
    pub fn connections(&self) -> String {
        connections(&self.clients)
    }
}

/// The clients in a row, or a word for none.
fn connections(clients: &[String]) -> String {
    if clients.is_empty() {
        t("Keine").to_string()
    } else {
        clients.join(", ")
    }
}

/// The server's network listener as the page shows it (E293).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NetworkView {
    allowed: bool,
    listening: Vec<String>,
    code: Option<(String, u64)>,
    devices: Vec<DeviceView>,
}

impl NetworkView {
    /// A listener the user `allowed`, which runs while a device is paired or a code is open, at the addresses in
    /// `listening`, each with its port, with the open pairing `code` and when it stops working, in seconds since 1970.
    pub fn new(allowed: bool, listening: Vec<String>, code: Option<(String, u64)>, devices: Vec<DeviceView>) -> Self {
        NetworkView {
            allowed,
            listening,
            code,
            devices,
        }
    }

    pub fn allowed(&self) -> bool {
        self.allowed
    }

    /// The line of the addresses the listener takes.
    pub fn addresses(&self) -> String {
        addresses(&self.listening)
    }

    /// The open pairing code and when it stops working, in seconds since 1970.
    pub fn code(&self) -> Option<&(String, u64)> {
        self.code.as_ref()
    }

    pub fn devices(&self) -> &[DeviceView] {
        &self.devices
    }
}

/// One paired device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceView {
    id: String,
    name: String,
}

impl DeviceView {
    pub fn new(id: String, name: String) -> DeviceView {
        DeviceView { id, name }
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn name(&self) -> &str {
        &self.name
    }
}

/// A pairing code in two halves, as it is read out and typed.
pub fn spaced_code(code: &str) -> String {
    let half = code.len() / 2;
    match (code.get(..half), code.get(half..)) {
        (Some(first), Some(second)) if half > 0 => format!("{first} {second}"),
        _ => code.to_string(),
    }
}

/// The addresses in a row, or a word for none.
fn addresses(listening: &[String]) -> String {
    if listening.is_empty() {
        t("Nicht im Netzwerk").to_string()
    } else {
        listening.join(", ")
    }
}

#[cfg(test)]
mod tests {
    use super::{addresses, connections, spaced_code};

    #[test]
    fn a_code_reads_in_two_halves() {
        assert_eq!(spaced_code("123456"), "123 456");
        assert_eq!(spaced_code(""), "");
    }

    #[test]
    fn no_addresses_read_as_a_word() {
        assert!(!addresses(&[]).is_empty());
        assert_eq!(addresses(&["127.0.0.1:7341".into()]), "127.0.0.1:7341");
    }

    #[test]
    fn connections_list_the_clients_in_a_row() {
        let clients = ["Mac 1.0.31".to_string(), "iPhone".to_string()];
        assert_eq!(connections(&clients), "Mac 1.0.31, iPhone");
    }

    #[test]
    fn no_clients_read_as_none_rather_than_blank() {
        assert!(!connections(&[]).is_empty());
    }
}
