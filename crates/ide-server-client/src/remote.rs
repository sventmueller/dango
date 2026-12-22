//! The client's connection over the network to a remote server's listener, as a paired device.

use std::time::Duration;

use ide_wire::ClientKind;
use ide_wire_net::Credentials;
use ide_wire_net::dial::Keyring;

use crate::{Client, ConnectError};

/// How long a direct connection may take until the server admitted the device.
pub const DIAL: Duration = Duration::from_secs(4);

impl Client {
    /// Connects over the network to the server at `address` (a tailnet name or address with its port, or a local
    /// port of an ssh tunnel) as the paired device of `credentials`, and introduces itself as `kind` at `version`.
    pub fn remote(
        address: &str,
        credentials: &Credentials,
        kind: ClientKind,
        version: &str,
    ) -> Result<Client, ConnectError> {
        Client::reach(|| ide_wire_net::dial::open(address, credentials, DIAL), kind, version)
    }

    /// [`Client::remote`] with the credentials `kept`, which move to a new key pair on the way when they are due at
    /// `now`, in seconds since 1970.
    pub fn remote_kept(
        address: &str,
        kept: &dyn Keyring,
        now: u64,
        kind: ClientKind,
        version: &str,
    ) -> Result<Client, ConnectError> {
        let open = || ide_wire_net::dial::open_kept(address, kept, now, DIAL);
        Client::reach(open, kind, version)
    }
}
