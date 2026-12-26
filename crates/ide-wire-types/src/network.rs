//! The server's network listener as clients see it (docs/phase-22.md, E293): its settings, the devices paired with
//! it, and which addresses belong to a tailnet or a private network.

pub use ide_base::addresses::{is_private, is_tailnet};
use ide_base::unknown::{Unknown, keeps_unknown};
use serde::{Deserialize, Serialize};

/// When the server listens on the network.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", remote = "Self")]
pub enum Listen {
    /// While a device is paired or a pairing code is open.
    #[default]
    Automatic,
    /// Never, paired devices or not.
    Off,
    /// A choice this build does not know, which a server of this build does not take.
    #[serde(skip)]
    Unknown(Unknown),
}

keeps_unknown!(Listen);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NetworkSettings {
    pub listen: Listen,
    pub port: u16,
    /// Whether it also listens in the private networks this machine is in.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub local_network: bool,
}

/// The listener as it is now.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NetworkState {
    pub settings: NetworkSettings,
    /// The addresses it listens at, each as `address:port`.
    pub listening: Vec<String>,
    /// The SHA-256 of the server's certificate in hexadecimal, which paired devices pin.
    pub fingerprint: String,
    pub pairing: Option<PairingCode>,
    /// The devices whose access the user took, the latest ones.
    #[serde(default)]
    pub revoked: Vec<RevokedDevice>,
}

/// A device whose access the user took, which a server makes no new one for without the user's word.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RevokedDevice {
    #[serde(rename = "device")]
    pub id: String,
    /// When the user took it.
    pub revoked_ms: u64,
}

/// What an enrollment knows of the user's word for the device, which a later revocation outweighs.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Allowance {
    /// When the user let the device in, 0 where nobody was asked.
    pub at_ms: u64,
    /// The devices it has or had at the server, whose revocation counts as its own.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub devices: Vec<String>,
}

/// A code a device pairs with, shown by the server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairingCode {
    pub code: String,
    pub until_ms: u64,
}

/// The paired devices of a server, at the revision that rises with every change of what the list shows.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceList {
    pub revision: u64,
    pub devices: Vec<DeviceInfo>,
}

/// One paired device; its key stays with the server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceInfo {
    #[serde(rename = "device")]
    pub id: String,
    pub name: String,
    pub paired_ms: u64,
    /// When it last connected.
    pub seen_ms: Option<u64>,
    /// It stayed away so long that the server refuses it, though the user did not revoke it.
    #[serde(default)]
    pub lapsed: bool,
}

/// What a device is, as the trusted client that registered it says, never the device itself.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", remote = "Self")]
pub enum DeviceKind {
    Mac,
    /// An iPhone, and every device that paired with a code.
    Phone,
    /// A kind this build does not know, which may do no more than a phone.
    #[serde(skip)]
    Unknown(Unknown),
}

keeps_unknown!(DeviceKind);

/// What a client gets that registered a device by its public key: the device's id, the certificate's fingerprint in
/// hexadecimal, and the port.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnrolledDevice {
    pub device: String,
    pub fingerprint: String,
    pub port: u16,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_from_before_the_local_network_leave_it_off() {
        let settings: NetworkSettings = serde_json::from_str(r#"{"listen":"automatic","port":7341}"#).unwrap();
        assert!(!settings.local_network);
    }
}
