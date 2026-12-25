//! What the app reaches of this Mac's server, and what the server said last.

use std::sync::Arc;

use ide_core::explain::Explained;
use ide_server::Client;
use ide_wire::{DeviceInfo, NetworkState, Status};

pub(crate) enum Reach {
    /// No server is connected; with why, when more went wrong than none running.
    Nothing(Option<Explained>),
    /// The server that runs speaks no protocol of this app, so one of the two has to be updated.
    Mismatch(Explained),
    /// A server of 1.0.48 still runs, and nothing in it is reached until it restarted.
    Older {
        why: Explained,
        status: Box<Status>,
    },
    Connected(Box<Connected>),
}

/// The open connection and what the server reported over it last.
pub(crate) struct Connected {
    pub(crate) client: Arc<Client>,
    pub(crate) status: Option<Status>,
    pub(crate) network: Option<Network>,
}

/// The listener and the devices as the server reported them last.
#[derive(Debug, Clone)]
pub(crate) struct Network {
    pub(crate) state: NetworkState,
    pub(crate) devices: Vec<DeviceInfo>,
}

impl Default for Reach {
    fn default() -> Reach {
        Reach::Nothing(None)
    }
}

impl Reach {
    fn connected(&self) -> Option<&Connected> {
        match self {
            Reach::Connected(connected) => Some(connected),
            _ => None,
        }
    }

    pub(crate) fn connected_mut(&mut self) -> Option<&mut Connected> {
        match self {
            Reach::Connected(connected) => Some(connected),
            _ => None,
        }
    }

    pub(crate) fn client(&self) -> Option<&Arc<Client>> {
        self.connected().map(|connected| &connected.client)
    }

    pub(crate) fn network(&self) -> Option<&Network> {
        self.connected()?.network.as_ref()
    }

    pub(crate) fn status(&self) -> Option<&Status> {
        match self {
            Reach::Connected(connected) => connected.status.as_ref(),
            Reach::Older { status, .. } => Some(status),
            Reach::Nothing(_) | Reach::Mismatch(_) => None,
        }
    }

    pub(crate) fn failure(&self) -> Option<&Explained> {
        match self {
            Reach::Nothing(why) => why.as_ref(),
            Reach::Mismatch(why) | Reach::Older { why, .. } => Some(why),
            Reach::Connected(_) => None,
        }
    }

    /// Why nothing is reached of the server that runs, where it has to restart first after an update or one of the two
    /// is too old for the other.
    pub(crate) fn outdated(&self) -> Option<&Explained> {
        match self {
            Reach::Mismatch(why) | Reach::Older { why, .. } => Some(why),
            Reach::Nothing(_) | Reach::Connected(_) => None,
        }
    }

    pub(crate) fn is_older(&self) -> bool {
        matches!(self, Reach::Older { .. })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_server_that_runs_but_cannot_be_reached_is_outdated() {
        let why = || Explained("why".into());
        let failed = Reach::Nothing(Some(why()));
        assert!(failed.failure().is_some() && failed.outdated().is_none());
        let mismatch = Reach::Mismatch(why());
        assert!(mismatch.failure().is_some() && mismatch.outdated().is_some() && mismatch.status().is_none());
        let older = Reach::Older {
            why: why(),
            status: Box::default(),
        };
        assert!(older.outdated().is_some() && older.status().is_some() && older.client().is_none());
    }
}
