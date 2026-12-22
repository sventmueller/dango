//! The server's network listener as clients see it (docs/phase-22.md, E293): its settings, the devices paired with
//! it, and the addresses it may listen at, which are the loopback for ssh tunnels and the tailnet, never all of them.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use ide_core::unknown::{Unknown, keeps_unknown};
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

/// What the user set for the listener.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NetworkSettings {
    pub listen: Listen,
    pub port: u16,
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
    /// When the code stops working.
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
    /// When it paired.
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

/// Whether `address` belongs to Tailscale's ranges: 100.64.0.0/10 (shared address space) and fd7a:115c:a1e0::/48.
pub fn is_tailnet(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(v4) => {
            let [a, b, ..] = v4.octets();
            a == 100 && (64..128).contains(&b)
        }
        IpAddr::V6(v6) => {
            let [a, b, c, ..] = v6.segments();
            (a, b, c) == (0xfd7a, 0x115c, 0xa1e0)
        }
    }
}

/// The addresses a server listens at: the loopback, for ssh tunnels, and this machine's tailnet addresses.
pub fn listen_addresses() -> Vec<IpAddr> {
    let mut addresses = vec![IpAddr::V4(Ipv4Addr::LOCALHOST), IpAddr::V6(Ipv6Addr::LOCALHOST)];
    addresses.extend(interface_addresses().into_iter().filter(|address| is_tailnet(*address)));
    addresses.sort();
    addresses.dedup();
    addresses
}

fn interface_addresses() -> Vec<IpAddr> {
    let mut first: *mut libc::ifaddrs = std::ptr::null_mut();
    // SAFETY: `getifaddrs` writes a list it allocated into the pointer, which is freed below.
    if unsafe { libc::getifaddrs(&raw mut first) } != 0 {
        return Vec::new();
    }
    let mut addresses = Vec::new();
    let mut next = first;
    while !next.is_null() {
        // SAFETY: `next` is a node of the list `getifaddrs` returned, which lives until `freeifaddrs`.
        let entry = unsafe { &*next };
        // SAFETY: `ifa_addr` is null or points at a socket address of the family it names, inside the same list.
        if let Some(address) = unsafe { address_of(entry.ifa_addr) } {
            addresses.push(address);
        }
        next = entry.ifa_next;
    }
    // SAFETY: `first` came from a successful `getifaddrs` and is freed once.
    unsafe { libc::freeifaddrs(first) };
    addresses
}

/// The IP address `pointer` holds, `None` for null or another family.
///
/// # Safety
/// `pointer` is null or points at a live socket address whose length fits its family.
unsafe fn address_of(pointer: *const libc::sockaddr) -> Option<IpAddr> {
    if pointer.is_null() {
        return None;
    }
    // SAFETY: Non-null, so it points at a socket address, whose family field every family has.
    let family = i32::from(unsafe { (*pointer).sa_family });
    match family {
        libc::AF_INET => {
            // SAFETY: The family says the address is a `sockaddr_in`.
            let v4 = unsafe { &*pointer.cast::<libc::sockaddr_in>() };
            Some(IpAddr::V4(Ipv4Addr::from(u32::from_be(v4.sin_addr.s_addr))))
        }
        libc::AF_INET6 => {
            // SAFETY: The family says the address is a `sockaddr_in6`.
            let v6 = unsafe { &*pointer.cast::<libc::sockaddr_in6>() };
            Some(IpAddr::V6(Ipv6Addr::from(v6.sin6_addr.s6_addr)))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_tailscale_ranges_count_as_tailnet() {
        let tailnet = ["100.64.0.1", "100.127.255.254", "fd7a:115c:a1e0::1"];
        let other = ["100.63.0.1", "100.128.0.1", "192.168.1.2", "fd7a:115c:a1e1::1", "::1"];
        for address in tailnet {
            assert!(is_tailnet(address.parse().unwrap()), "{address}");
        }
        for address in other {
            assert!(!is_tailnet(address.parse().unwrap()), "{address}");
        }
    }

    #[test]
    fn the_listener_never_takes_every_address() {
        let addresses = listen_addresses();
        assert!(addresses.contains(&IpAddr::V4(Ipv4Addr::LOCALHOST)));
        assert!(
            addresses
                .iter()
                .all(|address| address.is_loopback() || is_tailnet(*address))
        );
    }
}
