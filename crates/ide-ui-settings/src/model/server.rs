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
    local: bool,
    listening: Vec<String>,
    code: Option<(String, u64)>,
    devices: Vec<DeviceView>,
    refused: Vec<RefusedView>,
    offered: bool,
    pairs: bool,
}

impl NetworkView {
    /// The listener of a server that offers none.
    pub fn not_offered() -> Self {
        NetworkView::default()
    }

    /// This where the server `pairs` devices, or keeps none.
    #[must_use]
    pub fn pairing(self, pairs: bool) -> Self {
        NetworkView { pairs, ..self }
    }

    /// This where the listener takes connections `local`ly as well, in the network the Mac is in.
    #[must_use]
    pub fn in_local_network(self, local: bool) -> Self {
        NetworkView { local, ..self }
    }

    /// Whether the user has the listener take connections in the local network as well.
    pub fn local(&self) -> bool {
        self.local
    }

    /// Whether the local network can be allowed, as it only counts while the listener is.
    pub fn can_be_local(&self) -> bool {
        self.offered && self.allowed
    }

    /// Whether the server has a listener to allow.
    pub fn offered(&self) -> bool {
        self.offered
    }

    /// Whether a device can be paired now.
    pub fn can_pair(&self) -> bool {
        self.offered && self.allowed && self.pairs
    }

    /// A listener the user `allowed`, which runs while a device is paired or a code is open, at the addresses in
    /// `listening`, each with its port, with the open pairing `code` and when it stops working, in seconds since 1970.
    pub fn new(allowed: bool, listening: Vec<String>, code: Option<(String, u64)>, devices: Vec<DeviceView>) -> Self {
        NetworkView {
            allowed,
            local: false,
            listening,
            code,
            devices,
            refused: Vec::new(),
            offered: true,
            pairs: true,
        }
    }

    /// This with the iPhones the user `refused`, which are listed behind the devices.
    #[must_use]
    pub fn with_refused(self, refused: Vec<RefusedView>) -> Self {
        NetworkView { refused, ..self }
    }

    pub fn refused(&self) -> &[RefusedView] {
        &self.refused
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceView {
    id: String,
    name: String,
    seen: Option<u64>,
    lapsed: bool,
}

/// An iPhone the user refused, which no server lists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefusedView {
    id: String,
    name: String,
    mark: String,
}

impl RefusedView {
    /// The iPhone `id` called `name`, whose key starts with `mark`, which the iPhone shows as well.
    pub fn new(id: String, name: String, mark: String) -> RefusedView {
        RefusedView { id, name, mark }
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// What tells it from another one of the same name.
    pub fn mark(&self) -> &str {
        &self.mark
    }
}

impl DeviceView {
    /// The device `id` called `name`, which last connected at `seen`, in seconds since 1970.
    pub fn new(id: String, name: String, seen: Option<u64>) -> DeviceView {
        DeviceView {
            id,
            name,
            seen,
            lapsed: false,
        }
    }

    /// This as one whose access `lapsed`, since it stayed away too long.
    #[must_use]
    pub fn lapsed(self, lapsed: bool) -> DeviceView {
        DeviceView { lapsed, ..self }
    }

    pub fn has_lapsed(&self) -> bool {
        self.lapsed
    }

    /// When it last connected, in seconds since 1970; it tells devices of the same name apart.
    pub fn seen(&self) -> Option<u64> {
        self.seen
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
    use super::{DeviceView, NetworkView, RefusedView, addresses, connections, spaced_code};

    #[test]
    fn the_devices_tell_the_lapsed_and_stand_beside_the_refused() {
        let device = DeviceView::new("d".into(), "iPhone".into(), Some(1));
        let network =
            NetworkView::new(true, Vec::new(), None, vec![device.clone(), device.lapsed(true)]).with_refused(vec![
                RefusedView::new("p".into(), "Neues iPhone".into(), "3F2A 91C0 FFEE 1234".into()),
            ]);
        let lapsed: Vec<bool> = network.devices().iter().map(DeviceView::has_lapsed).collect();
        assert_eq!(lapsed, [false, true]);
        let refused = &network.refused()[0];
        assert_eq!(
            (refused.id(), refused.name(), refused.mark()),
            ("p", "Neues iPhone", "3F2A 91C0 FFEE 1234")
        );
    }

    #[test]
    fn the_local_network_is_off_until_turned_on_and_counts_only_with_the_listener() {
        let network = |allowed| NetworkView::new(allowed, Vec::new(), None, Vec::new());
        assert!(!network(true).local() && network(true).can_be_local());
        assert!(network(true).in_local_network(true).local());
        assert!(!network(false).in_local_network(true).can_be_local());
        assert!(!NetworkView::not_offered().can_be_local());
    }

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
