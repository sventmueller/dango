//! The addresses the server may listen at: the loopback for ssh tunnels, the tailnet and, where the user turned it on, the
//! private networks (E499), never a public one.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use crate::{is_private, is_tailnet};

mod names;

pub use names::host_name;

/// The addresses a server listens at: the loopback, for ssh tunnels, this machine's tailnet addresses, and with
/// `local_network` its addresses in private networks.
pub fn listen_addresses(local_network: bool) -> Vec<IpAddr> {
    let mut addresses = vec![IpAddr::V4(Ipv4Addr::LOCALHOST), IpAddr::V6(Ipv6Addr::LOCALHOST)];
    addresses.extend(
        interface_addresses()
            .into_iter()
            .filter_map(|(address, reaches_others)| {
                (is_tailnet(address) || (local_network && reaches_others && is_private(address))).then_some(address)
            }),
    );
    addresses.sort();
    addresses.dedup();
    addresses
}

/// The names that networks of containers and virtual machines on this machine begin with, which no other device is in.
const VIRTUAL: [&str; 6] = ["bridge", "br-", "docker", "veth", "virbr", "vmnet"];

/// Whether another device may be in the network of the interface `name`.
fn reaches_others(name: &str, flags: libc::c_int) -> bool {
    flags & libc::IFF_UP != 0
        && flags & (libc::IFF_LOOPBACK | libc::IFF_POINTOPOINT) == 0
        && !VIRTUAL.iter().any(|kind| name.starts_with(kind))
}

/// The addresses of this machine's interfaces, each with whether another device may be in its network.
fn interface_addresses() -> Vec<(IpAddr, bool)> {
    let mut first: *mut libc::ifaddrs = std::ptr::null_mut();
    // SAFETY: `getifaddrs` writes a list it allocated into the pointer, which is freed below.
    if unsafe { libc::getifaddrs(&raw mut first) } != 0 {
        return Vec::new();
    }
    let mut addresses = Vec::new();
    let mut next = first;
    while !next.is_null() {
        // SAFETY: `next` is a node of the list `getifaddrs` returned, which lives until `freeifaddrs`. In the same list its
        // name is a string ended by a zero byte, and `ifa_addr` is null or points at a socket address of the family it
        // names.
        let (entry, name, address) = unsafe {
            let entry = &*next;
            (
                entry,
                std::ffi::CStr::from_ptr(entry.ifa_name),
                address_of(entry.ifa_addr),
            )
        };
        if let Some(address) = address {
            let name = name.to_string_lossy();
            let flags = entry.ifa_flags.cast_signed();
            addresses.push((address, reaches_others(&name, flags)));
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
    fn networks_only_this_machine_is_in_do_not_count_as_local() {
        let up = libc::IFF_UP | libc::IFF_BROADCAST;
        for name in ["en0", "eth0", "wlp3s0"] {
            assert!(reaches_others(name, up), "{name}");
        }
        for name in ["bridge100", "docker0", "br-1f2e", "veth12", "virbr0", "vmnet8"] {
            assert!(!reaches_others(name, up), "{name}");
        }
        assert!(!reaches_others("en1", libc::IFF_BROADCAST), "it is down");
        assert!(!reaches_others("utun4", up | libc::IFF_POINTOPOINT), "a VPN");
        assert!(!reaches_others("lo0", up | libc::IFF_LOOPBACK));
    }

    #[test]
    fn the_listener_never_takes_every_address() {
        let addresses = listen_addresses(false);
        assert!(addresses.contains(&IpAddr::V4(Ipv4Addr::LOCALHOST)));
        assert!(
            addresses
                .iter()
                .all(|address| address.is_loopback() || is_tailnet(*address))
        );
        let local = listen_addresses(true);
        assert!(addresses.iter().all(|address| local.contains(address)));
        assert!(
            (local.iter()).all(|address| address.is_loopback() || is_tailnet(*address) || is_private(*address)),
            "never a public one"
        );
    }
}
