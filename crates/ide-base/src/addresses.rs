//! Which addresses belong to a tailnet or to a private network.

use std::net::IpAddr;

/// Whether `address` belongs to Tailscale's ranges: 100.64.0.0/10 (shared address space) and fd7a:115c:a1e0::/48.
pub fn is_tailnet(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(v4) => matches!(v4.octets(), [100, 64..=127, ..]),
        IpAddr::V6(v6) => matches!(v6.segments(), [0xfd7a, 0x115c, 0xa1e0, ..]),
    }
}

/// Whether `address` belongs to a private network: 10.0.0.0/8, 172.16.0.0/12, 192.168.0.0/16, or fd00::/8 beside the
/// tailnet.
pub fn is_private(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(v4) => v4.is_private(),
        IpAddr::V6(v6) => v6.octets().starts_with(&[0xfd]) && !is_tailnet(address),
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
    fn private_networks_are_those_of_rfc_1918_and_the_local_ones_of_ipv6() {
        let private = [
            "10.1.2.3",
            "172.16.0.1",
            "172.31.255.254",
            "192.168.178.20",
            "fd12:3456::1",
        ];
        let other = [
            "8.8.8.8",
            "172.32.0.1",
            "100.64.0.1",
            "169.254.1.1",
            "127.0.0.1",
            "fe80::1",
            "fc00::1",
            "2001:db8::1",
            "fd7a:115c:a1e0::1",
        ];
        for address in private {
            assert!(is_private(address.parse().unwrap()), "{address}");
        }
        for address in other {
            assert!(!is_private(address.parse().unwrap()), "{address}");
        }
    }
}
